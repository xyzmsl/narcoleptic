use std::rc::Rc;

use glam::{EulerRot, Quat, Vec2, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_audio::{Audio, Bus};
use narcoleptic_ecs::{Component, Entity, World};
use narcoleptic_physics::{Character, CharacterInput, CharacterMotion, Impact, Physics};
use narcoleptic_render::{Camera, Frame};
use narcoleptic_runtime::{Controls, FlyCamera, Game, Input, STEEPEST_PITCH, egui};
use narcoleptic_scene::{GlobalTransform, Transform};

const EYES_BELOW_TOP: f32 = 0.12;
const EARLY_JUMP: f32 = 0.12;
const STRIDE: f32 = 1.9;
const LOWEST: f32 = -20.0;
const QUIETEST_IMPACT: f32 = 0.6;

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

pub struct Sandbox {
    assets: Rc<Assets>,
    physics: Physics,
    controls: Controls,
    audio: Option<Audio>,
    sounds: Vec<Sound>,
    player: Option<Player>,
    flying: bool,
    fly_camera: FlyCamera,
    start: FlyCamera,
    settings: Frame,
    exposure_stops: f32,
    effects_volume: f32,
    music_volume: f32,
}

struct Sound {
    file: &'static str,
    position: Vec3,
    volume: f32,
}

struct Player {
    entity: Entity,
    start: Vec3,
    yaw: f32,
    pitch: f32,
    walk: Vec2,
    run: bool,
    jump: f32,
    step: [f32; 2],
    walked: f32,
}

impl Sandbox {
    pub fn new(world: &World, assets: Rc<Assets>, controls: Controls, camera: FlyCamera) -> Self {
        let mut player = None;
        world.each::<(&Character, &Transform)>(|entity, (_, transform)| {
            let (yaw, _, _) = transform.rotation.to_euler(EulerRot::YXZ);
            player.get_or_insert(Player {
                entity,
                start: transform.translation,
                yaw,
                pitch: 0.0,
                walk: Vec2::ZERO,
                run: false,
                jump: 0.0,
                step: [0.0; 2],
                walked: 0.0,
            });
        });
        Self {
            assets,
            physics: Physics::default(),
            controls,
            audio: None,
            sounds: Vec::new(),
            flying: player.is_none(),
            player,
            settings: Frame::new(camera.camera()),
            start: camera.clone(),
            fly_camera: camera,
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

    pub fn fly(&mut self) {
        self.flying = true;
    }

    pub fn turn(&mut self, yaw: f32) {
        match &mut self.player {
            Some(player) if !self.flying => player.yaw += yaw,
            _ => self.fly_camera.yaw += yaw,
        }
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
            let height = character.height - EYES_BELOW_TOP + before + (after - before) * alpha;
            view.position = Vec3::from(place.at(alpha).translation) + Vec3::Y * height;
        }
        view
    }

    fn play(&mut self, file: &'static str, position: Vec3, volume: f32) {
        if self.audio.is_some() {
            self.sounds.push(Sound {
                file,
                position,
                volume,
            });
        }
    }

    fn impact_sounds(&mut self, world: &World, impacts: &[Impact]) {
        for impact in impacts {
            let walked = impact
                .entities
                .iter()
                .any(|&entity| world.has::<Character>(entity));
            if !walked && impact.speed > QUIETEST_IMPACT {
                let volume = (impact.speed / 8.0).min(1.0);
                self.play("sounds/impact.wav", impact.position, volume);
            }
        }
    }

    fn control_player(&mut self, world: &mut World, dt: f32) {
        let Some(player) = &mut self.player else {
            return;
        };
        let mut input = CharacterInput::default();
        if !self.flying {
            let turn = Quat::from_rotation_y(player.yaw);
            input.direction = turn * Vec3::new(player.walk.x, 0.0, -player.walk.y);
            input.run = player.run;
            input.jump = player.jump > 0.0;
            if let Some(mut transform) = world.get_mut::<Transform>(player.entity) {
                transform.rotation = turn;
            }
        }
        player.jump -= dt;
        if world.contains(player.entity) {
            world.insert(player.entity, input);
        }
    }

    fn follow_player(&mut self, world: &World, before: Option<(Vec3, CharacterMotion)>) {
        let (Some(player), Some((from, old))) = (&mut self.player, before) else {
            return;
        };
        let Some((to, new)) = place_and_motion(world, player.entity) else {
            return;
        };
        player.step[0] = player.step[1];
        player.step[1] *= 0.8;
        let mut sound = None;
        if old.grounded && new.grounded {
            player.step[1] -= to.y - from.y;
            player.walked += (to - from).with_y(0.0).length();
            if player.walked > STRIDE {
                player.walked = 0.0;
                sound = Some(("sounds/step.wav", if player.run { 0.5 } else { 0.3 }));
            }
        } else if old.grounded && new.velocity.y > 0.5 {
            player.jump = 0.0;
            sound = Some(("sounds/jump.wav", 0.4));
        } else if new.grounded {
            player.walked = 0.0;
            let speed = -old.velocity.y;
            sound = Some(("sounds/land.wav", (speed / 10.0).clamp(0.1, 1.0)));
        }
        if to.y < LOWEST {
            if let Some(mut transform) = world.get_mut::<Transform>(player.entity) {
                transform.translation = player.start;
            }
            if let Some(mut motion) = world.get_mut::<CharacterMotion>(player.entity) {
                *motion = CharacterMotion::default();
            }
        }
        if let Some((file, volume)) = sound {
            self.play(file, to, volume);
        }
    }
}

fn place_and_motion(world: &World, entity: Entity) -> Option<(Vec3, CharacterMotion)> {
    let place = world.get::<Transform>(entity)?.translation;
    Some((place, *world.get::<CharacterMotion>(entity)?))
}

impl Game for Sandbox {
    fn tick(&mut self, world: &mut World, dt: f32) {
        world.each::<(&mut Transform, &Spin)>(|_, (transform, spin)| {
            let angle = spin.degrees_per_second.to_radians() * dt;
            let turn = Quat::from_axis_angle(spin.axis.normalize_or(Vec3::Y), angle);
            transform.rotation = (turn * transform.rotation).normalize();
        });
        self.control_player(world, dt);
        let player = self.player.as_ref();
        let before = player.and_then(|player| place_and_motion(world, player.entity));
        let impacts = self.physics.step(world, &self.assets, dt);
        self.impact_sounds(world, &impacts);
        self.follow_player(world, before);
    }

    fn update(&mut self, world: &World, dt: f32, input: &Input) {
        if self.controls.pressed(input, "fly") && self.player.is_some() {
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
                audio.play_at(&self.assets, file, position, volume, speed);
            }
        }
    }

    fn frame(&self, world: &World, alpha: f32) -> Frame {
        let camera: Camera = self.view(world, alpha).camera();
        Frame {
            camera,
            exposure: self.settings.exposure * self.exposure_stops.exp2(),
            ..self.settings
        }
    }

    fn wants_mouse(&self) -> bool {
        self.player.is_some()
    }

    fn debug_ui(&mut self, world: &mut World, ui: &mut egui::Ui) {
        let view = self.view(world, 1.0);
        ui.label(format!(
            "Camera {:.1},{:.1},{:.1},{:.0},{:.0}",
            view.position.x,
            view.position.y,
            view.position.z,
            view.yaw.to_degrees(),
            view.pitch.to_degrees(),
        ));
        let motion = self.player.as_ref().filter(|_| !self.flying);
        let motion = motion.and_then(|player| place_and_motion(world, player.entity));
        match motion {
            Some((_, motion)) => ui.label(format!(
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
            ui.label("Click: look around (Esc to stop)\nWASD: walk, Shift: run, Space: jump\nF: fly or walk, F11: full screen");
        } else {
            ui.label("Hold right mouse: look\nWASD, Q, E: move\nShift: faster, scroll: speed\nF11: full screen");
        }
    }
}
