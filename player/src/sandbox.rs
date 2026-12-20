use std::{borrow::Cow, collections::HashMap, rc::Rc, time::Instant};

use glam::{EulerRot, Quat, Vec2, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_audio::{Audio, Bus};
use narcoleptic_ecs::{Entity, World};
use narcoleptic_net::{Client, PlayerInput, Status};
use narcoleptic_physics::{Character, CharacterMotion};
use narcoleptic_project::Project;
use narcoleptic_render::Frame;
use narcoleptic_runtime::{Controls, FlyCamera, Game, Input, STEEPEST_PITCH, egui};
use narcoleptic_scene::{GlobalTransform, Hidden, LooksAt, Transform, Usable, update_transforms};
use narcoleptic_script::ScriptRunner;
use server::{GameEvent, GameServer};

use crate::{hud, view::starting_camera};

const TICKS_BETWEEN_LOOKS: u32 = 60;
const EARLY_JUMP: f32 = 0.12;
const STRIDE: f32 = 1.9;

pub struct Sandbox {
    assets: Rc<Assets>,
    project: Project,
    ticks: u32,
    server: Option<GameServer>,
    client: Client,
    scripts: ScriptRunner,
    clock: Instant,
    arrived: bool,
    lost: bool,
    controls: Controls,
    audio: Option<Audio>,
    sounds: Vec<Sound>,
    player: Option<Player>,
    walkers: HashMap<Entity, Walker>,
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

struct Player {
    entity: Entity,
    yaw: f32,
    pitch: f32,
    walk: Vec2,
    run: bool,
    jump: f32,
    interact: bool,
    step: [f32; 2],
}

struct Walker {
    place: Vec3,
    motion: CharacterMotion,
    walked: f32,
}

impl Sandbox {
    pub fn new(
        assets: Rc<Assets>,
        project: &Project,
        client: Client,
        scripts: ScriptRunner,
        server: Option<GameServer>,
        controls: Controls,
        camera: Option<[f32; 5]>,
    ) -> Self {
        let mut fly_camera = FlyCamera::new(Vec3::Y * 2.0, Vec3::NEG_Z, 0.9);
        if let Some([x, y, z, yaw, pitch]) = camera {
            fly_camera.position = Vec3::new(x, y, z);
            fly_camera.yaw = yaw.to_radians();
            fly_camera.pitch = pitch.to_radians();
        }
        Self {
            assets,
            project: project.clone(),
            ticks: 0,
            server,
            client,
            scripts,
            clock: Instant::now(),
            arrived: false,
            lost: false,
            controls,
            audio: None,
            sounds: Vec::new(),
            player: None,
            walkers: HashMap::new(),
            always_fly: camera.is_some(),
            flying: camera.is_some(),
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

    pub fn turn(&mut self, yaw: f32) {
        match &mut self.player {
            Some(player) if !self.flying => player.yaw += yaw,
            _ => self.fly_camera.yaw += yaw,
        }
    }

    pub fn enter(&mut self, world: &mut World) {
        self.advance(world, 0.0, false);
        update_transforms(world);
    }

    fn advance(&mut self, world: &mut World, dt: f32, simulate: bool) {
        self.ticks += 1;
        if self.ticks.is_multiple_of(TICKS_BETWEEN_LOOKS) {
            for file in self.assets.refresh() {
                log::info!("reloaded {file}");
            }
        }
        let now = self.clock.elapsed();
        let input = self.input(dt);
        self.client.send(now, input);
        if let Some(server) = &mut self.server {
            if simulate {
                server.tick(now);
            } else {
                server.exchange(now);
            }
        }
        self.client.receive(world, &self.assets, dt);
        match self.client.status() {
            Status::Connected if !self.arrived => self.arrive(world),
            Status::Closed(reason) if !self.lost => {
                self.lost = true;
                log::error!("not connected: {reason}");
            }
            _ => {}
        }
        self.find_player(world);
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
            }
        }
        self.run_scripts(world, dt);
        self.follow_walkers(world);
    }

    fn run_scripts(&mut self, world: &mut World, dt: f32) {
        self.scripts.set_players(self.client.player());
        self.scripts.tick(world, dt);
        for sound in self.scripts.take_sounds() {
            self.play(sound.file, sound.position, sound.volume);
        }
    }

    fn arrive(&mut self, world: &mut World) {
        self.arrived = true;
        if !self.always_fly {
            update_transforms(world);
            self.fly_camera = starting_camera(world, &self.assets);
            self.settings.camera = self.fly_camera.camera();
        }
        self.start = self.fly_camera.clone();
    }

    fn find_player(&mut self, world: &mut World) {
        let found = self.client.player().filter(|&e| world.has::<Transform>(e));
        if found != self.player.as_ref().map(|player| player.entity) {
            self.player = found.map(|entity| {
                let place = world.get::<Transform>(entity);
                let turn = place.map_or(Quat::IDENTITY, |place| place.rotation);
                Player {
                    entity,
                    yaw: turn.to_euler(EulerRot::YXZ).0,
                    pitch: 0.0,
                    walk: Vec2::ZERO,
                    run: false,
                    jump: 0.0,
                    interact: false,
                    step: [0.0; 2],
                }
            });
        }
        let Some(player) = &self.player else { return };
        if let Some(mut place) = world.get_mut::<Transform>(player.entity) {
            place.rotation = Quat::from_rotation_y(player.yaw);
        }
        if !self.flying {
            world.insert(player.entity, Hidden);
        } else {
            world.remove::<Hidden>(player.entity);
        }
    }

    fn input(&mut self, dt: f32) -> PlayerInput {
        let Some(player) = &mut self.player else {
            return PlayerInput::default();
        };
        let mut input = PlayerInput {
            yaw: player.yaw,
            pitch: player.pitch,
            ..Default::default()
        };
        if !self.flying {
            let turn = Quat::from_rotation_y(player.yaw);
            input.direction = turn * Vec3::new(player.walk.x, 0.0, -player.walk.y);
            input.run = player.run;
            input.jump = player.jump > 0.0;
            input.interact = player.interact;
        }
        player.interact = false;
        player.jump -= dt;
        input
    }

    fn view(&self, world: &World, alpha: f32) -> FlyCamera {
        let mut view = self.fly_camera.clone();
        let Some(player) = self.player.as_ref().filter(|_| !self.flying) else {
            return view;
        };
        view.yaw = player.yaw;
        view.pitch = player.pitch;
        if let (Some(character), Some(place)) = (
            world.get::<Character>(player.entity),
            world.get::<GlobalTransform>(player.entity),
        ) {
            let [before, after] = player.step;
            let height = character.eye_height() + before + (after - before) * alpha;
            view.position = Vec3::from(place.at(alpha).translation) + Vec3::Y * height;
        }
        view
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
                player.step = [player.step[1], player.step[1] * 0.8 - climbed];
                if old.motion.grounded && motion.velocity.y > 0.5 {
                    player.jump = 0.0;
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

    pub fn script_problem(&self) -> Option<&str> {
        let server = self.server.as_ref().and_then(GameServer::script_problem);
        server.or(self.scripts.problem())
    }

    pub fn draw_hud(&self, world: &World, painter: &egui::Painter, screen: egui::Rect) {
        let walking = self.player.as_ref().filter(|_| !self.flying);
        let target = walking.and_then(|player| world.get::<LooksAt>(player.entity).map(|at| at.0));
        let prompt = target.and_then(|target| {
            let text = world.get::<Usable>(target)?;
            let key = self.controls.key_for("use")?;
            Some(format!("{key}   {}", text.0))
        });
        hud::draw(
            painter,
            screen,
            walking.is_some(),
            prompt.as_deref(),
            &self.scripts.screen(),
        );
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

impl Game for Sandbox {
    fn assets(&self) -> Rc<Assets> {
        self.assets.clone()
    }

    fn tick(&mut self, world: &mut World, dt: f32) {
        self.advance(world, dt, true);
    }

    fn update(&mut self, world: &World, dt: f32, input: &Input) {
        if self.project.free_camera && self.player.is_some() && self.controls.pressed(input, "fly")
        {
            if !self.flying {
                self.fly_camera = self.view(world, 1.0);
            }
            self.flying = !self.flying;
        }
        match &mut self.player {
            Some(player) if !self.flying => {
                let turn = self.controls.look(input, dt);
                player.yaw -= turn.x;
                player.pitch = (player.pitch + turn.y).clamp(-STEEPEST_PITCH, STEEPEST_PITCH);
                player.walk = self.controls.stick(input, "move");
                player.run = self.controls.held(input, "run");
                if self.controls.pressed(input, "jump") {
                    player.jump = EARLY_JUMP;
                }
                player.interact |= self.controls.pressed(input, "use");
            }
            _ => self.fly_camera.update(dt, input, &self.controls),
        }
        let view = self.view(world, 1.0);
        if let Some(audio) = &mut self.audio {
            let turn = Quat::from_euler(EulerRot::YXZ, view.yaw, view.pitch, 0.0);
            audio.update(&self.assets, world, view.position, turn);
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

    fn frame(&self, world: &World, alpha: f32) -> Frame {
        Frame {
            camera: self.view(world, alpha).camera(),
            exposure: self.settings.exposure * self.exposure_stops.exp2(),
            alpha,
            ..self.settings
        }
    }

    fn wants_mouse(&self) -> bool {
        self.player.is_some()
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

    fn debug_ui(&mut self, world: &mut World, ui: &mut egui::Ui) {
        self.connection_ui(ui);
        if let Some(problem) = self.script_problem() {
            ui.colored_label(egui::Color32::LIGHT_RED, problem);
        }
        let view = self.view(world, 1.0);
        ui.label(format!(
            "Camera {:.1},{:.1},{:.1},{:.0},{:.0}",
            view.position.x,
            view.position.y,
            view.position.z,
            view.yaw.to_degrees(),
            view.pitch.to_degrees(),
        ));
        let walker = self.player.as_ref().filter(|_| !self.flying);
        match walker.and_then(|player| self.walkers.get(&player.entity)) {
            Some(Walker { motion, .. }) => ui.label(format!(
                "Walking, {:.1} m/s{}",
                motion.velocity.with_y(0.0).length(),
                if motion.grounded { "" } else { ", in the air" },
            )),
            None => ui.label(format!("Flying, {:.1} m/s", view.speed)),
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
