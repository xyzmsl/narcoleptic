#include <narcoleptic.hpp>

struct Coin : Script {
    void touched(Entity other) override {
        if (!other.has<Character>()) return;
        other.set_data("coins", other.data("coins").number() + 1);
        sound::play("sounds/coin.wav", entity.position(), 0.6f);
        entity.destroy();
    }
};

SCRIPT(Coin)
