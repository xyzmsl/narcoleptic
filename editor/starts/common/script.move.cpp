#include <narcoleptic.hpp>

struct Example : Mover {
    void move(Input input, float dt) override {
        Vector direction = input.direction();
        walk(direction * 5, 50);
        fall();
        turn(direction, 720);
        if (grounded && input.pressed("jump")) jump(1.2f);
    }
};

SCRIPT(Example)
