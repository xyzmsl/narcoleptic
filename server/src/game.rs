use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use glam::{Quat, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_core::TICK_RATE;
use narcoleptic_ecs::{Component, Entity, Registry, Value, World};
use narcoleptic_net::{Connection, Listener, NextInput, PeerEvent, PeerId, Rules, Server};
use narcoleptic_physics::{
    Actions, Body, Cast, Character, CharacterMotion, CharacterState, Contacts, History, Impact,
    Movement, Paused, Physics, PlayerInput, PlayerIntent, RigidBody, Touch, aim, own_intent,
};
use narcoleptic_project::Project;
use narcoleptic_scene::{
    Data, Environment, LooksAt, Name, Parent, Transform, Usable, despawn_tree, load_scene_file,
    save_scene_file, spawn_model,
};
use narcoleptic_script::{Message, Note, ScriptRunner, Side, Sound};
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
    Message {
        entity: u64,
        name: String,
        data: Vec<u8>,
    },
    Level {
        scene: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToGame {
    pub entity: u64,
    pub name: String,
    pub data: Vec<u8>,
}

struct Start {
    place: Transform,
    parts: Vec<(&'static str, Value)>,
}

struct Player {
    entity: Entity,
    start: Vec3,
    intent: PlayerIntent,
    late: bool,
    silent: bool,
}

pub struct GameServer {
    pub world: World,
    registry: Registry,
    assets: Rc<Assets>,
    project: Project,
    physics: Rc<RefCell<Physics>>,
    history: Rc<RefCell<History>>,
    net: Server,
    scripts: ScriptRunner,
    movement: ScriptRunner,
    scene: String,
    known: BTreeSet<PeerId>,
    joined: Vec<Entity>,
    actions: Rc<Actions>,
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
        let mut server = Self::new(world, registry, assets, project);
        let name = scene.file_name().unwrap_or_default().to_string_lossy();
        server.set_scene(&name);
        Ok(server)
    }

    pub fn set_scene(&mut self, name: &str) {
        self.scene = name.to_owned();
        self.scripts.set_scene(name);
    }

    pub fn set_saves(&mut self, folder: PathBuf) {
        self.scripts.set_saves(Some(folder));
    }

    pub fn new(world: World, registry: Registry, assets: Rc<Assets>, project: &Project) -> Self {
        let mut net = Server::new(&registry, project.players as usize);
        net.set_rules(rules(project));
        let mut physics = Physics::default();
        physics.set_gravity(project.gravity);
        let physics = Rc::new(RefCell::new(physics));
        let history = Rc::new(RefCell::new(History::default()));
        let mut scripts = ScriptRunner::new(Side::Server, registry.clone(), assets.clone());
        scripts.set_physics(physics.clone());
        scripts.set_history(history.clone());
        scripts.set_gravity(project.gravity);
        let mut movement = ScriptRunner::new(Side::Movement, registry.clone(), assets.clone());
        movement.set_physics(physics.clone());
        movement.set_gravity(project.gravity);
        Self {
            places: places(&world),
            world,
            net,
            project: project.clone(),
            scripts,
            movement,
            history,
            scene: String::new(),
            known: BTreeSet::new(),
            joined: Vec::new(),
            actions: Rc::default(),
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
        self.scripts.problem().or(self.movement.problem())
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
        self.send_messages();
        self.catch_the_fallen();
        self.look_around();
        if let Some(scene) = self.scripts.take_level()
            && let Err(error) = self.change_level(&scene)
        {
            log::error!("the level can't be changed: {error:#}");
        }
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
        let contacts = self.move_everything(dt);
        let tick = self.net.tick() + 1;
        let physics = self.physics.borrow();
        physics.remember(&mut self.history.borrow_mut(), tick);
        drop(physics);
        self.scripts.set_net_tick(tick);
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
        let inputs = self.players.values().map(|player| {
            let mut intent = player.intent.clone();
            if player.late {
                intent.input.pressed = 0;
            }
            (player.entity, intent)
        });
        self.scripts.set_inputs(inputs);
        self.receive_messages();
        for player in self.players.values() {
            if player.late || player.intent.pressed("use") != Some(true) {
                continue;
            }
            let target = self.world.get::<LooksAt>(player.entity).map(|at| at.0);
            if let Some(target) = target.filter(|&target| self.world.has::<Usable>(target)) {
                self.scripts.used(&mut self.world, target, player.entity);
            }
        }
        self.scripts.tick(&mut self.world, dt);
        for player in std::mem::take(&mut self.joined) {
            if self.world.contains(player) {
                self.scripts.player_changed(&mut self.world, player, true);
            }
        }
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
            let input = &player.intent.input;
            let seen = self.physics.borrow().cast(&Cast {
                from: eyes,
                direction: aim(input.yaw, input.pitch),
                distance: self.project.reach,
                radius: 0.0,
                ignored: &|entity| entity == player.entity,
                past: None,
            });
            let target = seen.and_then(|hit| self.usable(hit.entity));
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
                    self.known.insert(id);
                    let scene = self.scene.clone();
                    self.net.send_event(id, &GameEvent::Level { scene });
                    self.seat(id, None);
                    log::info!("player {} joined, {} here", id.0, self.net.peers().count());
                }
                PeerEvent::Left(id, reason) => {
                    self.known.remove(&id);
                    if let Some(player) = self.players.remove(&id) {
                        self.scripts
                            .player_changed(&mut self.world, player.entity, false);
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

    fn seat(&mut self, id: PeerId, data: Option<Data>) {
        let spawned = self.spawn_player(id);
        self.net.set_player(id, spawned.map(|(player, _)| player));
        let Some((player, start)) = spawned else {
            return;
        };
        if let Some(data) = data {
            let mut kept = self
                .world
                .get::<Data>(player)
                .map(|data| data.clone())
                .unwrap_or_default();
            kept.0.extend(data.0);
            self.world.insert(player, kept);
        }
        let place = self.world.get::<Transform>(player).map(|place| *place);
        let input = PlayerInput {
            yaw: place.map_or(0.0, |place| {
                let forward = place.rotation * Vec3::NEG_Z;
                (-forward.x).atan2(-forward.z)
            }),
            ..Default::default()
        };
        let seat = Player {
            entity: player,
            start,
            intent: PlayerIntent::from_player(self.net.actions(id), input),
            late: false,
            silent: true,
        };
        self.players.insert(id, seat);
        let players = self.players.values().map(|player| player.entity);
        self.scripts.set_players(players);
        self.joined.push(player);
    }

    pub fn change_level(&mut self, scene: &str) -> Result<()> {
        let path = self.assets.path(scene)?;
        let mut world = World::new();
        load_scene_file(&path, &mut world, &self.registry)?;
        let data: BTreeMap<PeerId, Data> = self
            .players
            .iter()
            .filter_map(|(&id, player)| Some((id, self.world.get::<Data>(player.entity)?.clone())))
            .collect();
        for entity in self.world.entities().collect::<Vec<_>>() {
            self.world.despawn(entity);
        }
        self.players.clear();
        self.joined.clear();
        self.history.borrow_mut().clear();
        load_scene_file(&path, &mut self.world, &self.registry)?;
        self.places = places(&self.world);
        self.starts = None;
        self.set_scene(scene);
        self.net.broadcast(&GameEvent::Level {
            scene: scene.to_owned(),
        });
        for id in self.known.clone() {
            self.seat(id, data.get(&id).cloned());
        }
        log::info!("changed the level to {scene}");
        Ok(())
    }

    fn send_messages(&mut self) {
        for message in self.scripts.take_messages() {
            let event = GameEvent::Message {
                entity: message.entity.to_bits(),
                name: message.name,
                data: message.data.encode(),
            };
            let Some(player) = message.player else {
                self.net.broadcast(&event);
                continue;
            };
            let mut seats = self.players.iter();
            if let Some((&id, _)) = seats.find(|(_, seat)| seat.entity == player) {
                self.net.send_event(id, &event);
            }
        }
    }

    fn receive_messages(&mut self) {
        for (id, bytes) in self.net.take_messages() {
            let message: Option<ToGame> = postcard::from_bytes(&bytes).ok();
            let data = message
                .as_ref()
                .and_then(|message| Note::decode(&message.data));
            let (Some(message), Some(data)) = (message, data) else {
                log::warn!("player {} sent an unknown message", id.0);
                continue;
            };
            let message = Message {
                entity: Entity::from_bits(message.entity),
                name: message.name,
                data,
                player: self.players.get(&id).map(|player| player.entity),
            };
            self.scripts.message(&mut self.world, &message);
        }
    }

    fn move_everything(&mut self, dt: f32) -> Contacts {
        self.movement.refresh();
        self.physics
            .borrow_mut()
            .prepare(&mut self.world, &self.assets);
        let characters = self.physics.borrow().characters();
        for character in characters {
            if self.world.has::<Paused>(character) {
                continue;
            }
            let mut seats = self.players.values();
            let player = seats.find(|player| player.entity == character);
            let found = match player {
                Some(player) => {
                    let mut intent = player.intent.clone().watched_by(&self.world, character);
                    intent.aims = !player.silent;
                    Body::read(&self.world, character).map(|body| (body, intent))
                }
                None => own_intent(&self.world, character, &self.actions),
            };
            let Some((mut body, intent)) = found else {
                continue;
            };
            let steered = self
                .movement
                .steer(&mut self.world, character, &mut body, &intent, dt);
            self.physics
                .borrow_mut()
                .advance(character, &mut body, &intent, steered, dt);
            body.write(&mut self.world, character);
        }
        self.physics.borrow_mut().finish(&mut self.world, dt)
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
            let next = self.net.next_input(id);
            seat.late = !matches!(next, NextInput::Ready(_));
            match next {
                NextInput::Ready(input) => {
                    seat.intent.input = PlayerInput {
                        pitch: input.pitch.clamp(-STEEPEST, STEEPEST),
                        ..input
                    };
                    seat.silent = false;
                }
                NextInput::Missing => {
                    let PlayerInput {
                        heading,
                        yaw,
                        pitch,
                        seen,
                        ..
                    } = seat.intent.input;
                    seat.intent.input = PlayerInput {
                        heading,
                        yaw,
                        pitch,
                        seen,
                        ..Default::default()
                    };
                }
                NextInput::Late => {
                    self.world.insert(seat.entity, Paused);
                    continue;
                }
            }
            self.world.remove::<Paused>(seat.entity);
        }
    }

    fn catch_the_fallen(&mut self) {
        for seat in self.players.values() {
            let (player, start) = (seat.entity, seat.start);
            let mut fell = false;
            if let Some(mut place) = self.world.get_mut::<Transform>(player)
                && place.translation.y < self.project.lowest_player
            {
                place.translation = start;
                fell = true;
            }
            if fell {
                self.world.insert(player, CharacterMotion::default());
                self.world.remove::<CharacterState>(player);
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

fn places(world: &World) -> Vec<Entity> {
    let mut places = Vec::new();
    world.each::<(&Character,)>(|entity, _| places.push(entity));
    places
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
