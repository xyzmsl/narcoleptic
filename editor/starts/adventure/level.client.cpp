#include <narcoleptic.hpp>

struct LevelGoal : Script {
    void tick(float) override {
        int left = entity.data("left").whole();
        screen::show("goal", left > 0 ? String("Guards left: ") + left : "The gate is open");
    }
};

SCRIPT(LevelGoal)
