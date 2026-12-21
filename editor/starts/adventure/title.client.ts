const CONTROLS = `WASD: run, Space: jump (twice), Shift: dash
Left mouse: shoot, Right mouse: aim
E: use, B: bag, Esc: pause`;

export default class Title extends Script {
    angle = 0;
    found = false;
    won: number | null = null;
    help = false;

    start() {
        this.show();
        this.entity.send("ready");
    }

    message(name: string, data: any) {
        if (name === "saved") {
            this.found = data.found;
            this.won = data.won ?? null;
            this.show();
        }
    }

    show() {
        const ask = (name: string) => () => this.entity.send(name);
        const toggle = () => {
            this.help = !this.help;
            this.show();
        };
        const text = this.won === null
            ? "Beat the guards and find the gate"
            : `You made it, with ${this.won} coins!`;
        ui.show("title", ui.column([
            ui.text("Two islands", { size: 76, align: "center" }),
            ui.text(text, { align: "center", color: "#dfe6f2" }),
            ui.space(16),
            this.found && ui.button("Continue", ask("continue")),
            ui.button("New game", ask("new")),
            ui.button(this.help ? "Hide the controls" : "Controls", toggle),
            ui.button("Quit", () => game.quit()),
            this.help && ui.text(CONTROLS, { size: 20, align: "center" }),
        ], { width: 460, gap: 14 }), { menu: true });
    }

    frame(dt: number) {
        this.angle += dt * 4;
        const place = rotation.around(Vector.up, this.angle).apply(new Vector(0, 7, 20));
        camera.set(place, rotation.towards(Vector.up.sub(place)), 55);
    }
}
