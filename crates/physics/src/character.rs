use std::collections::BTreeMap;

use glam::{Quat, Vec3};
use narcoleptic_ecs::{Component, Entity, Reflect, World};
use narcoleptic_scene::{Datum, Transform};
use rapier3d::{
    control::{
        CharacterAutostep, CharacterCollision, CharacterLength, KinematicCharacterController,
    },
    math::Pose,
    parry::query::ShapeCastOptions,
    pipeline::QueryFilter,
    prelude::{PhysicsWorld, RigidBodyHandle, SharedShape},
};

use crate::{
    input::PlayerIntent,
    math::{from_rapier, pose, to_rapier},
};

const GAP: f32 = 0.02;
const EYES_BELOW_TOP: f32 = 0.12;
const TURNS_PER_SECOND: f32 = 2.0;

#[derive(Debug, Clone, PartialEq, Component)]
pub struct Character {
    pub height: f32,
    pub radius: f32,
    pub walk_speed: f32,
    pub run_speed: f32,
    pub acceleration: f32,
    pub air_acceleration: f32,
    pub jump_height: f32,
    pub step_height: f32,
    pub max_slope: f32,
    pub mass: f32,
    pub faces: Facing,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Reflect)]
pub enum Facing {
    #[default]
    Aim,
    Movement,
}

impl Default for Character {
    fn default() -> Self {
        Self {
            height: 1.8,
            radius: 0.35,
            walk_speed: 4.0,
            run_speed: 7.0,
            acceleration: 50.0,
            air_acceleration: 12.0,
            jump_height: 1.1,
            step_height: 0.35,
            max_slope: 46.0,
            mass: 80.0,
            faces: Facing::Aim,
        }
    }
}

impl Character {
    pub fn eye_height(&self) -> f32 {
        self.height - EYES_BELOW_TOP
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Component)]
pub struct CharacterInput {
    pub direction: Vec3,
    pub run: bool,
    pub jump: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Paused;

impl Component for Paused {}

#[derive(Debug, Clone, Copy, Default, PartialEq, Component)]
pub struct CharacterMotion {
    pub velocity: Vec3,
    pub grounded: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Component)]
pub struct CharacterState(pub BTreeMap<String, Datum>);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Body {
    pub feet: Vec3,
    pub rotation: Quat,
    pub motion: CharacterMotion,
    pub state: BTreeMap<String, Datum>,
}

impl Body {
    pub fn read(world: &World, character: Entity) -> Option<Self> {
        let place = world.get::<Transform>(character)?;
        let motion = world.get::<CharacterMotion>(character);
        let state = world.get::<CharacterState>(character);
        Some(Self {
            feet: place.translation,
            rotation: place.rotation,
            motion: motion.map(|motion| *motion).unwrap_or_default(),
            state: state.map(|state| state.0.clone()).unwrap_or_default(),
        })
    }

    pub fn write(&self, world: &mut World, character: Entity) {
        if let Some(mut place) = world.get_mut::<Transform>(character) {
            place.translation = self.feet;
            place.rotation = self.rotation;
        }
        if let Some(mut motion) = world.get_mut::<CharacterMotion>(character) {
            *motion = self.motion;
        }
        let same = match world.get::<CharacterState>(character) {
            Some(state) => state.0 == self.state,
            None => self.state.is_empty(),
        };
        if !same {
            world.insert(character, CharacterState(self.state.clone()));
        }
    }
}

pub trait Movement {
    fn steer(
        &mut self,
        world: &mut World,
        character: Entity,
        body: &mut Body,
        intent: &PlayerIntent,
        dt: f32,
    ) -> bool;
}

pub struct BuiltIn;

impl Movement for BuiltIn {
    fn steer(&mut self, _: &mut World, _: Entity, _: &mut Body, _: &PlayerIntent, _: f32) -> bool {
        false
    }
}

pub(crate) struct Slide {
    pub moved: Vec3,
    grounded: bool,
    collisions: Vec<CharacterCollision>,
}

pub(crate) struct Walker {
    pub body: RigidBodyHandle,
    pub shape: SharedShape,
    pub comfort: SharedShape,
    pub settings: Character,
}

impl Walker {
    pub fn new(body: RigidBodyHandle, settings: Character) -> Self {
        Self {
            body,
            shape: Self::capsule(&settings, 0.0),
            comfort: Self::capsule(&settings, GAP),
            settings,
        }
    }

    pub fn capsule(settings: &Character, extra: f32) -> SharedShape {
        let radius = settings.radius.max(0.01);
        SharedShape::capsule_y((settings.height * 0.5 - radius).max(0.0), radius + extra)
    }

    pub fn middle(settings: &Character) -> f32 {
        (settings.height * 0.5).max(settings.radius) + GAP
    }

    pub fn place(&self, feet: Vec3) -> Pose {
        pose(
            feet + Vec3::Y * Self::middle(&self.settings),
            Quat::IDENTITY,
        )
    }

    pub fn step(
        &self,
        world: &PhysicsWorld,
        place: Pose,
        body: &mut Body,
        intent: &PlayerIntent,
        steered: bool,
        dt: f32,
    ) -> Slide {
        let slide = if steered {
            self.glide(world, place, &mut body.motion, dt)
        } else {
            let input = intent.character();
            let aim = intent.aims.then_some(intent.input.yaw);
            self.turn(&mut body.rotation, &input, aim, dt);
            self.walk(world, place, &input, &mut body.motion, dt)
        };
        body.feet += slide.moved;
        slide
    }

    fn turn(&self, rotation: &mut Quat, input: &CharacterInput, aim: Option<f32>, dt: f32) {
        match (self.settings.faces, aim) {
            (Facing::Aim, Some(yaw)) => *rotation = Quat::from_rotation_y(yaw),
            (Facing::Aim, None) => {}
            (Facing::Movement, _) => {
                let direction = input.direction.with_y(0.0);
                if direction.length_squared() < 1e-4 {
                    return;
                }
                let wanted = Quat::from_rotation_y((-direction.x).atan2(-direction.z));
                let most = TURNS_PER_SECOND * std::f32::consts::TAU * dt;
                *rotation = rotation.rotate_towards(wanted, most);
            }
        }
    }

    fn walk(
        &self,
        world: &PhysicsWorld,
        place: Pose,
        input: &CharacterInput,
        motion: &mut CharacterMotion,
        dt: f32,
    ) -> Slide {
        let settings = &self.settings;
        let speed = if input.run {
            settings.run_speed
        } else {
            settings.walk_speed
        };
        let wanted = input.direction.with_y(0.0).clamp_length_max(1.0) * speed;
        let acceleration = if motion.grounded {
            settings.acceleration
        } else {
            settings.air_acceleration
        };
        let walking = motion.velocity.with_y(0.0);
        let walking = walking + (wanted - walking).clamp_length_max(acceleration * dt);

        let gravity = -from_rapier(world.gravity).y;
        let (climb, mut rising) = if motion.grounded && !input.jump {
            (0.0, 0.0)
        } else {
            let rising = if motion.grounded {
                (2.0 * gravity * settings.jump_height).sqrt()
            } else {
                motion.velocity.y
            };
            let climb = rising * dt - 0.5 * gravity * dt * dt;
            (climb, rising - gravity * dt)
        };

        let by = walking * dt + Vec3::Y * climb;
        let slide = self.slide(world, place, by, climb <= 0.0, motion.grounded, dt);
        let hit_ceiling = climb > 0.0 && slide.moved.y < climb * 0.5;
        if hit_ceiling {
            rising = 0.0;
        }
        motion.grounded = slide.grounded && rising <= 0.0;
        motion.velocity = walking + Vec3::Y * if motion.grounded { 0.0 } else { rising };
        slide
    }

    fn glide(
        &self,
        world: &PhysicsWorld,
        place: Pose,
        motion: &mut CharacterMotion,
        dt: f32,
    ) -> Slide {
        let by = motion.velocity * dt;
        let snaps = motion.grounded && by.y <= 0.0;
        let slide = self.slide(world, place, by, snaps, motion.grounded, dt);
        if by.y > 0.0 && slide.moved.y < by.y * 0.5 {
            motion.velocity.y = 0.0;
        }
        motion.grounded = slide.grounded && by.y <= 0.0;
        if motion.grounded {
            motion.velocity.y = 0.0;
        }
        slide
    }

    fn slide(
        &self,
        world: &PhysicsWorld,
        mut place: Pose,
        by: Vec3,
        snaps: bool,
        stood: bool,
        dt: f32,
    ) -> Slide {
        let height = CharacterLength::Absolute(self.settings.step_height);
        let controller = KinematicCharacterController {
            snap_to_ground: snaps.then_some(height),
            ..self.controller()
        };
        let filter = self.others();
        let restore_gap = KinematicCharacterController {
            offset: CharacterLength::Absolute(1e-4),
            snap_to_ground: None,
            ..Default::default()
        };
        let pushed_out = restore_gap
            .move_shape(
                dt,
                &world.query_pipeline_with_filter(filter),
                &*self.comfort,
                &place,
                to_rapier(Vec3::ZERO),
                |_| {},
            )
            .translation;
        place.translation += pushed_out;
        let carried = if stood {
            self.carried(world, &place, filter)
        } else {
            Vec3::ZERO
        };
        let desired = to_rapier(by + carried);
        let mut collisions = Vec::new();
        let movement = controller.move_shape(
            dt,
            &world.query_pipeline_with_filter(filter),
            &*self.shape,
            &place,
            desired,
            |collision| collisions.push(collision),
        );
        Slide {
            moved: from_rapier(movement.translation) + from_rapier(pushed_out),
            grounded: movement.grounded,
            collisions,
        }
    }

    pub fn push(&self, world: &mut PhysicsWorld, slide: &Slide, dt: f32) {
        let mut queries = world.broad_phase.as_query_pipeline_mut(
            world.narrow_phase.query_dispatcher(),
            &mut world.bodies,
            &mut world.colliders,
            self.others(),
        );
        self.controller().solve_character_collision_impulses(
            dt,
            &mut queries,
            &*self.shape,
            self.settings.mass,
            &slide.collisions,
        );
    }

    fn others(&self) -> QueryFilter<'static> {
        QueryFilter::default()
            .exclude_rigid_body(self.body)
            .exclude_sensors()
    }

    fn controller(&self) -> KinematicCharacterController {
        let settings = &self.settings;
        KinematicCharacterController {
            offset: CharacterLength::Absolute(GAP),
            autostep: Some(CharacterAutostep {
                max_height: CharacterLength::Absolute(settings.step_height),
                min_width: CharacterLength::Absolute(settings.radius * 0.5),
                include_dynamic_bodies: false,
            }),
            max_slope_climb_angle: settings.max_slope.to_radians(),
            min_slope_slide_angle: settings.max_slope.to_radians(),
            ..Default::default()
        }
    }

    fn carried(&self, world: &PhysicsWorld, place: &Pose, filter: QueryFilter) -> Vec3 {
        let options = ShapeCastOptions {
            max_time_of_impact: self.settings.step_height,
            ..Default::default()
        };
        let queries = world.query_pipeline_with_filter(filter);
        let down = to_rapier(Vec3::NEG_Y);
        let Some((ground, hit)) = queries.cast_shape(place, down, &*self.shape, options) else {
            return Vec3::ZERO;
        };
        let body = world.colliders[ground].parent();
        let Some(body) = body.and_then(|body| world.bodies.get(body)) else {
            return Vec3::ZERO;
        };
        if !body.is_kinematic() {
            return Vec3::ZERO;
        }
        let point = place.translation + down * hit.time_of_impact;
        let moved = *body.next_position() * body.position().inverse() * point;
        from_rapier(moved - point)
    }
}
