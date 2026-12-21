from narcoleptic import *


class Enemy(Script):
    def tick(self, dt):
        health = self.entity.Data.health
        health = 4 if health is None else health
        bar = ui.bar(health / 4, width=90, height=10, color="#e0565b")
        ui.show(str(self.entity), bar, over=self.entity, offset=Vector(0, 2.1, 0))
