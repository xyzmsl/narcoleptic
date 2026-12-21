import math

from narcoleptic import *


class Platform(Script):
    def start(self):
        data = self.entity.Data
        self.origin = self.entity.Transform.translation
        self.by = data.by or Vector(0, 3, 0)
        self.seconds = data.seconds or 4

    def tick(self, dt):
        part = 0.5 - 0.5 * math.cos(world.time() / self.seconds * math.pi)
        self.entity.Transform.translation = self.origin + self.by * part
