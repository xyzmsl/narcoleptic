from narcoleptic import *


class Gate(Script):
    def used(self, player):
        level = self.entity.Data.next
        data = player.Data
        saved = {"level": level, "coins": data.coins, "potions": data.potions}
        game.memory.saved = saved
        if level == "main.scene.ron":
            save.delete("adventure")
            game.memory.won = data.coins
        else:
            save.write("adventure", 2, saved)
        for other in world.players():
            other.Data.health = 100
        game.load(level)
