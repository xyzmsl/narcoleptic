from narcoleptic import *


class Look(Script):
    volume = 0.5

    def draw(self):
        ui.show("menu", ui.column([
            ui.text("Hello", size=30),
            self.volume > 0.9 and ui.text("Loud"),
            ui.button("Play", self.louder),
            ui.slider(self.volume, self.changed),
        ], gap=4), menu=True, at="top left", cancelled=lambda: game.quit())

    def louder(self):
        self.volume = 1
        self.draw()

    def changed(self, value):
        self.volume = value
        screen.show("volume", f"{value}")

    def start(self):
        self.draw()

    def frame(self, dt):
        if input.held("fire"):
            input.set_aim(Vector(1, 0, 0))
        camera.set(Vector(0, 2, dt), rotation.around(Vector.up, 90), 60)
