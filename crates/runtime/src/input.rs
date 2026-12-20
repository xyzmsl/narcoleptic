use std::collections::HashSet;

pub use gilrs::Button as PadButton;
use glam::Vec2;
pub use winit::{event::MouseButton, keyboard::KeyCode};

use crate::ButtonSource;

#[derive(Debug, Default)]
pub struct Input {
    keys: Buttons<KeyCode>,
    mouse_buttons: Buttons<MouseButton>,
    pad_buttons: Buttons<PadButton>,
    left_stick: Vec2,
    right_stick: Vec2,
    mouse_motion: Vec2,
    mouse_captured: bool,
    pointer: Option<Vec2>,
    scroll: f32,
}

#[derive(Debug)]
struct Buttons<T> {
    held: HashSet<T>,
    pressed: HashSet<T>,
}

impl<T> Default for Buttons<T> {
    fn default() -> Self {
        Self {
            held: HashSet::new(),
            pressed: HashSet::new(),
        }
    }
}

impl<T: Copy + Eq + std::hash::Hash> Buttons<T> {
    fn set(&mut self, button: T, down: bool) {
        if !down {
            self.held.remove(&button);
        } else if self.held.insert(button) {
            self.pressed.insert(button);
        }
    }
}

impl Input {
    pub fn key(&self, key: KeyCode) -> bool {
        self.keys.held.contains(&key)
    }

    pub fn key_pressed(&self, key: KeyCode) -> bool {
        self.keys.pressed.contains(&key)
    }

    pub fn mouse_button(&self, button: MouseButton) -> bool {
        self.mouse_buttons.held.contains(&button)
    }

    pub fn mouse_button_pressed(&self, button: MouseButton) -> bool {
        self.mouse_buttons.pressed.contains(&button)
    }

    pub fn pad_button(&self, button: PadButton) -> bool {
        self.pad_buttons.held.contains(&button)
    }

    pub fn pad_button_pressed(&self, button: PadButton) -> bool {
        self.pad_buttons.pressed.contains(&button)
    }

    pub fn newly_pressed(&self) -> Option<ButtonSource> {
        let key = self.keys.pressed.iter().map(|key| ButtonSource::Key(*key));
        let pad = self.pad_buttons.pressed.iter();
        key.chain(pad.map(|button| ButtonSource::Pad(*button)))
            .next()
    }

    pub fn left_stick(&self) -> Vec2 {
        self.left_stick
    }

    pub fn right_stick(&self) -> Vec2 {
        self.right_stick
    }

    pub fn mouse_motion(&self) -> Vec2 {
        self.mouse_motion
    }

    pub fn mouse_captured(&self) -> bool {
        self.mouse_captured
    }

    pub fn pointer(&self) -> Option<Vec2> {
        self.pointer.filter(|_| !self.mouse_captured)
    }

    pub fn set_pointer(&mut self, pointer: Option<Vec2>) {
        self.pointer = pointer;
    }

    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    pub fn set_key(&mut self, key: KeyCode, down: bool) {
        self.keys.set(key, down);
    }

    pub fn set_mouse_button(&mut self, button: MouseButton, down: bool) {
        self.mouse_buttons.set(button, down);
    }

    pub fn set_pad_button(&mut self, button: PadButton, down: bool) {
        self.pad_buttons.set(button, down);
    }

    pub fn set_sticks(&mut self, left: Vec2, right: Vec2) {
        self.left_stick = left;
        self.right_stick = right;
    }

    pub fn set_mouse_captured(&mut self, captured: bool) {
        self.mouse_captured = captured;
    }

    pub fn add_motion(&mut self, motion: Vec2) {
        self.mouse_motion += motion;
    }

    pub fn add_scroll(&mut self, steps: f32) {
        self.scroll += steps;
    }

    pub fn end_frame(&mut self) {
        self.keys.pressed.clear();
        self.mouse_buttons.pressed.clear();
        self.pad_buttons.pressed.clear();
        self.mouse_motion = Vec2::ZERO;
        self.scroll = 0.0;
    }

    pub fn release_all(&mut self) {
        *self = Self {
            pointer: self.pointer,
            ..Self::default()
        };
    }
}
