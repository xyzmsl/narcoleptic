from narcoleptic import *


def read():
    saved = save.read("adventure")
    if not saved:
        return None
    data, version = saved
    return {**data, "potions": 0} if version == 1 else data


class Title(Script):
    def message(self, name, data, player):
        saved = read()
        if name == "ready":
            self.entity.send("saved", {"found": saved is not None, "won": game.memory.won})
        elif name == "continue" and saved:
            game.memory.saved = saved
            game.load(saved["level"])
        elif name == "new":
            game.memory.saved = None
            game.memory.won = None
            game.load("island.scene.ron")
