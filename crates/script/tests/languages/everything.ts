import { double, Counter } from "./helpers";

const near = (a: Vector, b: Vector): boolean => a.distance(b) < 1e-5;

function check(value: unknown, what: string): void {
    if (!value) throw new Error(`wrong: ${what}`);
}

export default class Everything extends Script {
    ticks: number = 0;
    counter!: Counter;

    start(): void {
        const e = this.entity;
        check(!e.Name && !e.Collider && !e.Parent, "empty");
        e.Name = "Box";
        e.Collider = { shape: { Box: new Vector(1, 2, 3) }, sensor: true };
        check(e.Name === "Box" && String(e).includes("Box"), "name");
        check(e.Collider.shape.Box.equals(new Vector(1, 2, 3)), "shape");
        check(e.Collider.friction > 0.59 && e.Collider.sensor, "collider");
        e.Collider.shape = "Hull";
        check(e.Collider.shape === "Hull", "hull");
        const place = e.Transform;
        place.translation = place.translation.add(new Vector(0, 5, 0));
        place.rotation = rotation.around(Vector.up, 90);
        const ahead = place.rotation.forward();
        check(near(ahead, new Vector(-1, 0, 0)), "ahead");
        const towards = rotation.towards(new Vector(-1, 0, 0));
        check(near(towards.apply(new Vector(0, 0, -1)), ahead), "towards");
        const none = towards.multiply(towards.inverse());
        check(near(none.forward(), new Vector(0, 0, -1)), "inverse");
        check(near(rotation.identity.blend(towards, 1).forward(), ahead), "blend");

        const child = world.spawn({
            Name: "Child",
            Parent: e,
            Transform: { translation: new Vector(0, 0, -2) },
        });
        check(child.Parent === e && world.find("Child") === child, "child");
        check(near(child.position(), new Vector(-2, 5, 0)), "position");
        check(world.each("Parent").length === 1 && !world.find("Nobody"), "each");
        child.Name = null;
        check(!child.Name, "no name");

        check(e.Data.missing === undefined, "missing");
        e.Data.count = 1;
        e.Data.count += double(1);
        e.Data.label = "hi";
        e.Data.open = false;
        e.Data.place = new Vector(1, 2, 3);
        e.Data.friend = child;
        check(e.Data.friend === child && e.Data.open === false && e.Data.label === "hi", "data");
        e.Data.label = null;
        check(!e.Data.label, "no label");

        game.memory.score = 5;
        game.memory.list = [1, { two: 2 }];
        check(game.memory.score === 5 && game.memory.list[1].two === 2, "memory");
        save.write("first", 2, { gold: 7, names: ["a", "b"] });
        const found = save.read("first");
        check(found.version === 2 && found.data.gold === 7 && found.data.names[1] === "b", "save");
        check(!save.read("other") && save.list().length === 1, "saves");
        save.delete("first");
        check(save.list().length === 0, "deleted");

        const hit = world.cast(new Vector(0, 50, 0), new Vector(0, -1, 0), 100);
        check(hit && hit.entity.Name === "Floor" && hit.normal.y > 0.9, "cast");
        check(world.near(Vector.zero, 5, { ignore: hit.entity }).length === 0, "near");
        this.counter = new Counter();
        e.send("hello", { list: [1, 2], who: e });
    }

    tick(dt: number) {
        this.ticks = this.counter.next();
        this.entity.Data.ticks = this.ticks;
        this.entity.Data.time = world.time() + dt;
    }

    touched(other: Entity) {
        this.entity.Data.touched = other;
    }

    message(name: string, data: any, player: Entity) {
        if (name === "ask" && data.list[1] === 2 && data.who === this.entity) {
            this.entity.Data.answer = player;
        }
    }

    removed() {
        game.memory.removed = true;
    }
}
