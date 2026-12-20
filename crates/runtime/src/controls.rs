use std::{cell::RefCell, collections::BTreeMap, collections::HashSet};

use anyhow::Result;
use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::{Input, KeyCode, MouseButton, input::PadButton};

const LOOK: &str = "look";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Controls {
    pub mouse_sensitivity: f32,
    pub stick_speed: f32,
    pub dead_zone: f32,
    pub invert_y: bool,
    pub buttons: BTreeMap<String, Vec<ButtonSource>>,
    pub sticks: BTreeMap<String, Vec<StickSource>>,
    #[serde(skip)]
    missing: RefCell<HashSet<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ButtonSource {
    Key(KeyCode),
    Mouse(MouseButton),
    Pad(PadButton),
}

impl ButtonSource {
    pub fn name(&self) -> String {
        match self {
            Self::Key(key) => key_name(*key),
            Self::Mouse(button) => format!("{button:?} mouse"),
            Self::Pad(button) => format!("Pad {button:?}"),
        }
    }
}

pub fn key_name(key: KeyCode) -> String {
    let name = format!("{key:?}");
    let short = name.strip_prefix("Key").or(name.strip_prefix("Digit"));
    short.unwrap_or(&name).to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum StickSource {
    Keys {
        up: KeyCode,
        left: KeyCode,
        down: KeyCode,
        right: KeyCode,
    },
    LeftStick,
    RightStick,
}

impl Controls {
    pub fn parse(text: &str) -> Result<Self> {
        Ok(ron::from_str(text)?)
    }

    pub fn write(&self) -> Result<String> {
        let style = ron::ser::PrettyConfig::new().new_line("\n").depth_limit(2);
        Ok(ron::ser::to_string_pretty(self, style)? + "\n")
    }

    pub fn button_names(&self) -> Vec<String> {
        self.buttons.keys().cloned().collect()
    }

    pub fn stick_names(&self) -> Vec<String> {
        let names = self.sticks.keys().filter(|name| *name != LOOK);
        names.cloned().collect()
    }

    pub fn key_for(&self, action: &str) -> Option<String> {
        self.sources(&self.buttons, action)
            .iter()
            .find_map(|source| match source {
                ButtonSource::Key(key) => Some(key_name(*key)),
                _ => None,
            })
    }

    pub fn held(&self, input: &Input, action: &str) -> bool {
        self.sources(&self.buttons, action)
            .iter()
            .any(|source| match source {
                ButtonSource::Key(key) => input.key(*key),
                ButtonSource::Mouse(button) => input.mouse_button(*button),
                ButtonSource::Pad(button) => input.pad_button(*button),
            })
    }

    pub fn pressed(&self, input: &Input, action: &str) -> bool {
        self.sources(&self.buttons, action)
            .iter()
            .any(|source| match source {
                ButtonSource::Key(key) => input.key_pressed(*key),
                ButtonSource::Mouse(button) => input.mouse_button_pressed(*button),
                ButtonSource::Pad(button) => input.pad_button_pressed(*button),
            })
    }

    pub fn stick(&self, input: &Input, action: &str) -> Vec2 {
        let axis = |negative, positive| {
            f32::from(u8::from(input.key(positive))) - f32::from(u8::from(input.key(negative)))
        };
        self.sources(&self.sticks, action)
            .iter()
            .map(|source| match *source {
                StickSource::Keys {
                    up,
                    left,
                    down,
                    right,
                } => Vec2::new(axis(left, right), axis(down, up)),
                StickSource::LeftStick => self.without_dead_zone(input.left_stick()),
                StickSource::RightStick => self.without_dead_zone(input.right_stick()),
            })
            .sum::<Vec2>()
            .clamp_length_max(1.0)
    }

    pub fn look(&self, input: &Input, dt: f32) -> Vec2 {
        let mut turn = self.stick(input, LOOK) * self.stick_speed * dt;
        if input.mouse_captured() {
            turn += input.mouse_motion() * Vec2::new(1.0, -1.0) * self.mouse_sensitivity;
        }
        if self.invert_y {
            turn.y = -turn.y;
        }
        turn
    }

    fn without_dead_zone(&self, stick: Vec2) -> Vec2 {
        let length = stick.length();
        if length <= self.dead_zone {
            return Vec2::ZERO;
        }
        let rest = (1.0 - self.dead_zone).max(f32::EPSILON);
        stick / length * ((length - self.dead_zone) / rest).min(1.0)
    }

    fn sources<'a, T>(&self, actions: &'a BTreeMap<String, Vec<T>>, action: &str) -> &'a [T] {
        if let Some(sources) = actions.get(action) {
            return sources;
        }
        if self.missing.borrow_mut().insert(action.to_owned()) {
            log::warn!("the controls have no action called \"{action}\"");
        }
        &[]
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const EXAMPLE: &str = "(
        mouse_sensitivity: 0.01,
        stick_speed: 2.0,
        dead_zone: 0.2,
        invert_y: false,
        buttons: {
            \"jump\": [Key(Space), Mouse(Left), Pad(South)],
            \"run\": [Key(ShiftLeft)],
            \"up\": [Key(KeyE)],
            \"down\": [Key(KeyQ)],
        },
        sticks: {
            \"move\": [Keys(up: KeyW, left: KeyA, down: KeyS, right: KeyD), LeftStick],
            \"look\": [RightStick],
        },
    )";

    #[test]
    fn every_source_triggers_its_action() {
        let controls = Controls::parse(EXAMPLE).unwrap();
        let press: [fn(&mut Input, bool); 3] = [
            |input, down| input.set_key(KeyCode::Space, down),
            |input, down| input.set_mouse_button(MouseButton::Left, down),
            |input, down| input.set_pad_button(PadButton::South, down),
        ];
        for set in press {
            let mut input = Input::default();
            assert!(!controls.held(&input, "jump"));
            set(&mut input, true);
            assert!(controls.held(&input, "jump") && controls.pressed(&input, "jump"));
            assert!(!controls.held(&input, "run"));
            input.end_frame();
            set(&mut input, true);
            assert!(controls.held(&input, "jump") && !controls.pressed(&input, "jump"));
            set(&mut input, false);
            assert!(!controls.held(&input, "jump"));
            set(&mut input, true);
            set(&mut input, false);
            assert!(!controls.held(&input, "jump") && controls.pressed(&input, "jump"));
        }
        assert!(!controls.held(&Input::default(), "no such action"));
        assert_eq!(controls.key_for("up").as_deref(), Some("E"));
        assert_eq!(controls.key_for("jump").as_deref(), Some("Space"));
        assert_eq!(controls.key_for("no such action"), None);
    }

    #[test]
    fn sticks_and_keys_give_directions() {
        let controls = Controls::parse(EXAMPLE).unwrap();
        let mut input = Input::default();
        input.set_key(KeyCode::KeyW, true);
        assert_eq!(controls.stick(&input, "move"), Vec2::Y);
        input.set_key(KeyCode::KeyD, true);
        let diagonal = controls.stick(&input, "move");
        assert!(diagonal.x > 0.7 && diagonal.y > 0.7 && diagonal.length() < 1.0001);
        input.set_key(KeyCode::KeyA, true);
        assert_eq!(controls.stick(&input, "move"), Vec2::Y);

        input.release_all();
        input.set_sticks(Vec2::new(0.15, 0.0), Vec2::ZERO);
        assert_eq!(controls.stick(&input, "move"), Vec2::ZERO);
        input.set_sticks(Vec2::new(0.6, 0.0), Vec2::ZERO);
        assert!((controls.stick(&input, "move").x - 0.5).abs() < 1e-5);
        input.set_sticks(Vec2::new(-1.0, 0.0), Vec2::ZERO);
        assert_eq!(controls.stick(&input, "move"), Vec2::NEG_X);
    }

    #[test]
    fn looking_needs_a_captured_mouse_or_a_stick() {
        let mut controls = Controls::parse(EXAMPLE).unwrap();
        let mut input = Input::default();
        input.add_motion(Vec2::new(10.0, -20.0));
        assert_eq!(controls.look(&input, 0.5), Vec2::ZERO);
        input.set_mouse_captured(true);
        assert!(controls.look(&input, 0.5).distance(Vec2::new(0.1, 0.2)) < 1e-5);
        input.end_frame();
        input.set_sticks(Vec2::ZERO, Vec2::Y);
        assert!(controls.look(&input, 0.5).distance(Vec2::Y) < 1e-5);
        controls.invert_y = true;
        assert!(controls.look(&input, 0.5).distance(Vec2::NEG_Y) < 1e-5);
    }

    #[test]
    fn controls_survive_saving() {
        let controls = Controls::parse(EXAMPLE).unwrap();
        let text = controls.write().unwrap();
        let again = Controls::parse(&text).unwrap();
        assert_eq!(again.buttons, controls.buttons);
        assert_eq!(again.sticks, controls.sticks);
        assert_eq!(again.write().unwrap(), text);
    }

    #[test]
    fn mistakes_in_the_file_are_found() {
        for (right, wrong) in [
            ("Key(Space)", "Key(Spacebar)"),
            ("dead_zone", "deadzone"),
            ("LeftStick", "Left"),
        ] {
            let error = Controls::parse(&EXAMPLE.replace(right, wrong)).unwrap_err();
            assert!(error.to_string().contains(':'), "has a place: {error}");
        }
    }
}
