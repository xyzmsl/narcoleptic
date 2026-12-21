use narcoleptic::*;

#[derive(Default)]
pub struct Level;

impl Script for Level {
    fn tick(&mut self, me: Entity, _: f32) {
        match me.data("left").whole() {
            0 => screen::show("goal", "The gate is open"),
            left => screen::show("goal", format!("Guards left: {left}")),
        }
    }
}
