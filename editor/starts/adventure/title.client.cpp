#include <narcoleptic.hpp>

const char *const CONTROLS = "WASD: run, Space: jump (twice), Shift: dash\n"
                             "Left mouse: shoot, Right mouse: aim\n"
                             "E: use, B: bag, Esc: pause";

struct TitleMenu : Script {
    float angle = 0;
    bool found = false;
    bool help = false;
    Value won;

    void start() override {
        show();
        entity.send("ready");
    }

    void message(const String &name, const Value &data, Entity) override {
        if (name != "saved") return;
        found = data["found"].is_true();
        won = data["won"];
        show();
    }

    void show() {
        String text = "Beat the guards and find the gate";
        if (!won.is_nothing()) text = String("You made it, with ") + won.whole() + " coins!";
        ui::Element title = ui::column({
            ui::text("Two islands").size(76).align("center"),
            ui::text(text).align("center").color("#dfe6f2"),
            ui::space(16),
            found ? ui::button("Continue", [this] { entity.send("continue"); }) : ui::nothing(),
            ui::button("New game", [this] { entity.send("new"); }),
            ui::button(help ? "Hide the controls" : "Controls", [this] {
                help = !help;
                show();
            }),
            ui::button("Quit", [] { game::quit(); }),
            help ? ui::text(CONTROLS).size(20).align("center") : ui::nothing(),
        });
        ui::show("title", title.width(460).gap(14), ui::at("center").menu());
    }

    void frame(float dt) override {
        angle += dt * 4;
        Vector place = Rotation::around(Vector::UP, angle) * Vector{0, 7, 20};
        camera::set(place, Rotation::towards(Vector::UP - place), 55);
    }
};

SCRIPT(TitleMenu)
