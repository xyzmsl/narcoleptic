#include <narcoleptic.hpp>

struct Run : Mover {
    void move(Input input, float dt) override {
        set_state("air", grounded ? 0 : state("air").number() + dt);
        if (input.pressed("jump") && grounded) jump(1.5f);
        walk(input.direction() * 5, 60);
        fall();
        turn(input.direction(), 720);
        set_state("way", velocity);
    }
};

SCRIPT(Run)
