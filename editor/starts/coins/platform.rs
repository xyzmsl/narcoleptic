use std::f32::consts::PI;

use narcoleptic::*;

#[derive(Default)]
pub struct Platform {
    from: Vector,
    by: Vector,
    seconds: f32,
}

impl Script for Platform {
    fn start(&mut self, me: Entity) {
        let place: Transform = me.get().unwrap_or_default();
        self.from = place.translation;
        self.by = me.data("by").vector();
        self.seconds = me.data("seconds").number().max(0.1);
    }

    fn tick(&mut self, me: Entity, _: f32) {
        let part = 0.5 - 0.5 * (world::time() as f32 / self.seconds * PI).cos();
        me.change(|place: &mut Transform| place.translation = self.from + self.by * part);
    }
}
