from narcoleptic import *


class Run(Mover):
    def move(self, input: Input, dt: float):
        state = self.state
        state.air = 0 if self.grounded else (state.air or 0) + dt
        if input.pressed("jump") and self.grounded:
            self.jump(1.5)
        self.walk(input.direction() * 5, 60)
        self.fall()
        self.turn(input.direction(), 720)
        state.way = self.velocity
