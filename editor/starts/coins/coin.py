from narcoleptic import *


class Coin(Script):
    def touched(self, other):
        if not other.Character:
            return
        other.Data.coins = (other.Data.coins or 0) + 1
        sound.play("sounds/coin.wav", self.entity.position(), 0.6)
        self.entity.destroy()
