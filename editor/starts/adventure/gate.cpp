#include <narcoleptic.hpp>

struct Gate : Script {
    void used(Entity player) override {
        String next = entity.data("next").text();
        Value saved = Value::table({
            {"level", next},
            {"coins", player.data("coins")},
            {"potions", player.data("potions")},
        });
        game::remember("saved", saved);
        if (next == "main.scene.ron") {
            save::remove("adventure");
            game::remember("won", player.data("coins"));
        } else {
            save::write("adventure", 2, saved);
        }
        for (Entity other : world::players()) other.set_data("health", 100);
        game::load(next);
    }
};

SCRIPT(Gate)
