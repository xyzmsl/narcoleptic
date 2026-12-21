#include <narcoleptic.hpp>

struct Title : Script {
    void message(const String &name, const Value &, Entity) override {
        Saved saved = save::read("adventure");
        if (saved.version == 1) saved.data.set("potions", 0);
        if (name == "ready") {
            bool found = bool(saved);
            entity.send("saved", Value::table({{"found", found}, {"won", game::recall("won")}}));
        } else if (name == "continue" && saved) {
            game::remember("saved", saved.data);
            game::load(saved.data["level"].text());
        } else if (name == "new") {
            game::remember("saved", {});
            game::remember("won", {});
            game::load("island.scene.ron");
        }
    }
};

SCRIPT(Title)
