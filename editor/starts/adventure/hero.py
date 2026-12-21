from narcoleptic import *

FULL = 100
WAIT = 0.22
RANGE = 60


class Hero(Script):
    def start(self):
        data = self.entity.Data
        data.hero = True
        data.health = data.health or FULL
        data.coins = data.coins or 0
        data.potions = data.potions or 0
        self.home = self.entity.position()
        self.wait = 0

    def tick(self, dt):
        entity = self.entity
        if entity.Data.health <= 0:
            entity.Data.health = FULL
            entity.Transform.translation = self.home
            entity.send("fell", None, entity)
            return
        self.wait = max(self.wait - dt, 0)
        input = entity.input()
        if input and input.held("fire") and self.wait == 0:
            self.wait = WAIT
            self.shoot(input)

    def shoot(self, input):
        entity = self.entity
        start = entity.eyes()
        hit = world.cast(start, input.aim(), RANGE, ignore=entity, seen_by=entity)
        end = hit["position"] if hit else start + input.aim() * RANGE
        entity.send("shot", {"from": entity.position() + Vector(0, 1.3, 0), "to": end})
        sound.play("sounds/shot.wav", start, 0.5)
        if hit and hit["entity"].Data.enemy:
            hit["entity"].Data.health -= 1
            entity.send("hit", None, entity)

    def message(self, name, _, player):
        data = self.entity.Data
        if player != self.entity:
            return
        if name == "drink" and data.potions > 0 and data.health < FULL:
            data.potions -= 1
            data.health = min(data.health + 50, FULL)
        elif name == "leave":
            game.load("main.scene.ron")
