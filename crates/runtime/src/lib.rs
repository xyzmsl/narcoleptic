mod controls;
mod fly_camera;
mod gamepad;
mod input;
mod overlay;
mod windowed;

pub use controls::Controls;
pub use egui;
pub use fly_camera::{FlyCamera, STEEPEST_PITCH};
pub use input::{Input, KeyCode, MouseButton, PadButton};
pub use windowed::{WindowOptions, run};

pub use narcoleptic_core::TICK_RATE;
use narcoleptic_ecs::World;
use narcoleptic_render::Frame;
use narcoleptic_scene::update_transforms;

pub trait Game {
    fn tick(&mut self, world: &mut World, dt: f32);

    fn update(&mut self, world: &World, dt: f32, input: &Input);

    fn frame(&self, world: &World, alpha: f32) -> Frame;

    fn wants_mouse(&self) -> bool {
        false
    }

    fn time_scale(&self) -> f32 {
        1.0
    }

    fn screen_ui(&mut self, _world: &World, _context: &egui::Context) {}

    fn debug_ui(&mut self, _world: &mut World, _ui: &mut egui::Ui) {}
}

pub fn run_ticks(game: &mut impl Game, world: &mut World, ticks: u32) {
    for _ in 0..ticks {
        game.tick(world, 1.0 / TICK_RATE as f32);
        update_transforms(world);
    }
}
