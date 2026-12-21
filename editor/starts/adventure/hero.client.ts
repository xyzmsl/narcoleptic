const MARK = 0.12;
const TRACE = 0.05;

export default class Hero extends Script {
    mark = 0;
    told: number | null = null;
    traces: { entity: Entity; left: number }[] = [];

    tick(dt: number) {
        for (const trace of this.traces) {
            trace.left -= dt;
            if (trace.left <= 0) trace.entity.destroy();
        }
        this.traces = this.traces.filter((trace) => trace.left > 0);
        if (this.entity !== world.player()) return;
        this.mark -= dt;
        if (this.mark > 0) {
            ui.show("mark", ui.text("×", { size: 54, color: "#ffd75e" }));
        } else {
            ui.hide("mark");
        }
        if (this.told !== null && world.time() - this.told > 3) {
            this.told = null;
            screen.show("fell", null);
        }
        this.status();
        if (input.pressed("menu")) {
            this.pause();
        } else if (input.pressed("bag")) {
            this.bag();
        }
    }

    status() {
        const { health = 0, coins = 0, potions = 0 } = this.entity.Data;
        const wait = this.entity.CharacterState.wait ?? 0;
        ui.show("status", ui.column([
            ui.text(`Health ${Math.max(health, 0)}`, { size: 20 }),
            ui.bar(health / 100, { height: 20, color: "#e0565b" }),
            ui.bar(1 - wait / 0.9, { height: 8, color: "#5aa9e6" }),
            ui.text(`Coins ${coins}     Potions ${potions}`, { size: 20 }),
        ], { width: 340, background: "#10141ccc" }), { at: "bottom left" });
    }

    pause() {
        const close = () => ui.hide("pause");
        ui.show("pause", ui.column([
            ui.text("Paused", { size: 44, align: "center" }),
            ui.button("Go on", close),
            ui.button("Back to the title", () => this.entity.send("leave")),
            ui.button("Quit", () => game.quit()),
        ], { width: 380, gap: 12, background: "#10141cee" }), { menu: true, dim: 0.4, cancelled: close });
    }

    bag() {
        const { coins = 0, potions = 0 } = this.entity.Data;
        const close = () => ui.hide("bag");
        const drink = () => {
            this.entity.send("drink");
            close();
        };
        const item = (name: string, count: number, color: string, clicked: () => void) =>
            ui.button(ui.column([
                ui.stack([], { width: 70, height: 70, background: color, radius: 35 }),
                ui.text(name, { size: 20 }),
                ui.text(count, { size: 18, color: "#aab4c8" }),
            ], { align: "center" }), clicked, { width: 150, height: 160, disabled: count === 0 });
        ui.show("bag", ui.column([
            ui.text("Bag", { size: 36 }),
            ui.grid([
                item("Potion", potions, "#e0565b", drink),
                item("Coins", coins, "#ffd75e", close),
            ], { columns: 2 }),
            ui.text("A potion heals half of your health", { size: 18, color: "#aab4c8" }),
        ], { gap: 16, background: "#10141cee" }), { menu: true, dim: 0.3, cancelled: close });
    }

    message(name: string, data: any) {
        if (name === "shot") {
            const way = data.to.sub(data.from);
            const length = way.length();
            if (length < 0.5) return;
            const entity = world.spawn({
                MeshRenderer: { file: "shapes", mesh: "Box" },
                Transform: {
                    translation: data.from.add(way.scale(0.5)),
                    rotation: rotation.towards(way),
                    scale: new Vector(0.03, 0.03, length),
                },
            });
            this.traces.push({ entity, left: TRACE });
        } else if (name === "hit") {
            this.mark = MARK;
        } else if (name === "fell") {
            screen.show("fell", "You were beaten. Try again!");
            this.told = world.time();
        }
    }
}
