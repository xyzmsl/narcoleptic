use narcoleptic::*;

#[derive(Default)]
pub struct Score;

impl Script for Score {
    fn tick(&mut self, me: Entity, _: f32) {
        if world::player() != Some(me) {
            return;
        }
        let names = world::each::<Name>().into_iter().filter_map(|other| other.get::<Name>());
        let left = names.filter(|name| name.0.starts_with("Coin")).count();
        let coins = me.data("coins").whole();
        if left > 0 {
            screen::show("score", format!("Coins: {coins}, {left} left"));
        } else {
            screen::show("score", format!("All done! You found {coins} coins"));
        }
    }
}
