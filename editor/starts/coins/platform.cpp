#include <narcoleptic.hpp>

const float PI = 3.14159265f;

struct Platform : Script {
    Vector from;
    Vector by;
    float seconds = 4;

    void start() override {
        from = entity.get<Transform>()->translation;
        by = entity.data("by").vector();
        seconds = max(entity.data("seconds").number(), 0.1f);
    }

    void tick(float) override {
        float part = 0.5f - 0.5f * cos(float(world::time()) / seconds * PI);
        entity.change<Transform>([&](Transform &place) { place.translation = from + by * part; });
    }
};

SCRIPT(Platform)
