#include <narcoleptic.hpp>

struct Look : Script {
    float volume = 0.5f;

    void draw() {
        ui::Element menu = ui::column({
            ui::text("Hello").size(30),
            volume > 0.9f ? ui::text("Loud") : ui::nothing(),
            ui::button("Play", [this] {
                volume = 1;
                draw();
            }),
            ui::slider(volume, [this](float value) {
                volume = value;
                screen::show("volume", value);
            }),
        });
        ui::show("menu", menu.gap(4), ui::at("top left").menu().cancelled([] { game::quit(); }));
    }

    void start() override { draw(); }

    void frame(float dt) override {
        if (input.held("fire")) input.set_aim({1, 0, 0});
        camera::set({0, 2, dt}, Rotation::around(Vector::UP, 90), 60);
    }
};

SCRIPT(Look)
