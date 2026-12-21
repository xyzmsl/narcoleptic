from narcoleptic import *

MARK = 0.12
TRACE = 0.05


class Hero(Script):
    def start(self):
        self.mark = 0
        self.told = None
        self.traces = {}

    def tick(self, dt):
        for trace, left in list(self.traces.items()):
            self.traces[trace] = left - dt
            if left <= 0:
                del self.traces[trace]
                trace.destroy()
        if self.entity != world.player():
            return
        self.mark -= dt
        if self.mark > 0:
            ui.show("mark", ui.text("×", size=54, color="#ffd75e"))
        else:
            ui.hide("mark")
        if self.told is not None and world.time() - self.told > 3:
            self.told = None
            screen.show("fell", None)
        self.status()
        if input.pressed("menu"):
            self.pause()
        elif input.pressed("bag"):
            self.bag()

    def status(self):
        data = self.entity.Data
        health = data.health or 0
        wait = self.entity.CharacterState.wait or 0
        ui.show("status", ui.column([
            ui.text(f"Health {max(health, 0)}", size=20),
            ui.bar(health / 100, height=20, color="#e0565b"),
            ui.bar(1 - wait / 0.9, height=8, color="#5aa9e6"),
            ui.text(f"Coins {data.coins or 0}     Potions {data.potions or 0}", size=20),
        ], width=340, background="#10141ccc"), at="bottom left")

    def pause(self):
        def close():
            ui.hide("pause")

        ui.show("pause", ui.column([
            ui.text("Paused", size=44, align="center"),
            ui.button("Go on", close),
            ui.button("Back to the title", lambda: self.entity.send("leave")),
            ui.button("Quit", game.quit),
        ], width=380, gap=12, background="#10141cee"), menu=True, dim=0.4, cancelled=close)

    def bag(self):
        data = self.entity.Data

        def close():
            ui.hide("bag")

        def drink():
            self.entity.send("drink")
            close()

        def item(name, count, color, clicked):
            return ui.button(ui.column([
                ui.stack(width=70, height=70, background=color, radius=35),
                ui.text(name, size=20),
                ui.text(count, size=18, color="#aab4c8"),
            ], align="center"), clicked, width=150, height=160, disabled=count == 0)

        ui.show("bag", ui.column([
            ui.text("Bag", size=36),
            ui.grid([
                item("Potion", data.potions or 0, "#e0565b", drink),
                item("Coins", data.coins or 0, "#ffd75e", close),
            ], columns=2),
            ui.text("A potion heals half of your health", size=18, color="#aab4c8"),
        ], gap=16, background="#10141cee"), menu=True, dim=0.3, cancelled=close)

    def message(self, name, data, player):
        if name == "shot":
            way = data["to"] - data["from"]
            length = way.length()
            if length < 0.5:
                return
            trace = world.spawn(
                MeshRenderer={"file": "shapes", "mesh": "Box"},
                Transform={
                    "translation": data["from"] + way * 0.5,
                    "rotation": rotation.towards(way),
                    "scale": Vector(0.03, 0.03, length),
                },
            )
            self.traces[trace] = TRACE
        elif name == "hit":
            self.mark = MARK
        elif name == "fell":
            screen.show("fell", "You were beaten. Try again!")
            self.told = world.time()
