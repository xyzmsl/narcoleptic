use std::{collections::BTreeMap, path::Path, rc::Rc, time::Duration};

use anyhow::{Context, Result, bail};
use glam::{Quat, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_core::TICK_RATE;
use narcoleptic_ecs::{Component, Entity, Registry, Value, World};
use narcoleptic_net::{Connection, Listener, NextInput, PeerEvent, PeerId, Rules, Server};
use narcoleptic_physics::{
    Character, CharacterInput, CharacterMotion, Impact, Paused, Physics, RigidBody, Touch,
};
use narcoleptic_project::Project;
use narcoleptic_scene::{
    Environment, LooksAt, Name, Parent, Transform, Usable, despawn_tree, load_scene_file,
    save_scene_file, spawn_model,
};
use narcoleptic_script::{ScriptRunner, Side, Sound};
use serde::{Deserialize, Serialize};

const QUIETEST_IMPACT: f32 = 0.6;
const MOST_IMPACTS: usize = 8;
const STEEPEST: f32 = std::f32::consts::FRAC_PI_2;
const DEEPEST_FAMILY: usize = 64;

#[derive(Debug, Clone, PartialEq, Component)]
pub struct Spin {
    pub axis: Vec3,
    pub degrees_per_second: f32,
}

impl Default for Spin {
    fn default() -> Self {
        Self {
            axis: Vec3::Y,
            degrees_per_second: 45.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum GameEvent {
    Impact {
        position: Vec3,
        speed: f32,
    },
    Sound {
        file: String,
        position: Vec3,
        volume: f32,
    },
}

struct Start {
    place: Transform,
    parts: Vec<(&'static str, Value)>,
}

struct Player {
    entity: Entity,
    start: Vec3,
    pitch: f32,
    uses: bool,
}

pub struct GameServer {
    pub world: World,
    registry: Registry,
    assets: Rc<Assets>,
    project: Project,
    physics: Physics,
    net: Server,
    scripts: ScriptRunner,
    places: Vec<Entity>,
    starts: Option<Vec<Start>>,
    players: BTreeMap<PeerId, Player>,
}

impl GameServer {
    pub fn open(scene: &Path, assets: Rc<Assets>, project: &Project) -> Result<Self> {
        let registry = crate::registry();
        let mut world = World::new();
        match scene.extension().and_then(|extension| extension.to_str()) {
            Some("ron") => {
                load_scene_file(scene, &mut world, &registry)?;
            }
            Some("glb" | "gltf") => {
                let file = scene.file_name().unwrap_or_default().to_string_lossy();
                let model = assets
                    .model(&file)
                    .with_context(|| format!("could not open {}", scene.display()))?;
                spawn_model(&mut world, &file, &model);
                world.spawn((Name::new("Environment"), Environment::default()));
            }
            _ => bail!("{} is not a .ron, .glb or .gltf file", scene.display()),
        }
        Ok(Self::new(world, registry, assets, project))
    }

    pub fn new(world: World, registry: Registry, assets: Rc<Assets>, project: &Project) -> Self {
        let mut places = Vec::new();
        world.each::<(&Character,)>(|entity, _| places.push(entity));
        let mut net = Server::new(&registry, project.players as usize);
        net.set_rules(rules(project));
        let mut physics = Physics::default();
        physics.set_gravity(project.gravity);
        Self {
            world,
            net,
            project: project.clone(),
            scripts: ScriptRunner::new(Side::Server, registry.clone(), assets.clone()),
            places,
            registry,
            assets,
            physics,
            starts: None,
            players: BTreeMap::new(),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        save_scene_file(path, &self.world, &self.registry)
    }

    pub fn listen(&mut self, listener: impl Listener + 'static) {
        self.net.listen(listener);
    }

    pub fn add(&mut self, connection: impl Connection + 'static, now: Duration) {
        self.net.add(connection, now);
    }

    pub fn players(&self) -> impl Iterator<Item = Entity> {
        self.players.values().map(|player| player.entity)
    }

    pub fn script_problem(&self) -> Option<&str> {
        self.scripts.problem()
    }

    pub fn close(&mut self, reason: &str) {
        self.net.close(reason);
    }

    pub fn tick(&mut self, now: Duration) {
        self.welcome(now);
        self.listen_to_players();
        let mut impacts = self.simulate();
        impacts.retain(|impact| {
            let walked = impact
                .entities
                .iter()
                .any(|&entity| self.world.has::<Character>(entity));
            !walked && impact.speed > QUIETEST_IMPACT
        });
        impacts.sort_by(|a, b| b.speed.total_cmp(&a.speed));
        for impact in impacts.iter().take(MOST_IMPACTS) {
            self.net.broadcast(&GameEvent::Impact {
                position: impact.position,
                speed: impact.speed,
            });
        }
        for Sound {
            file,
            position,
            volume,
        } in self.scripts.take_sounds()
        {
            self.net.broadcast(&GameEvent::Sound {
                file,
                position,
                volume,
            });
        }
        self.catch_the_fallen();
        self.look_around();
        self.net.send(&mut self.world);
    }

    pub fn exchange(&mut self, now: Duration) {
        self.welcome(now);
        self.net.send(&mut self.world);
    }

    pub fn simulate(&mut self) -> Vec<Impact> {
        let dt = 1.0 / TICK_RATE as f32;
        self.world
            .each::<(&mut Transform, &Spin)>(|_, (transform, spin)| {
                let angle = spin.degrees_per_second.to_radians() * dt;
                let turn = Quat::from_axis_angle(spin.axis.normalize_or(Vec3::Y), angle);
                transform.rotation = (turn * transform.rotation).normalize();
            });
        self.run_scripts(dt);
        let contacts = self.physics.step(&mut self.world, &self.assets, dt);
        for touch in contacts.touches {
            let Touch {
                entities: [a, b],
                bodies: [body_a, body_b],
                began,
            } = touch;
            self.scripts.touched(&mut self.world, a, body_b, began);
            self.scripts.touched(&mut self.world, b, body_a, began);
        }
        contacts.impacts
    }

    fn run_scripts(&mut self, dt: f32) {
        let players = self.players.values().map(|player| player.entity);
        self.scripts.set_players(players);
        for player in self.players.values_mut() {
            if !std::mem::take(&mut player.uses) {
                continue;
            }
            let target = self.world.get::<LooksAt>(player.entity).map(|at| at.0);
            if let Some(target) = target.filter(|&target| self.world.has::<Usable>(target)) {
                self.scripts.used(&mut self.world, target, player.entity);
            }
        }
        self.scripts.tick(&mut self.world, dt);
    }

    fn look_around(&mut self) {
        for player in self.players.values() {
            let (Some(place), Some(character)) = (
                self.world.get::<Transform>(player.entity).map(|p| *p),
                self.world
                    .get::<Character>(player.entity)
                    .map(|character| character.eye_height()),
            ) else {
                continue;
            };
            let eyes = place.translation + Vec3::Y * character;
            let direction = place.rotation * Quat::from_rotation_x(player.pitch) * Vec3::NEG_Z;
            let seen = self
                .physics
                .look(eyes, direction, self.project.reach, player.entity);
            let target = seen.and_then(|(entity, _)| self.usable(entity));
            let now = LooksAt(target.unwrap_or(Entity::NONE));
            let before = self.world.get::<LooksAt>(player.entity).map(|at| *at);
            if before != Some(now) {
                self.world.insert(player.entity, now);
            }
        }
    }

    fn usable(&self, entity: Entity) -> Option<Entity> {
        let mut next = entity;
        for _ in 0..DEEPEST_FAMILY {
            if self.world.has::<Usable>(next) {
                return Some(next);
            }
            next = self.world.get::<Parent>(next)?.0;
        }
        None
    }

    fn welcome(&mut self, now: Duration) {
        for event in self.net.receive(now) {
            match event {
                PeerEvent::Joined(id) => {
                    if let Some((player, start)) = self.spawn_player(id) {
                        let seat = Player {
                            entity: player,
                            start,
                            pitch: 0.0,
                            uses: false,
                        };
                        self.players.insert(id, seat);
                        self.net.set_player(id, Some(player));
                    }
                    log::info!("player {} joined, {} here", id.0, self.net.peers().count());
                }
                PeerEvent::Left(id, reason) => {
                    if let Some(player) = self.players.remove(&id) {
                        despawn_tree(&mut self.world, player.entity);
                    }
                    log::info!(
                        "player {} left ({reason}), {} here",
                        id.0,
                        self.net.peers().count()
                    );
                }
            }
        }
    }

    fn take_starts(&mut self) -> Vec<Start> {
        let mut entities = Vec::new();
        self.world
            .each::<(&Character, &Transform)>(|entity, (_, place)| {
                if self.places.contains(&entity) {
                    entities.push((entity, *place));
                }
            });
        entities
            .into_iter()
            .map(|(entity, place)| {
                let parts = self
                    .registry
                    .iter()
                    .filter_map(|info| Some((info.name, info.get(&self.world, entity)?)))
                    .collect();
                self.world.despawn(entity);
                Start { place, parts }
            })
            .collect()
    }

    fn spawn_player(&mut self, id: PeerId) -> Option<(Entity, Vec3)> {
        if self.starts.is_none() {
            self.starts = Some(self.take_starts());
        }
        let starts = self.starts.as_ref()?;
        let start = starts.get((id.0 as usize - 1) % starts.len().max(1))?;
        let mut taken = Vec::new();
        self.world
            .each::<(&Character, &Transform)>(|_, (character, place)| {
                taken.push((place.translation, character.radius * 2.0 + 0.2));
            });
        let spot = spots()
            .map(|offset| start.place.translation + start.place.rotation * offset)
            .find(|spot| {
                taken
                    .iter()
                    .all(|(other, gap)| other.distance(*spot) > *gap)
            })
            .unwrap_or(start.place.translation);
        let player = self.world.spawn(());
        for (name, value) in &start.parts {
            if let Some(info) = self.registry.get(name)
                && let Err(error) = info.insert(&mut self.world, player, value.clone())
            {
                log::error!("a player could not be created: {error}");
            }
        }
        if let Some(mut place) = self.world.get_mut::<Transform>(player) {
            place.translation = spot;
        }
        Some((player, spot))
    }

    fn listen_to_players(&mut self) {
        for (&id, seat) in &mut self.players {
            let player = seat.entity;
            let input = match self.net.next_input(id) {
                NextInput::Ready(input) => Some(input),
                NextInput::Missing => None,
                NextInput::Late => {
                    self.world.insert(player, Paused);
                    continue;
                }
            };
            self.world.remove::<Paused>(player);
            let character = input.map(|input| input.character()).unwrap_or_default();
            self.world.insert::<CharacterInput>(player, character);
            if let Some(input) = input {
                seat.pitch = input.pitch.clamp(-STEEPEST, STEEPEST);
                seat.uses |= input.interact;
            }
            if let Some(input) = input
                && let Some(mut place) = self.world.get_mut::<Transform>(player)
            {
                place.rotation = Quat::from_rotation_y(input.yaw);
            }
        }
    }

    fn catch_the_fallen(&mut self) {
        for &Player {
            entity: player,
            start,
            ..
        } in self.players.values()
        {
            let mut fell = false;
            if let Some(mut place) = self.world.get_mut::<Transform>(player)
                && place.translation.y < self.project.lowest_player
            {
                place.translation = start;
                fell = true;
            }
            if fell {
                self.world.insert(player, CharacterMotion::default());
            }
        }
        if self.starts.is_some() {
            let mut lost = Vec::new();
            self.world
                .each::<(&RigidBody, &Transform)>(|entity, (_, place)| {
                    if place.translation.y < self.project.lowest_object {
                        lost.push(entity);
                    }
                });
            for entity in lost {
                self.world.despawn(entity);
            }
        }
    }
}

pub fn rules(project: &Project) -> Rules {
    Rules {
        game: project.stamp(),
        gravity: project.gravity,
    }
}

fn spots() -> impl Iterator<Item = Vec3> {
    let rings = (1..4).flat_map(|ring| {
        (0..8).map(move |i| {
            Quat::from_rotation_y(i as f32 * std::f32::consts::FRAC_PI_4) * Vec3::X * ring as f32
        })
    });
    std::iter::once(Vec3::ZERO).chain(rings)
}
