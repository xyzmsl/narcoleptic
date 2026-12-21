use narcoleptic::*;

#[derive(Default)]
pub struct Gate;

impl Script for Gate {
    fn used(&mut self, me: Entity, player: Entity) {
        let next = me.data("next");
        let coins = player.data("coins");
        let saved = Value::table([
            ("level", next.clone()),
            ("coins", coins.clone()),
            ("potions", player.data("potions")),
        ]);
        game::remember("saved", saved.clone());
        if next.text() == "main.scene.ron" {
            save::delete("adventure");
            game::remember("won", coins);
        } else {
            save::write("adventure", 2, saved);
        }
        for other in world::players() {
            other.set_data("health", 100);
        }
        game::load(next.text());
    }
}
