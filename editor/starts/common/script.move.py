from narcoleptic import *


class Example(Mover):
    def move(self, input, dt):
        direction = input.direction()
        self.walk(direction * 5, 50)
        self.fall()
        self.turn(direction, 720)
        if self.grounded and input.pressed("jump"):
            self.jump(1.2)
