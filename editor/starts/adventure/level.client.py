from narcoleptic import *


class Level(Script):
    def tick(self, dt):
        left = self.entity.Data.left or 0
        screen.show("goal", f"Guards left: {left}" if left > 0 else "The gate is open")
