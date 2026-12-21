#include <narcoleptic.hpp>

struct Pickup : Script {
    void touched(Entity other) override {
        if (!other.data("hero").is_true()) return;
        String item = entity.data("item").text();
        other.set_data(item, other.data(item).number() + 1);
        sound::play("sounds/coin.wav", entity.position(), 0.6f);
        entity.destroy();
    }
};

SCRIPT(Pickup)
