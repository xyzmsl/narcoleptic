export default class Look extends Script {
    volume: number = 0.5;

    draw() {
        ui.show("menu", ui.column([
            ui.text("Hello", { size: 30 }),
            this.volume > 0.9 && ui.text("Loud"),
            ui.button("Play", () => { this.volume = 1; this.draw(); }),
            ui.slider(this.volume, (value: number) => { this.volume = value; screen.show("volume", `${value}`); }),
        ], { gap: 4 }), { menu: true, at: "top left", cancelled: () => game.quit() });
    }

    start() {
        this.draw();
    }

    frame(dt: number) {
        if (input.held("fire")) input.set_aim(new Vector(1, 0, 0));
        camera.set(new Vector(0, 2, dt), rotation.around(Vector.up, 90), 60);
    }
}
