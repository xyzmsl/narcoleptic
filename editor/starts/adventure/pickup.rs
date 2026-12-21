use narcoleptic::*;

#[derive(Default)]
pub struct Pickup;

impl Script for Pickup {
    fn touched(&mut self, me: Entity, other: Entity) {
        if !other.data("hero").is_true() {
            return;
        }
        let item = me.data("item");
        other.set_data(item.text(), other.data(item.text()).number() + 1.0);
        sound::play("sounds/coin.wav", me.position(), 0.6);
        me.destroy();
    }
}
