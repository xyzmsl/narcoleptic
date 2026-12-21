use std::{
    borrow::Cow,
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use glam::{EulerRot, Vec2, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_audio::{Audio, Bus};
use narcoleptic_ecs::{Entity, Registry, World};
use narcoleptic_net::{Client, PlayerInput, Stats, Status};
use narcoleptic_physics::{
    Actions, Cast, Character, CharacterMotion, MOST_BUTTONS, MOST_STICKS, Paused, PlayerIntent,
};
use narcoleptic_project::Project;
use narcoleptic_render::{Camera, Frame};
use narcoleptic_runtime::{
    Controls, FlyCamera, Game, Input, Mouse, STEEPEST_PITCH, TICK_RATE, egui,
};
use narcoleptic_scene::{
    CameraView, GlobalTransform, Hidden, LooksAt, Parent, PlayerCamera, Scripts, Transform, Usable,
    update_transforms, world_transform,
};
use narcoleptic_script::{Message, Note, Panel, ScriptRunner, SharedMovement, Side, View};
use server::{GameEvent, GameServer, ToGame};

use crate::{
    hud::{self, Hud},
    ui::{GameUi, top_menu},
    view::{Aim, Eyes, Rig, pointer_place, starting_camera, turn},
};

const TICKS_BETWEEN_LOOKS: u32 = 60;
const EARLY_JUMP: f32 = 0.12;
const STRIDE: f32 = 1.9;
const NEAR: f32 = 0.05;
const STEP_FADE: f32 = 0.8;
const MESSAGE_PATIENCE: u32 = 120;
const MOST_WAITING: usize = 256;
const SETTLING: u32 = 60;
const DEEPEST_FAMILY: usize = 64;

pub struct Setup {
    pub assets: Rc<Assets>,
    pub project: Project,
    pub registry: Registry,
    pub client: Client,
    pub server: Option<GameServer>,
    pub controls: Controls,
    pub camera: Option<[f32; 5]>,
    pub flies: bool,
    pub saves: Option<PathBuf>,
}

pub struct Sandbox {
    assets: Rc<Assets>,
    project: Project,
    ticks: u32,
    server: Option<GameServer>,
    client: Client,
    scripts: ScriptRunner,
    movement: Rc<RefCell<ScriptRunner>>,
    clock: Instant,
    counted: Option<Duration>,
    arrived: bool,
    settling: u32,
    scene: String,
    lost: Option<String>,
    controls: Controls,
    actions: Rc<Actions>,
    audio: Option<Audio>,
    sounds: Vec<Sound>,
    waiting: Vec<(u32, Message)>,
    hands: Hands,
    aim: Aim,
    guided: bool,
    rig: Rig,
    shown: View,
    view: CameraView,
    alpha: f32,
    ui: GameUi,
    screen: egui::Rect,
    pixels_per_point: f32,
    player: Option<Player>,
    walkers: HashMap<Entity, Walker>,
    keeps_camera: bool,
    always_fly: bool,
    flying: bool,
    fly_camera: FlyCamera,
    start: FlyCamera,
    settings: Frame,
    exposure_stops: f32,
    effects_volume: f32,
    music_volume: f32,
}

struct Sound {
    file: Cow<'static, str>,
    position: Vec3,
    volume: f32,
}

#[derive(Default)]
struct Hands {
    yaw: f32,
    pitch: f32,
    held: u32,
    pressed: u32,
    fresh: u32,
    blocked: u32,
    sticks: Vec<Vec2>,
    look: Vec2,
    pointer: Option<Vec2>,
    jump: f32,
}

struct Player {
    entity: Entity,
    step: [f32; 2],
    climb: Option<f32>,
}

struct Walker {
    place: Vec3,
    motion: CharacterMotion,
    walked: f32,
}

impl Sandbox {
    pub fn new(setup: Setup) -> Self {
        let Setup {
            assets,
            project,
            registry,
            mut client,
            mut server,
            controls,
            camera,
            flies,
            saves,
        } = setup;
        let mut fly_camera = FlyCamera::new(Vec3::Y * 2.0, Vec3::NEG_Z, 0.9);
        if let Some([x, y, z, yaw, pitch]) = camera {
            fly_camera.position = Vec3::new(x, y, z);
            fly_camera.yaw = yaw.to_radians();
            fly_camera.pitch = pitch.to_radians();
        }
        let actions = Rc::new(actions(&controls));
        client.set_actions(actions.clone());
        let mut movement = ScriptRunner::new(Side::Movement, registry.clone(), assets.clone());
        movement.set_physics(client.physics());
        movement.set_gravity(project.gravity);
        let movement = Rc::new(RefCell::new(movement));
        client.set_movement(Box::new(SharedMovement(movement.clone())));
        let mut scripts = ScriptRunner::new(Side::Client, registry, assets.clone());
        scripts.set_gravity(project.gravity);
        scripts.set_saves(saves.clone());
        if let (Some(server), Some(saves)) = (&mut server, saves) {
            server.set_saves(saves);
        }
        Self {
            assets,
            project,
            ticks: 0,
            server,
            client,
            scripts,
            movement,
            clock: Instant::now(),
            counted: None,
            arrived: false,
            settling: 0,
            scene: String::new(),
            lost: None,
            controls,
            actions,
            audio: None,
            sounds: Vec::new(),
            waiting: Vec::new(),
            hands: Hands::default(),
            aim: Aim::default(),
            guided: false,
            rig: Rig::default(),
            shown: fly_view(&fly_camera),
            view: CameraView::FirstPerson,
            alpha: 1.0,
            ui: GameUi::default(),
            screen: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0)),
            pixels_per_point: 1.0,
            player: None,
            walkers: HashMap::new(),
            keeps_camera: camera.is_some(),
            always_fly: flies,
            flying: flies,
            settings: Frame::new(fly_camera.camera()),
            start: fly_camera.clone(),
            fly_camera,
            exposure_stops: 0.0,
            effects_volume: 1.0,
            music_volume: 0.6,
        }
    }

    pub fn enable_sound(&mut self) {
        match Audio::new() {
            Ok(mut audio) => {
                audio.set_volume(Bus::Music, self.music_volume);
                self.audio = Some(audio);
            }
            Err(error) => log::warn!("there will be no sound: {error:#}"),
        }
    }

    pub fn count_time_in_ticks(&mut self) {
        self.counted = Some(self.clock.elapsed());
    }

    pub fn turn(&mut self, yaw: f32) {
        if self.player.is_some() && !self.flying {
            self.hands.yaw += yaw;
        } else {
            self.fly_camera.yaw += yaw;
        }
    }

    pub fn enter(&mut self, world: &mut World) {
        self.advance(world, 0.0, false);
        update_transforms(world);
        self.show(world, 1.0, 0.0);
    }

    fn advance(&mut self, world: &mut World, dt: f32, simulate: bool) {
        self.ticks += 1;
        if self.ticks.is_multiple_of(TICKS_BETWEEN_LOOKS) {
            for file in self.assets.refresh() {
                log::info!("reloaded {file}");
            }
        }
        self.movement.borrow_mut().refresh();
        let now = match &mut self.counted {
            Some(counted) => {
                *counted += Duration::from_secs_f32(dt);
                *counted
            }
            None => self.clock.elapsed(),
        };
        let input = self.input(world, dt);
        let sent = if self.player.is_some() && !self.flying {
            input
        } else {
            PlayerInput {
                held: 0,
                pressed: 0,
                sticks: Default::default(),
                ..input
            }
        };
        self.client.send(now, sent);
        if let Some(server) = &mut self.server {
            if simulate {
                server.tick(now);
            } else {
                server.exchange(now);
            }
        }
        self.client.receive(world, &self.assets, dt);
        match self.client.status() {
            Status::Connected if !self.arrived => {
                self.arrived = true;
                self.arrive(world);
            }
            Status::Closed(reason) if self.lost.is_none() => {
                log::error!("not connected: {reason}");
                self.lost = Some(reason);
            }
            _ => {}
        }
        self.find_player(world);
        let mut arrived = Vec::new();
        while let Some(event) = self.client.next_event() {
            match event {
                GameEvent::Impact { position, speed } => {
                    let file = self.project.sounds.impact.clone();
                    self.play(file, position, (speed / 8.0).min(1.0));
                }
                GameEvent::Sound {
                    file,
                    position,
                    volume,
                } => self.play(file, position, volume),
                GameEvent::Message { entity, name, data } => match Note::decode(&data) {
                    Some(data) => arrived.push((
                        MESSAGE_PATIENCE,
                        Message {
                            entity: Entity::from_bits(entity),
                            name,
                            data,
                            player: None,
                        },
                    )),
                    None => log::warn!("the server sent an unknown message"),
                },
                GameEvent::Level { scene } => {
                    if !self.scene.is_empty() {
                        self.settling = SETTLING;
                    }
                    self.scripts.set_scene(&scene);
                    self.scene = scene;
                }
            }
        }
        if self.settling > 0 {
            self.settling -= 1;
            if self.player.is_none() {
                self.arrive(world);
            }
        }
        self.run_scripts(world, dt, input);
        self.waiting.extend(arrived);
        self.pass_on_messages(world);
        self.send_messages();
        self.follow_walkers(world);
    }

    fn pass_on_messages(&mut self, world: &mut World) {
        for (patience, mut message) in std::mem::take(&mut self.waiting) {
            let entity = self.client.local(message.entity);
            match entity.filter(|&entity| world.contains(entity)) {
                Some(entity) => {
                    message.entity = entity;
                    let client = &self.client;
                    message
                        .data
                        .map_entities(&mut |entity| client.local(entity));
                    self.scripts.message(world, &message);
                }
                None if patience > 0 && self.waiting.len() < MOST_WAITING => {
                    self.waiting.push((patience - 1, message));
                }
                None => log::warn!("the message {} came for an unknown entity", message.name),
            }
        }
    }

    fn send_messages(&mut self) {
        for mut message in self.scripts.take_messages() {
            let Some(entity) = self.client.remote(message.entity) else {
                continue;
            };
            let client = &self.client;
            message
                .data
                .map_entities(&mut |entity| client.remote(entity));
            let message = ToGame {
                entity: entity.to_bits(),
                name: message.name,
                data: message.data.encode(),
            };
            if let Err(error) = self.client.send_message(&message) {
                log::error!("{}: {error:#}", message.name);
            }
        }
    }

    fn run_scripts(&mut self, world: &mut World, dt: f32, input: PlayerInput) {
        self.scripts.set_players(self.client.player());
        self.scripts.set_input(self.intent(world, input));
        self.scripts.tick(world, dt);
        self.take_aim(world);
        for sound in self.scripts.take_sounds() {
            self.play(sound.file, sound.position, sound.volume);
        }
    }

    fn intent(&self, world: &World, input: PlayerInput) -> PlayerIntent {
        let intent = PlayerIntent::from_player(self.actions.clone(), input);
        match &self.player {
            Some(player) => intent.watched_by(world, player.entity),
            None => intent,
        }
    }

    fn take_aim(&mut self, world: &World) {
        let aim = self.scripts.take_aim();
        self.guided = aim.is_some();
        let Some((yaw, pitch)) = aim else {
            return;
        };
        let pitch = pitch.clamp(-STEEPEST_PITCH, STEEPEST_PITCH);
        if self.camera(world).view == CameraView::FirstPerson {
            self.hands.yaw = yaw;
            self.hands.pitch = pitch;
        }
        self.aim.yaw = yaw;
        self.aim.pitch = pitch;
    }

    fn camera(&self, world: &World) -> PlayerCamera {
        let player = self.player.as_ref();
        let found = player.and_then(|player| {
            let camera = world.get::<PlayerCamera>(player.entity)?;
            Some(*camera)
        });
        found.unwrap_or(PlayerCamera {
            view: CameraView::FirstPerson,
            fov_y: self.fly_camera.fov_y,
            ..Default::default()
        })
    }

    fn arrive(&mut self, world: &mut World) {
        let keeps = std::mem::take(&mut self.keeps_camera);
        if !keeps && !self.always_fly {
            update_transforms(world);
            self.fly_camera = starting_camera(world, &self.assets);
            self.settings.camera = self.fly_camera.camera();
        }
        self.start = self.fly_camera.clone();
    }

    fn find_player(&mut self, world: &mut World) {
        let found = self.client.player().filter(|&e| world.has::<Transform>(e));
        if found != self.player.as_ref().map(|player| player.entity) {
            self.player = found.map(|entity| Player {
                entity,
                step: [0.0; 2],
                climb: None,
            });
            self.rig = Rig::default();
            if let Some(entity) = found {
                let place = world_transform(world, entity);
                let (_, rotation, _) = place.to_scale_rotation_translation();
                let yaw = rotation.to_euler(EulerRot::YXZ).0;
                self.hands.yaw = yaw;
                self.hands.pitch = 0.0;
                self.hands.jump = 0.0;
                self.aim = Aim {
                    heading: yaw,
                    yaw,
                    pitch: 0.0,
                };
            }
        }
        let Some(player) = &self.player else { return };
        let inside = self.camera(world).view == CameraView::FirstPerson;
        if inside && !self.flying {
            world.insert(player.entity, Hidden);
        } else {
            world.remove::<Hidden>(player.entity);
        }
    }

    fn next_input(&self, world: &World) -> PlayerInput {
        let hands = &self.hands;
        let mut input = PlayerInput {
            held: hands.held,
            pressed: hands.pressed,
            heading: self.aim.heading,
            yaw: self.aim.yaw,
            pitch: self.aim.pitch,
            ..Default::default()
        };
        for (i, stick) in hands.sticks.iter().enumerate() {
            input.set_stick(i, *stick);
        }
        let scripted = self.player.as_ref().is_some_and(|player| {
            let scripts = world.get::<Scripts>(player.entity);
            scripts.is_some_and(|scripts| {
                scripts
                    .0
                    .iter()
                    .any(|file| Side::of(file) == Side::Movement)
            })
        });
        if let Some(jump) = self.actions.button("jump").filter(|_| !scripted)
            && hands.jump > 0.0
        {
            input.pressed |= 1 << jump;
        }
        input
    }

    fn input(&mut self, world: &World, dt: f32) -> PlayerInput {
        if let Some(jump) = self.actions.button("jump")
            && self.hands.pressed & 1 << jump != 0
        {
            self.hands.jump = EARLY_JUMP;
        }
        let input = self.next_input(world);
        self.hands.pressed = 0;
        self.hands.jump -= dt;
        input
    }

    fn look_ahead(&mut self, world: &World, alpha: f32) {
        let flying = self.flying;
        let Some(entity) = self.player().filter(|_| !flying) else {
            return;
        };
        let input = self.next_input(world);
        let ahead = self.client.ahead(input, alpha / TICK_RATE as f32);
        let Some(player) = &mut self.player else {
            return;
        };
        player.climb = None;
        let Some(ahead) = ahead.filter(|_| !world.has::<Paused>(entity)) else {
            return;
        };
        let (Some(place), Some(global)) = (
            world.get::<Transform>(entity).map(|place| *place),
            world.get::<GlobalTransform>(entity).map(|global| *global),
        ) else {
            return;
        };
        let stood = world
            .get::<CharacterMotion>(entity)
            .is_some_and(|motion| motion.grounded);
        let climbs = stood && ahead.motion.grounded;
        player.climb = Some(if climbs {
            ahead.feet.y - place.translation.y
        } else {
            0.0
        });
        let now = Transform {
            translation: ahead.feet,
            rotation: ahead.rotation,
            ..place
        };
        let shift = now.to_affine() * global.between(alpha).inverse();
        let mut parts = vec![entity];
        world.each::<&Parent>(|part, _| parts.push(part));
        parts.retain(|&part| belongs_to(world, part, entity));
        for part in parts {
            if let Some(mut global) = world.get_mut::<GlobalTransform>(part) {
                global.shift = Some(shift);
            }
        }
    }

    pub fn show(&mut self, world: &mut World, alpha: f32, dt: f32) {
        self.shown = fly_view(&self.fly_camera);
        let Some(player) = self.player.as_ref().filter(|_| !self.flying) else {
            return;
        };
        let entity = player.entity;
        let Some(place) = eyes_of(world, player, alpha) else {
            return;
        };
        let eyes = Eyes {
            place,
            yaw: self.hands.yaw,
            pitch: self.hands.pitch,
            stick: self.hands.look,
            pointer: self.hands.pointer,
            dt,
        };
        let camera = self.camera(world);
        self.view = camera.view;
        let (rig, last) = (&mut self.rig, self.aim);
        let found = if camera.view == CameraView::ThirdPerson {
            self.scripts.with_physics(world, |physics, world| {
                let look = |from, direction, distance, radius| {
                    let hit = physics.cast(&Cast {
                        from,
                        direction,
                        distance,
                        radius,
                        ignored: &|other| belongs_to(world, other, entity),
                        past: None,
                    });
                    hit.map(|hit| hit.distance)
                };
                rig.view(&camera, &eyes, last, &look)
            })
        } else {
            Some(rig.view(&camera, &eyes, last, &|_, _, _, _| None))
        };
        if let Some((view, aim)) = found {
            self.shown = view;
            self.aim = aim;
        }
    }

    fn play(&mut self, file: impl Into<Cow<'static, str>>, position: Vec3, volume: f32) {
        let file = file.into();
        if self.audio.is_some() && !file.is_empty() {
            self.sounds.push(Sound {
                file,
                position,
                volume,
            });
        }
    }

    fn follow_walkers(&mut self, world: &World) {
        let mut found = Vec::new();
        world.each::<(&Character, &Transform, &CharacterMotion)>(
            |entity, (character, place, motion)| {
                let speed = motion.velocity.with_y(0.0).length();
                let runs = speed > (character.walk_speed + character.run_speed) * 0.5;
                found.push((entity, place.translation, *motion, runs));
            },
        );
        self.walkers
            .retain(|entity, _| found.iter().any(|(found, ..)| found == entity));
        let sounds = self.project.sounds.clone();
        for (entity, place, motion, runs) in found {
            let now = Walker {
                place,
                motion,
                walked: 0.0,
            };
            let Some(old) = self.walkers.insert(entity, now) else {
                continue;
            };
            let player = self
                .player
                .as_mut()
                .filter(|player| player.entity == entity);
            let mut walked = 0.0;
            let mut sound = None;
            let mut climbed = 0.0;
            if old.motion.grounded && motion.grounded {
                climbed = place.y - old.place.y;
                walked = old.walked + (place - old.place).with_y(0.0).length();
                if walked > STRIDE {
                    walked = 0.0;
                    sound = Some((&sounds.step, if runs { 0.5 } else { 0.3 }));
                }
            } else if old.motion.grounded && motion.velocity.y > 0.5 {
                sound = Some((&sounds.jump, 0.4));
            } else if motion.grounded {
                let speed = -old.motion.velocity.y;
                sound = Some((&sounds.land, (speed / 10.0).clamp(0.1, 1.0)));
            }
            if let Some(player) = player {
                player.step = [player.step[1], player.step[1] * STEP_FADE - climbed];
                if old.motion.grounded && motion.velocity.y > 0.5 {
                    self.hands.jump = 0.0;
                }
            }
            if let Some(walker) = self.walkers.get_mut(&entity) {
                walker.walked = walked;
            }
            if let Some((file, volume)) = sound {
                self.play(file.clone(), place, volume);
            }
        }
    }

    pub fn script_problem(&self) -> Option<String> {
        let server = self.server.as_ref().and_then(GameServer::script_problem);
        let problem = server.or(self.scripts.problem()).map(str::to_owned);
        problem.or_else(|| self.movement.borrow().problem().map(str::to_owned))
    }

    pub fn aims_with(&self) -> Aim {
        self.aim
    }

    pub fn shown(&self) -> View {
        self.shown
    }

    pub fn player(&self) -> Option<Entity> {
        self.player.as_ref().map(|player| player.entity)
    }

    pub fn stats(&self) -> Stats {
        self.client.stats()
    }

    pub fn scene(&self) -> &str {
        &self.scene
    }

    pub fn panels(&self) -> std::cell::Ref<'_, std::collections::BTreeMap<String, Panel>> {
        self.scripts.panels()
    }

    pub fn draw_hud(&mut self, world: &World, painter: &egui::Painter, screen: egui::Rect) {
        self.screen = screen;
        self.pixels_per_point = painter.ctx().pixels_per_point();
        let menu = top_menu(&self.scripts.panels()).is_some();
        let walking = self.player.as_ref().filter(|_| !self.flying && !menu);
        let target = walking.and_then(|player| world.get::<LooksAt>(player.entity).map(|at| at.0));
        let prompt = target.and_then(|target| {
            let text = world.get::<Usable>(target)?;
            let key = self.controls.key_for("use")?;
            Some(format!("{key}   {}", text.0))
        });
        let camera = self.camera(world);
        let looks = matches!(
            camera.view,
            CameraView::FirstPerson | CameraView::ThirdPerson
        );
        let notice = match (&self.lost, self.client.status()) {
            (Some(reason), _) => Some(format!("Not connected: {reason}")),
            (None, Status::Connecting) => Some("Connecting…".to_owned()),
            _ => None,
        };
        let hud = Hud {
            crosshair: walking.is_some() && looks && camera.crosshair,
            prompt: prompt.as_deref(),
            notice: notice.as_deref(),
            lines: &self.scripts.screen(),
        };
        hud::draw(painter, screen, &hud);
        let view = fly_frame(&self.shown);
        let matrix = view.view_proj(screen.width() / screen.height().max(1.0));
        let alpha = self.alpha;
        let place = |entity: Entity, offset: Vec3| {
            if !world.contains(entity) {
                return None;
            }
            let at = match world.get::<GlobalTransform>(entity) {
                Some(place) => place.at(alpha),
                None => world_transform(world, entity),
            };
            let point = Vec3::from(at.translation) + offset;
            if (point - view.position).dot(view.direction) < view.near {
                return None;
            }
            let at = matrix.project_point3(point);
            let half = screen.size() * 0.5;
            Some(screen.center() + egui::vec2(at.x * half.x, -at.y * half.y))
        };
        let panels = self.scripts.panels();
        self.ui.draw(painter, screen, &self.assets, &panels, &place);
    }

    fn connection_ui(&self, ui: &mut egui::Ui) {
        match self.client.status() {
            Status::Connecting => {
                ui.label("Connecting…");
            }
            Status::Closed(reason) => {
                ui.colored_label(egui::Color32::LIGHT_RED, format!("Not connected: {reason}"));
            }
            Status::Connected => {
                let stats = self.client.stats();
                ui.label(format!(
                    "Ping {:.0} ms, others {:.0} ms behind, {:.1} KB/s",
                    stats.ping.as_secs_f32() * 1000.0,
                    stats.shown_delay.as_secs_f32() * 1000.0,
                    stats.bytes_per_second / 1000.0,
                ));
                ui.label(format!("Players: {}", self.walkers.len()));
            }
        }
    }
}

fn actions(controls: &Controls) -> Actions {
    let mut actions = Actions {
        buttons: controls.button_names(),
        sticks: controls.stick_names(),
    };
    if !actions.is_valid() {
        log::error!(
            "there can be up to {MOST_BUTTONS} buttons and {MOST_STICKS} sticks in the controls"
        );
        actions.buttons.truncate(MOST_BUTTONS);
        actions.sticks.truncate(MOST_STICKS);
    }
    actions
}

fn fly_view(camera: &FlyCamera) -> View {
    View {
        position: camera.position,
        rotation: turn(camera.yaw, camera.pitch),
        fov_y: camera.fov_y,
    }
}

fn fly_frame(view: &View) -> Camera {
    Camera {
        position: view.position,
        direction: view.rotation * Vec3::NEG_Z,
        up: view.rotation * Vec3::Y,
        fov_y: view.fov_y,
        near: NEAR,
    }
}

fn eyes_of(world: &World, player: &Player, alpha: f32) -> Option<Vec3> {
    let character = world.get::<Character>(player.entity)?;
    let place = world.get::<GlobalTransform>(player.entity)?;
    let [before, after] = player.step;
    let step = match player.climb {
        Some(climb) => after * STEP_FADE.powf(alpha) - climb,
        None => before + (after - before) * alpha,
    };
    let height = character.eye_height() + step;
    Some(Vec3::from(place.at(alpha).translation) + Vec3::Y * height)
}

fn belongs_to(world: &World, entity: Entity, owner: Entity) -> bool {
    std::iter::successors(Some(entity), |&entity| {
        world.get::<Parent>(entity).map(|parent| parent.0)
    })
    .take(DEEPEST_FAMILY)
    .any(|entity| entity == owner)
}

impl Sandbox {
    fn read_controls(&mut self, input: &Input, dt: f32, menu: bool, used_pointer: bool) {
        let mut held = 0;
        let mut pressed = 0;
        for (i, name) in self.actions.buttons.iter().enumerate() {
            held |= u32::from(self.controls.held(input, name)) << i;
            pressed |= u32::from(self.controls.pressed(input, name)) << i;
        }
        let hands = &mut self.hands;
        hands.sticks.clear();
        if menu {
            hands.blocked = held | pressed;
            hands.held = 0;
            hands.pressed = 0;
            hands.fresh = 0;
            hands.look = Vec2::ZERO;
            return;
        }
        if used_pointer {
            hands.blocked |= pressed;
        }
        pressed &= !hands.blocked;
        hands.blocked &= held;
        hands.held = held & !hands.blocked;
        hands.pressed |= pressed;
        hands.fresh |= pressed;
        let sticks = self.actions.sticks.iter();
        hands
            .sticks
            .extend(sticks.map(|name| self.controls.stick(input, name)));
        hands.look = self.controls.stick(input, "look");
        if self.player.is_some() && !self.flying {
            let turn = self.controls.look(input, dt);
            let pitch = (hands.pitch + turn.y).clamp(-STEEPEST_PITCH, STEEPEST_PITCH);
            let looks = matches!(self.view, CameraView::FirstPerson | CameraView::ThirdPerson);
            if looks && !self.guided {
                self.aim.heading -= turn.x;
                self.aim.yaw -= turn.x;
                self.aim.pitch =
                    (self.aim.pitch + pitch - hands.pitch).clamp(-STEEPEST_PITCH, STEEPEST_PITCH);
            }
            hands.yaw -= turn.x;
            hands.pitch = pitch;
        }
    }

    fn play_sounds(&mut self, world: &World) {
        let Some(audio) = &mut self.audio else {
            return;
        };
        let View {
            position, rotation, ..
        } = self.shown;
        audio.update(&self.assets, world, position, rotation);
        for (i, sound) in self.sounds.drain(..).enumerate() {
            let odd = sound.position.element_sum() * 7.3 + i as f32 * 0.37;
            let speed = 0.92 + 0.16 * odd.rem_euclid(1.0);
            let Sound {
                file,
                position,
                volume,
            } = sound;
            audio.play_at(&self.assets, &file, position, volume, speed);
        }
    }
}

impl Game for Sandbox {
    fn assets(&self) -> Rc<Assets> {
        self.assets.clone()
    }

    fn tick(&mut self, world: &mut World, dt: f32) {
        self.advance(world, dt, true);
    }

    fn take_input(&mut self, world: &mut World, dt: f32, input: &Input) {
        let pointer = input
            .pointer()
            .map(|at| egui::pos2(at.x, at.y) / self.pixels_per_point)
            .filter(|at| self.screen.contains(*at));
        let menu = top_menu(&self.scripts.panels()).is_some();
        let handled = self.ui.handle(input, &self.controls, pointer, dt);
        for event in &handled.events {
            self.scripts.ui_event(world, event);
        }
        if !menu
            && self.project.free_camera
            && self.player.is_some()
            && self.controls.pressed(input, "fly")
        {
            if !self.flying {
                self.fly_camera.position = self.shown.position;
                let (yaw, pitch, _) = self.shown.rotation.to_euler(EulerRot::YXZ);
                self.fly_camera.yaw = yaw;
                self.fly_camera.pitch = pitch;
            }
            self.flying = !self.flying;
        }
        self.read_controls(input, dt, menu, handled.used_pointer);
        self.hands.pointer = pointer
            .filter(|_| !menu)
            .map(|at| pointer_place(self.screen, at));
        if !menu && (self.flying || self.player.is_none()) {
            self.fly_camera.update(dt, input, &self.controls);
        }
    }

    fn update(&mut self, world: &mut World, dt: f32, alpha: f32) {
        self.alpha = alpha;
        self.look_ahead(world, alpha);
        self.show(world, alpha, dt);
        let mut now = PlayerInput {
            held: self.hands.held,
            pressed: std::mem::take(&mut self.hands.fresh),
            heading: self.aim.heading,
            yaw: self.aim.yaw,
            pitch: self.aim.pitch,
            ..Default::default()
        };
        for (i, stick) in self.hands.sticks.iter().enumerate() {
            now.set_stick(i, *stick);
        }
        self.scripts.set_input(self.intent(world, now));
        let view = self.scripts.frame(world, dt, alpha, self.shown);
        if let Some(view) = view.filter(|_| !self.flying) {
            self.shown = view;
        }
        self.take_aim(world);
        self.play_sounds(world);
    }

    fn frame(&self, _: &World, alpha: f32) -> Frame {
        Frame {
            camera: fly_frame(&self.shown),
            exposure: self.settings.exposure * self.exposure_stops.exp2(),
            alpha,
            ..self.settings
        }
    }

    fn mouse(&self) -> Mouse {
        if top_menu(&self.scripts.panels()).is_some() {
            return Mouse::Pointer;
        }
        if self.player.is_none() {
            return Mouse::Drag;
        }
        match self.view {
            _ if self.flying => Mouse::Look,
            CameraView::TopDown | CameraView::Side => Mouse::Pointer,
            CameraView::FirstPerson | CameraView::ThirdPerson => Mouse::Look,
        }
    }

    fn wants_to_close(&self) -> bool {
        self.scripts.wants_to_quit()
    }

    fn time_scale(&self) -> f32 {
        if self.server.is_some() {
            1.0
        } else {
            self.client.time_scale()
        }
    }

    fn screen_ui(&mut self, world: &mut World, ui: &mut egui::Ui) {
        let context = ui.ctx();
        let layer = egui::LayerId::new(egui::Order::Background, egui::Id::unique("hud"));
        self.draw_hud(world, &context.layer_painter(layer), context.content_rect());
    }

    fn debug_ui(&mut self, _: &mut World, ui: &mut egui::Ui) {
        self.connection_ui(ui);
        if let Some(problem) = self.script_problem() {
            ui.colored_label(egui::Color32::LIGHT_RED, problem);
        }
        let View {
            position, rotation, ..
        } = self.shown;
        let (yaw, pitch, _) = rotation.to_euler(EulerRot::YXZ);
        ui.label(format!(
            "Camera {:.1},{:.1},{:.1},{:.0},{:.0}",
            position.x,
            position.y,
            position.z,
            yaw.to_degrees(),
            pitch.to_degrees(),
        ));
        let walker = self.player.as_ref().filter(|_| !self.flying);
        match walker.and_then(|player| self.walkers.get(&player.entity)) {
            Some(Walker { motion, .. }) => ui.label(format!(
                "Walking, {:.1} m/s{}",
                motion.velocity.with_y(0.0).length(),
                if motion.grounded { "" } else { ", in the air" },
            )),
            None => ui.label(format!("Flying, {:.1} m/s", self.fly_camera.speed)),
        };
        ui.add(egui::Slider::new(&mut self.exposure_stops, -6.0..=6.0).text("Exposure"));
        ui.checkbox(&mut self.settings.sun_shadows, "Sun shadows");
        ui.checkbox(&mut self.settings.point_shadows, "Point light shadows");
        if let Some(audio) = &mut self.audio {
            for (volume, bus, name) in [
                (&mut self.effects_volume, Bus::Effects, "Sounds"),
                (&mut self.music_volume, Bus::Music, "Music"),
            ] {
                let slider = egui::Slider::new(volume, 0.0..=1.0).text(name);
                if ui.add(slider).changed() {
                    audio.set_volume(bus, *volume);
                }
            }
        }
        if self.flying && ui.button("Reset camera").clicked() {
            self.fly_camera = self.start.clone();
        }
        ui.separator();
        if self.player.is_some() {
            ui.label("Click: look around (Esc to stop)\nWASD: walk, Shift: run, Space: jump, E: use\nF11: full screen");
            if self.project.free_camera {
                ui.label("F: fly or walk");
            }
        } else {
            ui.label("Hold right mouse: look\nWASD, Q, E: move\nShift: faster, scroll: speed\nF11: full screen");
        }
    }
}
