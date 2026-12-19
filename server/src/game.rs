use std::{collections::BTreeMap, path::Path, rc::Rc, time::Duration};

use anyhow::{Context, Result, bail};
use glam::{Quat, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_core::TICK_RATE;
use narcoleptic_ecs::{Component, Entity, Registry, Value, World};
use narcoleptic_net::{Connection, Listener, NextInput, PeerEvent, PeerId, Server};
use narcoleptic_physics::{
    Character, CharacterInput, CharacterMotion, Impact, Paused, Physics, RigidBody,
};
use narcoleptic_scene::{
    Environment, Name, Transform, load_scene_file, save_scene_file, spawn_model,
};
use serde::{Deserialize, Serialize};

const LOWEST_PLAYER: f32 = -20.0;
const LOWEST_THING: f32 = -100.0;
const QUIETEST_IMPACT: f32 = 0.6;
const MOST_IMPACTS: usize = 8;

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

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum GameEvent {
    Impact { position: Vec3, speed: f32 },
}

struct Start {
    place: Transform,
    parts: Vec<(&'static str, Value)>,
}

pub struct GameServer {
    pub world: World,
    registry: Registry,
    assets: Rc<Assets>,
    physics: Physics,
    net: Server,
    starts: Option<Vec<Start>>,
    players: BTreeMap<PeerId, (Entity, Vec3)>,
}

impl GameServer {
    pub fn open(scene: &Path, assets: Rc<Assets>, most_players: usize) -> Result<Self> {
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
        Ok(Self::new(world, registry, assets, most_players))
    }

    pub fn new(world: World, registry: Registry, assets: Rc<Assets>, most_players: usize) -> Self {
        Self {
            world,
            net: Server::new(&registry, most_players),
            registry,
            assets,
            physics: Physics::default(),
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
        self.players.values().map(|(entity, _)| *entity)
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
        self.catch_the_fallen();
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
        self.physics.step(&mut self.world, &self.assets, dt)
    }

    fn welcome(&mut self, now: Duration) {
        for event in self.net.receive(now) {
            match event {
                PeerEvent::Joined(id) => {
                    if let Some((player, start)) = self.spawn_player(id) {
                        self.players.insert(id, (player, start));
                        self.net.set_player(id, Some(player));
                    }
                    log::info!("player {} joined, {} here", id.0, self.net.peers().count());
                }
                PeerEvent::Left(id, reason) => {
                    if let Some((player, _)) = self.players.remove(&id) {
                        self.world.despawn(player);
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
            .each::<(&Character, &Transform)>(|entity, (_, place)| entities.push((entity, *place)));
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
        for (&id, &(player, _)) in &self.players {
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
            if let Some(input) = input
                && let Some(mut place) = self.world.get_mut::<Transform>(player)
            {
                place.rotation = Quat::from_rotation_y(input.yaw);
            }
        }
    }

    fn catch_the_fallen(&mut self) {
        for &(player, start) in self.players.values() {
            let mut fell = false;
            if let Some(mut place) = self.world.get_mut::<Transform>(player)
                && place.translation.y < LOWEST_PLAYER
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
                    if place.translation.y < LOWEST_THING {
                        lost.push(entity);
                    }
                });
            for entity in lost {
                self.world.despawn(entity);
            }
        }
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
