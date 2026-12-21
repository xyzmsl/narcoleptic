#include <narcoleptic.hpp>

struct Level : Script {
    List<Entity> enemies;
    Entity gate;

    void start() override {
        for (Entity spot : world::each<Name>())
            if (spot.get<Name>()->value == "Enemy") enemies.push(guard(spot.position()));
        gate = world::find("Gate");
    }

    Entity guard(Vector place) {
        return world::spawn(
            Name{"Guard"},
            Transform{.translation = place},
            MeshRenderer{.file = "shapes", .mesh = "Person"},
            Character{.walk_speed = 1.5f, .run_speed = 3.2f, .faces = Facing::Movement},
            Scripts{List<String>{"scripts/enemy.cpp", "scripts/enemy.client.cpp"}});
    }

    void joined(Entity player) override {
        Value saved = game::recall("saved");
        for (const char *name : {"coins", "potions"})
            player.set_data(name, max(player.data(name).number(), saved[name].number()));
    }

    void tick(float) override {
        int left = 0;
        for (Entity enemy : enemies)
            if (enemy.exists()) left++;
        entity.set_data("left", left);
        if (!gate) return;
        if (left == 0) {
            gate.set(Usable{"Go through the gate"});
        } else {
            gate.remove<Usable>();
        }
    }
};

SCRIPT(Level)
