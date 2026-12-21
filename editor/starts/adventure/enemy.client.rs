use narcoleptic::*;

#[derive(Default)]
pub struct Enemy;

impl Script for Enemy {
    fn tick(&mut self, me: Entity, _: f32) {
        let health = me.data("health");
        let full = if health.is_nothing() { 1.0 } else { health.number() / 4.0 };
        let bar = ui::bar(full).width(90.0).height(10.0).color("#e0565b");
        ui::show(&me.to_string(), bar, ui::over(me).offset(vector(0.0, 2.1, 0.0)));
    }
}
