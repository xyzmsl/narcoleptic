#include <narcoleptic.hpp>

struct EnemyBar : Script {
    void tick(float) override {
        Value health = entity.data("health");
        float full = health.is_nothing() ? 1 : health.number() / 4;
        ui::Element bar = ui::bar(full).width(90).height(10).color("#e0565b");
        ui::show(entity.describe(), bar, ui::over(entity).offset({0, 2.1f, 0}));
    }
};

SCRIPT(EnemyBar)
