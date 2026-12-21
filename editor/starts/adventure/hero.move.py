from narcoleptic import *

RUN = 6.5
DASH = 17
DASH_TIME = 0.18
DASH_WAIT = 0.9
JUMP = 1.5
LATE_JUMP = 0.1
EARLY_JUMP = 0.12


class Hero(Mover):
    def move(self, input, dt):
        state = self.state
        direction = input.direction()
        state.air = 0 if self.grounded else (state.air or 0) + dt
        state.wish = EARLY_JUMP if input.pressed("jump") else max((state.wish or 0) - dt, 0)
        state.wait = max((state.wait or 0) - dt, 0)
        if self.grounded:
            state.jumps = 0

        first = state.air <= LATE_JUMP and state.jumps == 0
        if state.wish > 0 and (first or (state.jumps or 0) < 2):
            state.jumps = 1 if first else 2
            state.wish = 0
            self.jump(JUMP)

        if input.pressed("dash") and state.wait == 0:
            way = direction if direction.length() > 0.1 else self.rotation.forward()
            state.way = way.normalized()
            state.dash = DASH_TIME
            state.wait = DASH_WAIT
        if (state.dash or 0) > 0:
            state.dash -= dt
            self.velocity = state.way * DASH
            self.turn(state.way)
            return

        self.walk(direction * RUN, 60 if self.grounded else 25)
        self.fall(1.7 if self.velocity.y < 0 else 1)
        if input.held("fire") or input.held("aim"):
            self.turn(input.aim(), 1080)
        else:
            self.turn(direction, 720)
