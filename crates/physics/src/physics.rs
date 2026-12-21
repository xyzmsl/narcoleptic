use std::{
    collections::{BTreeMap, HashMap},
    rc::Rc,
    sync::Mutex,
};

use glam::Vec3;
use narcoleptic_assets::Assets;
use narcoleptic_ecs::{Entity, World};
use narcoleptic_scene::{MeshRenderer, Parent, Transform, world_transform};
use rapier3d::{
    math::Pose,
    prelude::{
        ActiveCollisionTypes, ActiveEvents, ColliderBuilder, ColliderHandle, ColliderSet,
        CollisionEvent, ContactPair, EventHandler, InteractionGroups, LockedAxes, PhysicsWorld,
        RigidBodyBuilder, RigidBodyHandle, RigidBodySet, SharedShape,
    },
};

use crate::{
    BodyKind, Character, CharacterInput, CharacterMotion, Collider, ColliderShape, Movement,
    Paused, RigidBody, Velocity,
    character::{Body as CharacterBody, BuiltIn, Walker},
    input::{Actions, PlayerIntent},
    math::{from_rapier, pose, pose_to_affine, rotation, split, to_rapier},
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Impact {
    pub position: Vec3,
    pub speed: f32,
    pub entities: [Entity; 2],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Touch {
    pub entities: [Entity; 2],
    pub bodies: [Entity; 2],
    pub began: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Contacts {
    pub impacts: Vec<Impact>,
    pub touches: Vec<Touch>,
}

#[derive(Default)]
pub struct Physics {
    follows: bool,
    pub(crate) world: PhysicsWorld,
    pub(crate) bodies: BTreeMap<Entity, Body>,
    pub(crate) colliders: BTreeMap<Entity, Attached>,
    pub(crate) walkers: BTreeMap<Entity, Walker>,
    meshes: HashMap<MeshKey, Option<SharedShape>>,
    generation: u64,
    touching: BTreeMap<[(u32, u32); 2], Touch>,
}

pub(crate) struct Body {
    pub handle: RigidBodyHandle,
    settings: RigidBody,
    transform: Transform,
    velocity: Velocity,
}

pub(crate) struct Attached {
    handle: ColliderHandle,
    settings: Collider,
    mesh: Option<MeshRenderer>,
    pub owner: Option<Entity>,
    pose: Pose,
    scale: Vec3,
}

#[derive(PartialEq, Eq, Hash)]
struct MeshKey {
    file: String,
    mesh: String,
    scale: [u32; 3],
    hull: bool,
}

impl Physics {
    pub fn follower() -> Self {
        Self {
            follows: true,
            ..Self::default()
        }
    }

    pub fn set_gravity(&mut self, gravity: f32) {
        self.world.gravity = to_rapier(Vec3::NEG_Y * gravity);
    }

    pub fn follow(&mut self, world: &mut World, assets: &Assets) {
        assert!(self.follows, "only a follower can follow");
        self.remove_old(world);
        self.update_bodies(world);
        self.update_colliders(world, assets);
        self.update_walkers(world);
        self.world.step();
    }

    pub fn advance(
        &mut self,
        character: Entity,
        body: &mut CharacterBody,
        intent: &PlayerIntent,
        steered: bool,
        dt: f32,
    ) {
        let Some(walker) = self.walkers.get(&character) else {
            return;
        };
        if self.follows {
            let place = walker.place(body.feet);
            self.world.bodies[walker.body].set_position(place, true);
        }
        let place = *self.world.bodies[walker.body].position();
        let slide = walker.step(&self.world, place, body, intent, steered, dt);
        walker.push(&mut self.world, &slide, dt);
        if !self.follows {
            let rigid = &mut self.world.bodies[walker.body];
            rigid.set_next_kinematic_translation(rigid.translation() + to_rapier(slide.moved));
        }
    }

    pub fn look_ahead(
        &self,
        character: Entity,
        body: &mut CharacterBody,
        intent: &PlayerIntent,
        steered: bool,
        dt: f32,
    ) {
        if let Some(walker) = self.walkers.get(&character) {
            let place = walker.place(body.feet);
            walker.step(&self.world, place, body, intent, steered, dt);
        }
    }

    pub fn characters(&self) -> Vec<Entity> {
        self.walkers.keys().copied().collect()
    }

    pub fn gravity(&self) -> f32 {
        -from_rapier(self.world.gravity).y
    }

    pub fn step(&mut self, world: &mut World, assets: &Assets, dt: f32) -> Contacts {
        self.prepare(world, assets);
        let actions = Rc::new(Actions::default());
        for character in self.characters() {
            let Some((mut body, intent)) = own_intent(world, character, &actions) else {
                continue;
            };
            let steered = BuiltIn.steer(world, character, &mut body, &intent, dt);
            self.advance(character, &mut body, &intent, steered, dt);
            body.write(world, character);
        }
        self.finish(world, dt)
    }

    pub fn prepare(&mut self, world: &mut World, assets: &Assets) {
        self.remove_old(world);
        self.update_bodies(world);
        self.update_colliders(world, assets);
        self.update_walkers(world);
    }

    pub fn finish(&mut self, world: &mut World, dt: f32) -> Contacts {
        let touched = Touched::default();
        self.world.integration_parameters.dt = dt;
        self.world.step_with_events(&(), &touched);
        let contacts = self.contacts(touched.0.into_inner().unwrap_or_default());
        self.write_back(world);
        contacts
    }

    fn remove_old(&mut self, world: &World) {
        let Self {
            world: physics,
            bodies,
            colliders,
            walkers,
            ..
        } = self;
        bodies.retain(|&entity, body| {
            let settings = world.get::<RigidBody>(entity);
            let keep = settings.is_some_and(|settings| *settings == body.settings)
                && world.has::<Transform>(entity);
            if !keep {
                physics.remove_body(body.handle);
            }
            keep
        });
        walkers.retain(|&entity, walker| {
            let settings = world.get::<Character>(entity);
            let keep = settings.is_some_and(|settings| *settings == walker.settings)
                && world.has::<Transform>(entity);
            if !keep {
                physics.remove_body(walker.body);
            }
            keep
        });
        colliders.retain(|&entity, attached| {
            if !physics.colliders.contains(attached.handle) {
                return false;
            }
            let settings = world.get::<Collider>(entity);
            let keep = settings.is_some_and(|settings| *settings == attached.settings)
                && world.has::<Transform>(entity);
            if !keep {
                physics.remove_collider(attached.handle);
            }
            keep
        });
    }

    fn update_bodies(&mut self, world: &mut World) {
        let mut found = Vec::new();
        world.each::<(&RigidBody, &Transform, Option<&Velocity>)>(
            |entity, (body, at, velocity)| {
                found.push((entity, body.clone(), *at, velocity.copied()));
            },
        );
        for (entity, settings, transform, velocity) in found {
            let speed = velocity.unwrap_or_default();
            if velocity.is_none() && !self.follows {
                world.insert(entity, speed);
            }
            if let Some(body) = self.bodies.get_mut(&entity) {
                let kinematic = settings.kind == BodyKind::Kinematic;
                if kinematic || transform != body.transform {
                    let (pose, _) = split(&world_transform(world, entity));
                    let rigid = &mut self.world.bodies[body.handle];
                    if kinematic && !self.follows && pose != *rigid.position() {
                        rigid.set_next_kinematic_position(pose);
                    } else if !kinematic || (self.follows && pose != *rigid.position()) {
                        rigid.set_position(pose, true);
                    }
                    body.transform = transform;
                }
                if speed != body.velocity && !kinematic && !self.follows {
                    let rigid = &mut self.world.bodies[body.handle];
                    rigid.set_linvel(to_rapier(speed.linear), true);
                    rigid.set_angvel(to_rapier(speed.angular), true);
                    body.velocity = speed;
                }
                continue;
            }
            let (pose, _) = split(&world_transform(world, entity));
            let builder = match settings.kind {
                BodyKind::Dynamic => RigidBodyBuilder::dynamic()
                    .linvel(to_rapier(speed.linear))
                    .angvel(to_rapier(speed.angular)),
                BodyKind::Kinematic => RigidBodyBuilder::kinematic_position_based(),
            };
            let builder = if self.follows {
                builder
                    .linvel(to_rapier(Vec3::ZERO))
                    .angvel(to_rapier(Vec3::ZERO))
                    .locked_axes(LockedAxes::all())
            } else {
                builder
            };
            let gravity_scale = if self.follows {
                0.0
            } else {
                settings.gravity_scale
            };
            let handle = self.world.insert_body(
                builder
                    .pose(pose)
                    .gravity_scale(gravity_scale)
                    .linear_damping(settings.linear_damping)
                    .angular_damping(settings.angular_damping)
                    .ccd_enabled(settings.fast),
            );
            let body = Body {
                handle,
                settings,
                transform,
                velocity: speed,
            };
            self.bodies.insert(entity, body);
        }
    }

    fn forget_old_models(&mut self, assets: &Assets) {
        let generation = assets.generation();
        if self.generation == generation {
            return;
        }
        self.generation = generation;
        self.meshes.clear();
        let physics = &mut self.world;
        self.colliders.retain(|_, attached| {
            if attached.mesh.is_some() {
                physics.remove_collider(attached.handle);
            }
            attached.mesh.is_none()
        });
    }

    fn update_colliders(&mut self, world: &World, assets: &Assets) {
        self.forget_old_models(assets);
        let mut found = Vec::new();
        world.each::<(&Collider, &Transform, Option<&MeshRenderer>)>(
            |entity, (settings, _, mesh)| {
                let uses_mesh = matches!(settings.shape, ColliderShape::Hull | ColliderShape::Mesh);
                found.push((
                    entity,
                    settings.clone(),
                    mesh.filter(|_| uses_mesh).cloned(),
                ));
            },
        );
        for (entity, settings, mesh) in found {
            let owner = self.owner(world, entity);
            let (place, scale) = split(&world_transform(world, entity));
            let pose = match owner {
                Some(owner) if owner == entity => Pose::IDENTITY,
                Some(owner) => split(&world_transform(world, owner)).0.inverse() * place,
                None => place,
            };
            let offset = Pose::from_translation(to_rapier(settings.offset * scale));
            if let Some(old) = self.colliders.get_mut(&entity) {
                if old.owner == owner && old.mesh == mesh && old.scale.abs_diff_eq(scale, 1e-4) {
                    let close = old.pose.translation.distance(pose.translation) < 1e-4
                        && old.pose.rotation.dot(pose.rotation).abs() > 1.0 - 1e-7;
                    if !close {
                        let collider = &mut self.world.colliders[old.handle];
                        match owner {
                            Some(_) => collider.set_position_wrt_parent(pose * offset),
                            None => collider.set_position(pose * offset),
                        }
                        old.pose = pose;
                    }
                    continue;
                }
                self.world.remove_collider(old.handle);
                self.colliders.remove(&entity);
            }
            let Some(shape) = self.shape(&settings, mesh.as_ref(), scale, assets) else {
                continue;
            };
            let builder = ColliderBuilder::new(shape)
                .position(pose * offset)
                .friction(settings.friction)
                .restitution(settings.restitution)
                .density(settings.density)
                .active_events(ActiveEvents::COLLISION_EVENTS)
                .sensor(settings.sensor)
                .user_data(entity.to_bits().into());
            let builder = if settings.sensor {
                builder.active_collision_types(
                    ActiveCollisionTypes::all() & !ActiveCollisionTypes::FIXED_FIXED,
                )
            } else {
                builder
            };
            let builder = if self.follows {
                builder.collision_groups(InteractionGroups::none())
            } else {
                builder
            };
            let parent = owner.map(|owner| self.bodies[&owner].handle);
            let attached = Attached {
                handle: self.world.insert_collider(builder, parent),
                settings,
                mesh,
                owner,
                pose,
                scale,
            };
            self.colliders.insert(entity, attached);
        }
    }

    fn owner(&self, world: &World, entity: Entity) -> Option<Entity> {
        let mut next = entity;
        for _ in 0..self.bodies.len().min(256) + 1 {
            if self.bodies.contains_key(&next) {
                return Some(next);
            }
            next = world.get::<Parent>(next)?.0;
        }
        None
    }

    fn shape(
        &mut self,
        settings: &Collider,
        mesh: Option<&MeshRenderer>,
        scale: Vec3,
        assets: &Assets,
    ) -> Option<SharedShape> {
        let scale = scale.abs();
        let smallest = 1e-3;
        let hull = match settings.shape {
            ColliderShape::Box(size) => {
                let half = (size * scale * 0.5).max(Vec3::splat(smallest));
                return Some(SharedShape::cuboid(half.x, half.y, half.z));
            }
            ColliderShape::Sphere(radius) => {
                let radius = radius * scale.max_element();
                return Some(SharedShape::ball(radius.max(smallest)));
            }
            ColliderShape::Capsule(size) => {
                let radius = (size.radius * scale.x.max(scale.z)).max(smallest);
                let half = (size.height * scale.y * 0.5 - radius).max(0.0);
                return Some(SharedShape::capsule_y(half, radius));
            }
            ColliderShape::Hull => true,
            ColliderShape::Mesh => false,
        };
        let mesh = mesh?;
        let key = MeshKey {
            file: mesh.file.clone(),
            mesh: mesh.mesh.clone(),
            scale: scale.to_array().map(f32::to_bits),
            hull,
        };
        let make = || mesh_shape(assets, mesh, scale, hull);
        self.meshes.entry(key).or_insert_with(make).clone()
    }

    fn update_walkers(&mut self, world: &mut World) {
        let mut found = Vec::new();
        world.each::<(&Character, &Transform)>(|entity, (settings, transform)| {
            found.push((entity, settings.clone(), transform.translation));
        });
        for (entity, settings, feet) in found {
            let middle = Walker::middle(&settings);
            let place = pose(feet + Vec3::Y * middle, glam::Quat::IDENTITY);
            if let Some(walker) = self.walkers.get(&entity) {
                self.world.bodies[walker.body].set_position(place, true);
                continue;
            }
            let (body, _) = self.world.insert(
                RigidBodyBuilder::kinematic_position_based().pose(place),
                ColliderBuilder::new(Walker::capsule(&settings, 0.0))
                    .friction(0.0)
                    .active_events(ActiveEvents::COLLISION_EVENTS)
                    .user_data(entity.to_bits().into()),
            );
            let walker = Walker::new(body, settings);
            self.walkers.insert(entity, walker);
            if !world.has::<CharacterMotion>(entity) {
                world.insert(entity, CharacterMotion::default());
            }
        }
    }

    fn write_back(&mut self, world: &World) {
        for (&entity, body) in &mut self.bodies {
            let rigid = &self.world.bodies[body.handle];
            if !rigid.is_dynamic() || (rigid.is_sleeping() && body.velocity == Velocity::default())
            {
                continue;
            }
            let place = rigid.position();
            let parent = world.get::<Parent>(entity).map(|parent| parent.0);
            let (translation, turn) = match parent.filter(|&p| world.has::<Transform>(p)) {
                None => (from_rapier(place.translation), rotation(place)),
                Some(parent) => {
                    let local = world_transform(world, parent).inverse() * pose_to_affine(place);
                    let (_, turn, translation) = local.to_scale_rotation_translation();
                    (translation, turn)
                }
            };
            body.velocity = Velocity {
                linear: from_rapier(rigid.linvel()),
                angular: from_rapier(rigid.angvel()),
            };
            if let Some(mut transform) = world.get_mut::<Transform>(entity) {
                transform.translation = translation;
                transform.rotation = turn;
                body.transform = *transform;
            }
            if let Some(mut velocity) = world.get_mut::<Velocity>(entity) {
                *velocity = body.velocity;
            }
        }
    }

    fn contacts(&mut self, events: Vec<CollisionEvent>) -> Contacts {
        let mut contacts = Contacts::default();
        for event in events {
            let mut pair = [event.collider1(), event.collider2()];
            pair.sort_by_key(|handle| handle.into_raw_parts());
            let key = pair.map(|handle| handle.into_raw_parts());
            if event.stopped() {
                if let Some(touch) = self.touching.remove(&key) {
                    contacts.touches.push(Touch {
                        began: false,
                        ..touch
                    });
                }
                continue;
            }
            let [Some(a), Some(b)] = pair.map(|handle| self.world.colliders.get(handle)) else {
                continue;
            };
            let entities = [entity_of(a), entity_of(b)];
            let touch = Touch {
                entities,
                bodies: entities.map(|entity| {
                    let owner = self.colliders.get(&entity).and_then(|c| c.owner);
                    owner.unwrap_or(entity)
                }),
                began: true,
            };
            contacts.touches.push(touch);
            if !a.is_sensor() && !b.is_sensor() {
                contacts.impacts.push(self.impact([a, b], entities));
            }
            self.touching.insert(key, touch);
        }
        contacts
    }

    fn impact(&self, [a, b]: [&rapier3d::prelude::Collider; 2], entities: [Entity; 2]) -> Impact {
        let [first, second] = entities.map(|entity| {
            let owner = self.colliders.get(&entity).and_then(|c| c.owner);
            let body = owner.and_then(|owner| self.bodies.get(&owner));
            body.map_or(Vec3::ZERO, |body| body.velocity.linear)
        });
        let size = |c: &rapier3d::prelude::Collider| c.compute_aabb().extents().length();
        let smaller = if size(a) < size(b) { a } else { b };
        Impact {
            position: from_rapier(smaller.translation()),
            speed: first.distance(second),
            entities,
        }
    }
}

pub fn own_intent(
    world: &World,
    character: Entity,
    actions: &Rc<Actions>,
) -> Option<(CharacterBody, PlayerIntent)> {
    if world.has::<Paused>(character) {
        return None;
    }
    let body = CharacterBody::read(world, character)?;
    let input = world.get::<CharacterInput>(character);
    let input = input.map(|input| *input).unwrap_or_default();
    let intent = PlayerIntent::from_character(actions.clone(), &input, body.rotation);
    Some((body, intent))
}

pub(crate) fn entity_of(collider: &rapier3d::prelude::Collider) -> Entity {
    Entity::from_bits(collider.user_data as u64)
}

fn mesh_shape(
    assets: &Assets,
    renderer: &MeshRenderer,
    scale: Vec3,
    hull: bool,
) -> Option<SharedShape> {
    let model = assets.model(&renderer.file)?;
    let mesh = model.meshes.iter().find(|m| m.name == renderer.mesh)?;
    let mut points = Vec::new();
    let mut triangles = Vec::new();
    for part in &mesh.parts {
        let first = points.len() as u32;
        points.extend(part.vertices.iter().map(|v| to_rapier(v.position * scale)));
        let (corners, _) = part.indices.as_chunks::<3>();
        triangles.extend(corners.iter().map(|corners| corners.map(|i| first + i)));
    }
    let shape = if hull {
        SharedShape::convex_hull(&points)
    } else {
        SharedShape::trimesh(points, triangles).ok()
    };
    if shape.is_none() {
        log::error!(
            "{} in {} can't be used as a collider",
            renderer.mesh,
            renderer.file
        );
    }
    shape
}

#[derive(Default)]
struct Touched(Mutex<Vec<CollisionEvent>>);

impl EventHandler for Touched {
    fn handle_collision_event(
        &self,
        _: &RigidBodySet,
        _: &ColliderSet,
        event: CollisionEvent,
        _: Option<&ContactPair>,
    ) {
        if let Ok(mut touched) = self.0.lock() {
            touched.push(event);
        }
    }

    fn handle_contact_force_event(
        &self,
        _: f32,
        _: &RigidBodySet,
        _: &ColliderSet,
        _: &ContactPair,
        _: f32,
    ) {
    }

    fn handle_soft_body_tear_event(
        &self,
        _: &rapier3d::dynamics::SoftBodySet,
        _: &rapier3d::dynamics::SoftBodyTearEvent,
    ) {
    }
}
