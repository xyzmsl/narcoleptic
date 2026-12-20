use std::rc::Rc;

use glam::{Quat, Vec2, Vec3};
use narcoleptic_ecs::{Entity, World};
use narcoleptic_scene::{CameraView, PlayerCamera};
use serde::{Deserialize, Serialize};

use crate::CharacterInput;

pub const MOST_BUTTONS: usize = 32;
pub const MOST_STICKS: usize = 4;
pub const SEEN_STEPS: u32 = 16;
const LONGEST_NAME: usize = 40;
const FULL: f32 = 127.0;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actions {
    pub buttons: Vec<String>,
    pub sticks: Vec<String>,
}

impl Default for Actions {
    fn default() -> Self {
        Self {
            buttons: ["jump", "run", "use"].map(str::to_owned).into(),
            sticks: vec!["move".to_owned()],
        }
    }
}

impl Actions {
    pub fn is_valid(&self) -> bool {
        self.buttons.len() <= MOST_BUTTONS
            && self.sticks.len() <= MOST_STICKS
            && self
                .buttons
                .iter()
                .chain(&self.sticks)
                .all(|name| name.len() <= LONGEST_NAME)
    }

    pub fn button(&self, name: &str) -> Option<usize> {
        self.buttons.iter().position(|other| other == name)
    }

    pub fn stick(&self, name: &str) -> Option<usize> {
        self.sticks.iter().position(|other| other == name)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerInput {
    pub held: u32,
    pub pressed: u32,
    pub sticks: [[i8; 2]; MOST_STICKS],
    pub heading: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub seen: u32,
}

impl PlayerInput {
    pub fn is_valid(&self) -> bool {
        self.heading.is_finite() && self.yaw.is_finite() && self.pitch.is_finite()
    }

    pub fn set_stick(&mut self, index: usize, value: Vec2) {
        let value = value.clamp_length_max(1.0) * FULL;
        self.sticks[index] = [value.x.round() as i8, value.y.round() as i8];
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlayerIntent {
    pub actions: Rc<Actions>,
    pub input: PlayerInput,
    pub aims: bool,
    pub sideways: bool,
    exact: Option<CharacterInput>,
}

impl PlayerIntent {
    pub fn from_player(actions: Rc<Actions>, input: PlayerInput) -> Self {
        Self {
            actions,
            input,
            aims: true,
            sideways: false,
            exact: None,
        }
    }

    pub fn watched_by(mut self, world: &World, character: Entity) -> Self {
        let camera = world.get::<PlayerCamera>(character);
        self.sideways = camera.is_some_and(|camera| camera.view == CameraView::Side);
        self
    }

    pub fn from_character(actions: Rc<Actions>, character: &CharacterInput, turn: Quat) -> Self {
        let mut input = PlayerInput::default();
        let direction = character.direction;
        if let Some(stick) = actions.stick("move") {
            input.set_stick(stick, Vec2::new(direction.x, -direction.z));
        }
        for (name, on) in [("run", character.run), ("jump", character.jump)] {
            if let Some(i) = actions.button(name).filter(|_| on) {
                input.held |= 1 << i;
                input.pressed |= 1 << i;
            }
        }
        let forward = turn * Vec3::NEG_Z;
        input.yaw = (-forward.x).atan2(-forward.z);
        Self {
            actions,
            input,
            aims: false,
            sideways: false,
            exact: Some(*character),
        }
    }

    pub fn held(&self, name: &str) -> Option<bool> {
        self.bit(self.input.held, name)
    }

    pub fn pressed(&self, name: &str) -> Option<bool> {
        self.bit(self.input.pressed, name)
    }

    fn bit(&self, bits: u32, name: &str) -> Option<bool> {
        match self.actions.button(name) {
            Some(i) => Some(bits & 1 << i != 0),
            None => self.exact.map(|_| false),
        }
    }

    pub fn stick(&self, name: &str) -> Option<Vec2> {
        let Some(i) = self.actions.stick(name) else {
            return self.exact.map(|_| Vec2::ZERO);
        };
        let [x, y] = self.input.sticks[i];
        Some((Vec2::new(f32::from(x), f32::from(y)) / FULL).clamp_length_max(1.0))
    }

    pub fn direction(&self) -> Vec3 {
        if let Some(exact) = self.exact {
            return exact.direction;
        }
        let mut stick = self.stick("move").unwrap_or_default();
        if self.sideways {
            stick.y = 0.0;
        }
        Quat::from_rotation_y(self.input.heading) * Vec3::new(stick.x, 0.0, -stick.y)
    }

    pub fn aim(&self) -> Vec3 {
        aim(self.input.yaw, self.input.pitch)
    }

    pub fn character(&self) -> CharacterInput {
        if let Some(exact) = self.exact {
            return exact;
        }
        CharacterInput {
            direction: self.direction(),
            run: self.held("run").unwrap_or(false),
            jump: self.pressed("jump").unwrap_or(false),
        }
    }
}

pub fn aim(yaw: f32, pitch: f32) -> Vec3 {
    Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch) * Vec3::NEG_Z
}

pub fn angles(direction: Vec3) -> Option<(f32, f32)> {
    let direction = direction.try_normalize()?;
    let yaw = (-direction.x).atan2(-direction.z);
    Some((yaw, direction.y.clamp(-1.0, 1.0).asin()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inputs_become_directions() {
        let actions = Rc::new(Actions::default());
        let mut input = PlayerInput {
            heading: std::f32::consts::FRAC_PI_2,
            held: 2,
            pressed: 1,
            ..Default::default()
        };
        input.set_stick(0, Vec2::new(0.0, 3.0));
        let intent = PlayerIntent::from_player(actions.clone(), input);
        assert!(intent.direction().distance(Vec3::NEG_X) < 1e-5);
        assert_eq!(intent.held("run"), Some(true));
        assert_eq!(intent.pressed("run"), Some(false));
        assert_eq!(intent.held("fire"), None);
        let character = intent.character();
        assert!(character.run && character.jump);
        let turn = Quat::from_rotation_y(1.0);
        let again = PlayerIntent::from_character(actions, &character, turn);
        assert!(again.direction().distance(Vec3::NEG_X) < 1e-5);
        assert_eq!(again.held("fire"), Some(false), "it has no controls");
        assert!(again.character().jump && (again.input.yaw - 1.0).abs() < 1e-5);
    }

    #[test]
    fn directions_have_angles() {
        for direction in [Vec3::X, Vec3::new(0.3, -0.6, 0.7).normalize()] {
            let (yaw, pitch) = angles(direction).unwrap();
            assert!(aim(yaw, pitch).distance(direction) < 1e-5);
        }
        assert_eq!(angles(Vec3::ZERO), None);
    }
}
