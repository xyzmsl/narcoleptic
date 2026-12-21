#include <narcoleptic.hpp>

const float RUN = 6.5f;
const float DASH = 17;
const float DASH_TIME = 0.18f;
const float DASH_WAIT = 0.9f;
const float JUMP = 1.5f;
const float LATE_JUMP = 0.1f;
const float EARLY_JUMP = 0.12f;

struct HeroMove : Mover {
    void move(Input input, float dt) override {
        Vector direction = input.direction();
        float air = grounded ? 0 : state("air").number() + dt;
        float wish = input.pressed("jump") ? EARLY_JUMP : max(state("wish").number() - dt, 0.0f);
        float wait = max(state("wait").number() - dt, 0.0f);
        float dash = state("dash").number();
        int jumps = grounded ? 0 : state("jumps").whole();

        bool first = air <= LATE_JUMP && jumps == 0;
        if (wish > 0 && (first || jumps < 2)) {
            jumps = first ? 1 : 2;
            wish = 0;
            jump(JUMP);
        }

        if (input.pressed("dash") && wait == 0) {
            Vector way = direction.length() > 0.1f ? direction : rotation.forward();
            set_state("way", way.normalized());
            dash = DASH_TIME;
            wait = DASH_WAIT;
        }
        bool dashes = dash > 0;
        set_state("air", air);
        set_state("wish", wish);
        set_state("wait", wait);
        set_state("jumps", jumps);
        set_state("dash", dashes ? dash - dt : dash);
        if (dashes) {
            Vector way = state("way").vector();
            velocity = way * DASH;
            turn(way);
            return;
        }

        walk(direction * RUN, grounded ? 60 : 25);
        fall(velocity.y < 0 ? 1.7f : 1);
        if (input.held("fire") || input.held("aim")) {
            turn(input.aim(), 1080);
        } else {
            turn(direction, 720);
        }
    }
};

SCRIPT(HeroMove)
