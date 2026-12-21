use narcoleptic::*;

#[derive(Default)]
pub struct Example;

impl Script for Example {
    fn start(&mut self, me: Entity) {}

    fn tick(&mut self, me: Entity, dt: f32) {}
}
