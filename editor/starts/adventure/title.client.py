from narcoleptic import *

CONTROLS = """WASD: run, Space: jump (twice), Shift: dash
Left mouse: shoot, Right mouse: aim
E: use, B: bag, Esc: pause"""


class Title(Script):
    def start(self):
        self.angle = 0
        self.found = False
        self.won = None
        self.help = False
        self.show()
        self.entity.send("ready")

    def message(self, name, data, player):
        if name == "saved":
            self.found = data["found"]
            self.won = data.get("won")
            self.show()

    def toggle(self):
        self.help = not self.help
        self.show()

    def show(self):
        def ask(name):
            return lambda: self.entity.send(name)

        text = "Beat the guards and find the gate"
        if self.won is not None:
            text = f"You made it, with {self.won} coins!"
        ui.show("title", ui.column([
            ui.text("Two islands", size=76, align="center"),
            ui.text(text, align="center", color="#dfe6f2"),
            ui.space(16),
            self.found and ui.button("Continue", ask("continue")),
            ui.button("New game", ask("new")),
            ui.button("Hide the controls" if self.help else "Controls", self.toggle),
            ui.button("Quit", game.quit),
            self.help and ui.text(CONTROLS, size=20, align="center"),
        ], width=460, gap=14), menu=True)

    def frame(self, dt):
        self.angle += dt * 4
        place = rotation.around(Vector.up, self.angle) * Vector(0, 7, 20)
        camera.set(place, rotation.towards(Vector.up - place), 55)
