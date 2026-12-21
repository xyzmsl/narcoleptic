#include <narcoleptic.hpp>

#include "helpers.hpp"

static bool near(Vector a, Vector b) { return a.distance(b) < 1e-5f; }

struct Everything : Script {
    Counter counter;

    void start() override {
        check(!entity.has<Name>() && !entity.has<Collider>() && !entity.has<Parent>(), "empty");
        entity.set(Name{"Box"});
        entity.set(Collider{
            .shape = ColliderShape::Box({1, 2, 3}),
            .sensor = true,
        });
        check(entity.get<Name>()->value == "Box" && entity.describe().contains("Box"), "name");
        Maybe<Collider> collider = entity.get<Collider>();
        check(collider->shape.inner("Box").vector() == Vector{1, 2, 3}, "shape");
        check(collider->friction > 0.59f && collider->sensor, "collider");
        entity.change<Collider>([](Collider &it) { it.shape = ColliderShape::Hull(); });
        check(entity.get<Collider>()->shape.is("Hull"), "hull");
        entity.change<Transform>([](Transform &place) {
            place.translation += Vector{0, 5, 0};
            place.rotation = Rotation::around(Vector::UP, 90);
        });
        Vector ahead = entity.get<Transform>()->rotation.forward();
        check(near(ahead, {-1, 0, 0}), "ahead");
        Rotation towards = Rotation::towards({-1, 0, 0});
        check(near(towards * Vector{0, 0, -1}, ahead), "towards");
        check(near((towards * towards.inverse()).forward(), {0, 0, -1}), "inverse");
        check(near(Rotation().blend(towards, 1).forward(), ahead), "blend");

        Entity child = world::spawn(
            Name{"Child"}, Parent{entity}, Transform{.translation = {0, 0, -2}});
        check(child.get<Parent>()->value == entity && world::find("Child") == child, "child");
        check(near(child.position(), {-2, 5, 0}), "position");
        check(world::each<Parent>().size() == 1 && !world::find("Nobody"), "each");
        child.remove<Name>();
        check(!child.has<Name>(), "no name");

        check(entity.data("missing").is_nothing(), "missing");
        entity.set_data("count", 1);
        entity.set_data("count", entity.data("count").number() + twice(1));
        entity.set_data("label", "hi");
        entity.set_data("open", false);
        entity.set_data("place", Vector{1, 2, 3});
        entity.set_data("friend", child);
        check(entity.data("friend").entity() == child, "friend");
        check(entity.data("label").text() == "hi", "label");
        entity.set_data("label", {});
        check(entity.data("label").is_nothing(), "no label");

        game::remember("score", 5);
        game::remember("list", Value::list({1, Value::table({{"two", 2}})}));
        check(game::recall("score").whole() == 5, "score");
        check(game::recall("list")[1]["two"].whole() == 2, "list");
        save::write("first", 2, Value::table({{"gold", 7}, {"names", Value::list({"a", "b"})}}));
        Saved found = save::read("first");
        check(found && found.version == 2 && found.data["gold"].whole() == 7, "save");
        check(found.data["names"][1].text() == "b", "names");
        check(!save::read("other") && save::list().size() == 1, "saves");
        save::remove("first");
        check(save::list().empty(), "deleted");

        Hit hit = world::cast({0, 50, 0}, {0, -1, 0}, 100);
        check(hit && hit.entity.get<Name>()->value == "Floor" && hit.normal.y > 0.9f, "cast");
        check(world::near({}, 5, {.ignore = {hit.entity}}).empty(), "near");
        check(abs(sin(1.5707963f) - 1) < 1e-6f, "sine");
        for (int i = 0; i < 50; i++) check(random() < 1, "random");
        print(String("hello from C++ ") + 20 + " " + 0.25f + " " + -1.5);
        entity.send("hello", Value::table({{"list", Value::list({1, 2})}, {"who", entity}}));
    }

    void tick(float dt) override {
        entity.set_data("ticks", counter.next());
        entity.set_data("time", world::time() + dt);
    }

    void touched(Entity other) override { entity.set_data("touched", other); }

    void message(const String &name, const Value &data, Entity player) override {
        if (name == "ask" && data["list"][1].whole() == 2 && data["who"].entity() == entity)
            entity.set_data("answer", player);
    }

    void removed() override { game::remember("removed", true); }
};

SCRIPT(Everything)
