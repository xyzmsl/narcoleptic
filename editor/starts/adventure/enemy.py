from narcoleptic import *

SIGHT = 10
REACH = 1.5
HARM = 12
PAUSE = 0.8
LOWEST = -15
TURNS = [0, 35, -35, 70, -70, 110, -110]


class Enemy(Script):
    def start(self):
        self.entity.Data.enemy = True
        self.entity.Data.health = 4
        self.pause = 0
        self.home = self.entity.position()

    def target(self):
        here = self.entity.position()
        best, closest = None, SIGHT
        for other in world.near(here, SIGHT, ignore=self.entity):
            distance = other.position().distance(here)
            if other.Data.hero and distance < closest:
                best, closest = other, distance
        return best

    def around(self, way, target):
        entity = self.entity
        ignore = [entity, target] if target else entity
        chest = entity.position() + Vector.up * 0.9
        for turn in TURNS:
            attempt = rotation.around(Vector.up, turn) * way
            wall = world.cast(chest, attempt, 1.1, ignore=ignore)
            ground = world.cast(chest + attempt * 0.9, -Vector.up, 5, ignore=ignore)
            if ground and not wall:
                return attempt
        return Vector.zero

    def tick(self, dt):
        entity = self.entity
        here = entity.position()
        if entity.Data.health <= 0 or here.y < LOWEST:
            sound.play("sounds/impact.wav", here, 0.8)
            entity.destroy()
            return
        self.pause -= dt
        target = self.target()
        goal = target.position() if target else self.home
        way = (goal - here).replace(y=0)
        if target and goal.distance(here) < REACH:
            way = Vector.zero
            if self.pause <= 0:
                self.pause = PAUSE
                target.Data.health -= HARM
                sound.play("sounds/land.wav", goal, 1)
        elif way.length() < 0.3:
            way = Vector.zero
        else:
            way = self.around(way.normalized(), target)
        entity.CharacterInput = {"direction": way, "run": target is not None}
