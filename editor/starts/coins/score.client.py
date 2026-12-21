from narcoleptic import *


class Score(Script):
    def tick(self, dt):
        if self.entity != world.player():
            return
        left = sum(1 for other in world.each("Name") if other.Name.startswith("Coin"))
        coins = self.entity.Data.coins or 0
        if left > 0:
            screen.show("score", f"Coins: {coins}, {left} left")
        else:
            screen.show("score", f"All done! You found {coins} coins")
