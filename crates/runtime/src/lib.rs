mod controls;
mod fly_camera;
mod gamepad;
mod input;
mod overlay;
mod windowed;

pub use controls::{ButtonSource, Controls, StickSource, key_name};
pub use egui;
pub use fly_camera::{FlyCamera, STEEPEST_PITCH};
pub use input::{Input, KeyCode, MouseButton, PadButton};
pub use narcoleptic_render::{Area, Camera, Frame};
pub use windowed::{WindowOptions, run};

pub use narcoleptic_core::TICK_RATE;
use std::rc::Rc;

use narcoleptic_assets::Assets;
use narcoleptic_ecs::World;
use narcoleptic_scene::update_transforms;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mouse {
    #[default]
    Drag,
    Look,
    Pointer,
}

pub trait Game {
    fn assets(&self) -> Rc<Assets>;

    fn tick(&mut self, world: &mut World, dt: f32);

    fn take_input(&mut self, world: &mut World, dt: f32, input: &Input);

    fn update(&mut self, world: &mut World, dt: f32, alpha: f32);

    fn frame(&self, world: &World, alpha: f32) -> Frame;

    fn mouse(&self) -> Mouse {
        Mouse::Drag
    }

    fn time_scale(&self) -> f32 {
        1.0
    }

    fn screen_ui(&mut self, _world: &mut World, _ui: &mut egui::Ui) {}

    fn pointer_in_view(&self) -> Option<bool> {
        None
    }

    fn title(&self) -> Option<String> {
        None
    }

    fn may_close(&mut self) -> bool {
        true
    }

    fn wants_to_close(&self) -> bool {
        false
    }

    fn debug_ui(&mut self, _world: &mut World, _ui: &mut egui::Ui) {}
}

pub fn run_ticks(game: &mut impl Game, world: &mut World, ticks: u32) {
    for _ in 0..ticks {
        game.tick(world, 1.0 / TICK_RATE as f32);
        update_transforms(world);
    }
}
