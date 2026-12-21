#include <narcoleptic.hpp>

struct Score : Script {
    void tick(float) override {
        if (entity != world::player()) return;
        int left = 0;
        for (Entity other : world::each<Name>())
            if (other.get<Name>()->value.starts_with("Coin")) left++;
        int coins = entity.data("coins").whole();
        if (left > 0) {
            screen::show("score", String("Coins: ") + coins + ", " + left + " left");
        } else {
            screen::show("score", String("All done! You found ") + coins + " coins");
        }
    }
};

SCRIPT(Score)
