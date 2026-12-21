#include <narcoleptic.hpp>

const float FULL = 100;
const float WAIT = 0.22f;
const float RANGE = 60;

struct Hero : Script {
    Vector home;
    float wait = 0;

    void start() override {
        entity.set_data("hero", true);
        if (entity.data("health").is_nothing()) entity.set_data("health", FULL);
        for (const char *name : {"coins", "potions"})
            entity.set_data(name, entity.data(name).number());
        home = entity.position();
    }

    void tick(float dt) override {
        if (entity.data("health").number() <= 0) {
            entity.set_data("health", FULL);
            entity.change<Transform>([&](Transform &place) { place.translation = home; });
            entity.send("fell", {}, entity);
            return;
        }
        wait = max(wait - dt, 0.0f);
        if (entity.has_input() && entity.input().held("fire") && wait == 0) {
            wait = WAIT;
            shoot(entity.input());
        }
    }

    void shoot(Input input) {
        Vector from = entity.eyes();
        Hit hit = world::cast(from, input.aim(), RANGE, {.ignore = {entity}, .seen_by = entity});
        Vector to = hit ? hit.position : from + input.aim() * RANGE;
        Vector start = entity.position() + Vector{0, 1.3f, 0};
        entity.send("shot", Value::table({{"from", start}, {"to", to}}));
        sound::play("sounds/shot.wav", from, 0.5f);
        if (hit && hit.entity.data("enemy").is_true()) {
            hit.entity.set_data("health", hit.entity.data("health").number() - 1);
            entity.send("hit", {}, entity);
        }
    }

    void message(const String &name, const Value &, Entity player) override {
        if (player != entity) return;
        float health = entity.data("health").number();
        int potions = entity.data("potions").whole();
        if (name == "drink" && potions > 0 && health < FULL) {
            entity.set_data("potions", potions - 1);
            entity.set_data("health", min(health + 50, FULL));
        } else if (name == "leave") {
            game::load("main.scene.ron");
        }
    }
};

SCRIPT(Hero)
