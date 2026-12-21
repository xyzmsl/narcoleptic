#include <narcoleptic.hpp>

const float MARK = 0.12f;
const float TRACE = 0.05f;

struct Trace {
    Entity entity;
    float left;
};

struct HeroLook : Script {
    float mark = 0;
    double told = -1;
    List<Trace> traces;

    void tick(float dt) override {
        for (size_t i = traces.size(); i > 0; i--) {
            Trace &trace = traces[i - 1];
            trace.left -= dt;
            if (trace.left > 0) continue;
            trace.entity.destroy();
            traces.remove(i - 1);
        }
        if (entity != world::player()) return;
        mark -= dt;
        if (mark > 0) {
            ui::show("mark", ui::text("×").size(54).color("#ffd75e"), ui::at("center"));
        } else {
            ui::hide("mark");
        }
        if (told >= 0 && world::time() - told > 3) {
            told = -1;
            screen::hide("fell");
        }
        status();
        if (input.pressed("menu")) {
            pause();
        } else if (input.pressed("bag")) {
            bag();
        }
    }

    void status() {
        float health = entity.data("health").number();
        Maybe<CharacterState> state = entity.get<CharacterState>();
        float wait = state ? state->value["wait"].number() : 0;
        String owned = String("Coins ") + entity.data("coins").whole() + "     Potions "
            + entity.data("potions").whole();
        ui::Element status = ui::column({
            ui::text(String("Health ") + max(health, 0.0f)).size(20),
            ui::bar(health / 100).height(20).color("#e0565b"),
            ui::bar(1 - wait / 0.9f).height(8).color("#5aa9e6"),
            ui::text(owned).size(20),
        });
        status.width(340).background("#10141ccc");
        ui::show("status", status, ui::at("bottom left"));
    }

    void pause() {
        auto close = [] { ui::hide("pause"); };
        ui::Element menu = ui::column({
            ui::text("Paused").size(44).align("center"),
            ui::button("Go on", close),
            ui::button("Back to the title", [this] { entity.send("leave"); }),
            ui::button("Quit", [] { game::quit(); }),
        });
        menu.width(380).gap(12).background("#10141cee");
        ui::show("pause", menu, ui::at("center").menu().dim(0.4f).cancelled(close));
    }

    template <class F>
    ui::Element item(const char *name, int count, const char *color, F clicked) {
        ui::Element contents = ui::column({
            ui::stack({}).width(70).height(70).background(color).radius(35),
            ui::text(name).size(20),
            ui::text(count).size(18).color("#aab4c8"),
        });
        ui::Element button = ui::button(contents.align("center"), clicked);
        return button.width(150).height(160).disabled(count == 0);
    }

    void bag() {
        auto close = [] { ui::hide("bag"); };
        auto drink = [this] {
            entity.send("drink");
            ui::hide("bag");
        };
        ui::Element bag = ui::column({
            ui::text("Bag").size(36),
            ui::grid(2, {
                item("Potion", entity.data("potions").whole(), "#e0565b", drink),
                item("Coins", entity.data("coins").whole(), "#ffd75e", close),
            }),
            ui::text("A potion heals half of your health").size(18).color("#aab4c8"),
        });
        bag.gap(16).background("#10141cee");
        ui::show("bag", bag, ui::at("center").menu().dim(0.3f).cancelled(close));
    }

    void message(const String &name, const Value &data, Entity) override {
        if (name == "shot") {
            Vector from = data["from"].vector();
            Vector way = data["to"].vector() - from;
            if (way.length() < 0.5f) return;
            Entity trace = world::spawn(
                MeshRenderer{.file = "shapes", .mesh = "Box"},
                Transform{
                    .translation = from + way * 0.5f,
                    .rotation = Rotation::towards(way),
                    .scale = {0.03f, 0.03f, way.length()},
                });
            traces.push({trace, TRACE});
        } else if (name == "hit") {
            mark = MARK;
        } else if (name == "fell") {
            screen::show("fell", "You were beaten. Try again!");
            told = world::time();
        }
    }
};

SCRIPT(HeroLook)
