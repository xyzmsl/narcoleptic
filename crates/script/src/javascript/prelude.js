(nl, ops, side) => {
    "use strict";
    const op = Object.create(null);
    ops.forEach((name, id) => { op[name] = id; });
    const { freeze, defineProperty } = Object;

    class Vector {
        constructor(x = 0, y = 0, z = 0) {
            this.x = +x;
            this.y = +y;
            this.z = +z;
            freeze(this);
        }
        add(other) { return new Vector(this.x + other.x, this.y + other.y, this.z + other.z); }
        sub(other) { return new Vector(this.x - other.x, this.y - other.y, this.z - other.z); }
        scale(by) {
            return by instanceof Vector
                ? new Vector(this.x * by.x, this.y * by.y, this.z * by.z)
                : new Vector(this.x * by, this.y * by, this.z * by);
        }
        negate() { return new Vector(-this.x, -this.y, -this.z); }
        dot(other) { return this.x * other.x + this.y * other.y + this.z * other.z; }
        cross(other) {
            return new Vector(
                this.y * other.z - this.z * other.y,
                this.z * other.x - this.x * other.z,
                this.x * other.y - this.y * other.x,
            );
        }
        length() { return Math.sqrt(this.dot(this)); }
        distance(other) { return this.sub(other).length(); }
        normalized() {
            const length = this.length();
            return length > 0 ? this.scale(1 / length) : this;
        }
        lerp(other, amount) { return this.add(other.sub(this).scale(amount)); }
        with(change) { return new Vector(change.x ?? this.x, change.y ?? this.y, change.z ?? this.z); }
        equals(other) {
            return other instanceof Vector
                && this.x === other.x && this.y === other.y && this.z === other.z;
        }
        toString() { return `(${this.x}, ${this.y}, ${this.z})`; }
    }
    Vector.prototype.$ = 1;
    for (const [name, x, y, z] of [["zero", 0, 0, 0], ["one", 1, 1, 1], ["up", 0, 1, 0]]) {
        defineProperty(Vector, name, { value: new Vector(x, y, z) });
    }

    class Rotation {
        constructor(x, y, z, w) {
            this.x = x;
            this.y = y;
            this.z = z;
            this.w = w;
            freeze(this);
        }
        apply(vector) { return nl(op["turn.apply"], this, vector); }
        multiply(other) { return nl(op["turn.combine"], this, other); }
        inverse() { return nl(op["turn.inverse"], this); }
        forward() { return this.apply(new Vector(0, 0, -1)); }
        blend(other, amount) { return nl(op["turn.blend"], this, other, amount); }
        equals(other) {
            return other instanceof Rotation
                && this.x === other.x && this.y === other.y
                && this.z === other.z && this.w === other.w;
        }
        toString() { return `Rotation(${this.x}, ${this.y}, ${this.z}, ${this.w})`; }
    }
    Rotation.prototype.$ = 2;

    class Input {
        #who;
        constructor(who) { this.#who = who; }
        held(name) { return nl(op["input.held"], this.#who, name); }
        pressed(name) { return nl(op["input.pressed"], this.#who, name); }
        stick(name) { return nl(op["input.stick"], this.#who, name); }
        direction() { return nl(op["input.direction"], this.#who); }
        aim() { return nl(op["input.aim"], this.#who); }
        set_aim(direction) { nl(op["input.set_aim"], this.#who, direction); }
        get yaw() { return nl(op["input.yaw"], this.#who); }
        get pitch() { return nl(op["input.pitch"], this.#who); }
    }

    const methods = {
        exists() { return nl(op["entity.exists"], this); },
        position() { return nl(op["entity.position"], this); },
        rotation() { return nl(op["entity.rotation"], this); },
        eyes() { return nl(op["entity.eyes"], this); },
        input() { return nl(op["entity.has_input"], this) ? new Input(this) : null; },
        send(name, data, player) { nl(op["entity.send"], this, name, data, player); },
        destroy() { nl(op["entity.destroy"], this); },
        toString() { return nl(op["entity.describe"], this); },
    };
    Object.setPrototypeOf(methods, null);

    const as_text = (self) => (hint) => (hint === "number" ? NaN : self.toString());

    const parts = {
        get(target, name, self) {
            if (typeof name === "symbol") {
                return name === Symbol.toPrimitive ? as_text(self) : undefined;
            }
            if (name === "$") return 4;
            if (name === "$entity") return target.entity;
            if (name === "$name") return target.name;
            if (name === "toString") return () => `${target.name}: ${JSON.stringify(all(target))}`;
            if (name === "toJSON") return () => all(target);
            return nl(op["field.get"], target.entity, target.name, name);
        },
        set(target, name, value) {
            nl(op["field.set"], target.entity, target.name, String(name), value);
            return true;
        },
        deleteProperty(target, name) {
            nl(op["field.set"], target.entity, target.name, String(name), null);
            return true;
        },
        has(target, name) { return typeof name === "string" && name in all(target); },
        ownKeys(target) { return Object.keys(all(target)); },
        getOwnPropertyDescriptor(target, name) {
            const value = typeof name === "string" ? all(target)[name] : undefined;
            return value === undefined
                ? undefined
                : { value, enumerable: true, configurable: true, writable: true };
        },
    };
    const all = (target) => nl(op["entity.get"], target.entity, target.name) ?? {};

    const handles = {
        get(target, name, self) {
            if (typeof name === "symbol") {
                return name === Symbol.toPrimitive ? as_text(self) : undefined;
            }
            if (name === "$") return 3;
            if (name === "$low") return target.low;
            if (name === "$high") return target.high;
            if (name === "toJSON") return () => self.toString();
            const method = methods[name];
            if (method) return method;
            const found = nl(op["entity.look"], self, name);
            if (found === true) return new Proxy({ entity: self, name }, parts);
            return found ? found[0] : undefined;
        },
        set(target, name, value, self) {
            nl(op["entity.set"], self, String(name), value);
            return true;
        },
        deleteProperty() {
            throw new TypeError("set the component to null to remove it");
        },
        ownKeys() { return []; },
    };

    let known = new Map();
    let most = 1024;
    const entity = (low, high) => {
        const old = known.get(low);
        if (old && old.high === high) return old.proxy;
        if (known.size > most) {
            const kept = [...known].filter(([, handle]) => handle.proxy.exists());
            known = new Map(kept);
            most = Math.max(1024, kept.length * 2);
        }
        const proxy = new Proxy({ low, high }, handles);
        known.set(low, { high, proxy });
        return proxy;
    };

    let current = null;
    class Script {
        constructor() { this.entity = current; }
    }

    const state = new Proxy({}, {
        get(_, name) {
            return typeof name === "string" ? nl(op["mover.state"], name) : undefined;
        },
        set(_, name, value) {
            nl(op["mover.set_state"], String(name), value);
            return true;
        },
        deleteProperty(_, name) {
            nl(op["mover.set_state"], String(name), null);
            return true;
        },
    });

    class Mover {
        constructor() { this.entity = current; }
        get position() { return nl(op["mover.position"]); }
        get velocity() { return nl(op["mover.velocity"]); }
        set velocity(value) { nl(op["mover.set_velocity"], value); }
        get grounded() { return nl(op["mover.grounded"]); }
        set grounded(value) { nl(op["mover.set_grounded"], value); }
        get rotation() { return nl(op["mover.rotation"]); }
        set rotation(value) { nl(op["mover.set_rotation"], value); }
        get state() { return state; }
        walk(velocity, acceleration) { nl(op["mover.walk"], velocity, acceleration); }
        fall(scale) { nl(op["mover.fall"], scale); }
        jump(height) { nl(op["mover.jump"], height); }
        turn(direction, degrees) { nl(op["mover.turn"], direction, degrees); }
    }

    const library = (of) => {
        const functions = {};
        ops.forEach((name, id) => {
            const [library, short] = name.split(".");
            if (library === of) functions[short] = (...values) => nl(id, ...values);
        });
        return functions;
    };
    const world = library("world");
    const rotation = library("rotation");
    rotation.identity = new Rotation(0, 0, 0, 1);
    const save = library("save");
    save.read = (name) => {
        const found = nl(op["save.read"], name);
        return found ? { data: found[0], version: found[1] } : null;
    };
    const game = library("game");
    game.memory = new Proxy({}, {
        get(_, name) {
            return typeof name === "string" ? nl(op["memory.get"], name) : undefined;
        },
        set(_, name, value) {
            nl(op["memory.set"], String(name), value);
            return true;
        },
        deleteProperty(_, name) {
            nl(op["memory.set"], String(name), null);
            return true;
        },
    });

    const ui = library("ui");
    for (const kind of ["column", "row", "grid", "stack"]) {
        ui[kind] = (children, style) => ({ ...style, kind, children });
    }
    for (const kind of ["text", "bar", "image", "space"]) {
        ui[kind] = (value, style) => ({ ...style, kind, value });
    }
    ui.button = (value, clicked, style) => ({ ...style, kind: "button", value, clicked });
    ui.slider = (value, changed, style) => ({ ...style, kind: "slider", value, changed });

    const show = (value) => {
        if (value === null || typeof value !== "object" || value.$) return String(value);
        return JSON.stringify(value) ?? String(value);
    };
    const print = (...values) => { nl(op.print, values.map(show).join(" ")); };
    const console = freeze({ log: print, info: print, warn: print, error: print });

    const everything = {
        Vector, Rotation, Input, Script, Mover, world, rotation, save, game, ui, print, console,
        sound: library("sound"), screen: library("screen"), camera: library("camera"),
    };
    if (side === "client") everything.input = new Input(null);
    if (side === "movement") {
        delete Math.random;
        delete globalThis.Date;
    }
    delete globalThis.eval;
    for (const [name, value] of Object.entries(everything)) {
        if (typeof value === "function") freeze(value.prototype);
        defineProperty(globalThis, name, { value: freeze(value), enumerable: true });
    }
    for (const name of Object.getOwnPropertyNames(globalThis)) {
        const value = globalThis[name];
        if (typeof value === "function") freeze(value.prototype);
        if (value && name !== "globalThis" && /^(object|function)$/.test(typeof value)) freeze(value);
    }
    freeze(globalThis);

    const base = side === "movement" ? Mover : Script;
    const classes = new Map();
    const instances = new Map();
    const functions = new Map();
    let next = 0;
    const events = [
        "start", "tick", "frame", "touched", "left", "used", "message", "joined", "leaving", "move",
        "removed",
    ];
    return {
        vector: (x, y, z) => new Vector(x, y, z),
        rotation: (x, y, z, w) => new Rotation(x, y, z, w),
        entity,
        remember(call) {
            next += 1;
            functions.set(next, call);
            return next;
        },
        load(file, found) {
            if (typeof found !== "function" || !(found.prototype instanceof base)) {
                throw new Error(`${file} has to export default a class that extends ${base.name}`);
            }
            classes.set(file, found);
            return events.reduce(
                (known, name, i) => known | (typeof found.prototype[name] === "function" ? 1 << i : 0),
                0,
            );
        },
        create(id, file, entity) {
            current = entity;
            instances.set(id, new (classes.get(file))());
        },
        renew(id, file) {
            const known = instances.get(id);
            if (known) Object.setPrototypeOf(known, classes.get(file).prototype);
            return known !== undefined;
        },
        call(id, event, ...values) {
            const known = instances.get(id);
            if (known) known[event](...values);
        },
        steer(file, entity, dt) {
            current = entity;
            new (classes.get(file))().move(new Input(null), dt);
        },
        answer(id, value) {
            const call = functions.get(id);
            if (call) call(value ?? undefined);
        },
        forget(id) { instances.delete(id); },
        functions: () => functions.size,
        keep(used) {
            const kept = new Set(used);
            for (const id of functions.keys()) if (!kept.has(id)) functions.delete(id);
        },
    };
}
