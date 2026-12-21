from narcoleptic import *


class Pickup(Script):
    def touched(self, other):
        if not other.Data.hero:
            return
        item = self.entity.Data.item or "coins"
        other.Data[item] = (other.Data[item] or 0) + 1
        sound.play("sounds/coin.wav", self.entity.position(), 0.6)
        self.entity.destroy()
