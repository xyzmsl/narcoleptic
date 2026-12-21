use narcoleptic::*;

#[derive(Default)]
pub struct Coin;

impl Script for Coin {
    fn touched(&mut self, me: Entity, other: Entity) {
        if !other.has::<Character>() {
            return;
        }
        other.set_data("coins", other.data("coins").number() + 1.0);
        sound::play("sounds/coin.wav", me.position(), 0.6);
        me.destroy();
    }
}
