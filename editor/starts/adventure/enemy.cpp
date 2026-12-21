#include <narcoleptic.hpp>

const float SIGHT = 10;
const float REACH = 1.5f;
const float HARM = 12;
const float PAUSE = 0.8f;
const float LOWEST = -15;
const float TURNS[] = {0, 35, -35, 70, -70, 110, -110};

struct Enemy : Script {
    float pause = 0;
    Vector home;

    void start() override {
        entity.set_data("enemy", true);
        entity.set_data("health", 4);
        home = entity.position();
    }

    Entity find_target() {
        Vector here = entity.position();
        Entity best;
        float closest = SIGHT;
        for (Entity other : world::near(here, SIGHT, {.ignore = {entity}})) {
            float distance = other.position().distance(here);
            if (other.data("hero").is_true() && distance < closest) {
                best = other;
                closest = distance;
            }
        }
        return best;
    }

    Vector around(Vector way, Entity target) {
        Search search = {.ignore = {entity}};
        if (target) search.ignore.push(target);
        Vector chest = entity.position() + Vector::UP * 0.9f;
        for (float turn : TURNS) {
            Vector next = Rotation::around(Vector::UP, turn) * way;
            Hit wall = world::cast(chest, next, 1.1f, search);
            Hit ground = world::cast(chest + next * 0.9f, -Vector::UP, 5, search);
            if (ground && !wall) return next;
        }
        return Vector::ZERO;
    }

    void tick(float dt) override {
        Vector here = entity.position();
        if (entity.data("health").number() <= 0 || here.y < LOWEST) {
            sound::play("sounds/impact.wav", here, 0.8f);
            entity.destroy();
            return;
        }
        pause -= dt;
        Entity target = find_target();
        Vector goal = target ? target.position() : home;
        Vector way = goal - here;
        way.y = 0;
        if (target && goal.distance(here) < REACH) {
            way = Vector::ZERO;
            if (pause <= 0) {
                pause = PAUSE;
                target.set_data("health", target.data("health").number() - HARM);
                sound::play("sounds/land.wav", goal);
            }
        } else if (way.length() < 0.3f) {
            way = Vector::ZERO;
        } else {
            way = around(way.normalized(), target);
        }
        entity.set(CharacterInput{.direction = way, .run = bool(target)});
    }
};

SCRIPT(Enemy)
