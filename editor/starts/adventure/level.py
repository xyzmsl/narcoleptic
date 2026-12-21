from narcoleptic import *


class Level(Script):
    def start(self):
        spots = [spot for spot in world.each("Name") if spot.Name == "Enemy"]
        self.enemies = [self.guard(spot.position()) for spot in spots]
        self.gate = world.find("Gate")

    def guard(self, place):
        return world.spawn(
            Name="Guard",
            Transform={"translation": place},
            MeshRenderer={"file": "shapes", "mesh": "Person"},
            Character={"walk_speed": 1.5, "run_speed": 3.2, "faces": "Movement"},
            Scripts=["scripts/enemy.py", "scripts/enemy.client.py"],
        )

    def joined(self, player):
        saved = game.memory.saved
        if saved:
            player.Data.coins = max(player.Data.coins or 0, saved["coins"])
            player.Data.potions = max(player.Data.potions or 0, saved["potions"])

    def tick(self, dt):
        left = sum(1 for enemy in self.enemies if enemy.exists())
        self.entity.Data.left = left
        if self.gate:
            self.gate.Usable = "Go through the gate" if left == 0 else None
