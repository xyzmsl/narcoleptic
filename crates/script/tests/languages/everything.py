import math
import random
from narcoleptic import *
from helpers import double, Counter


def near(a, b):
    return a.distance(b) < 1e-5


def check(value, what):
    if not value:
        raise ValueError(f"wrong: {what}")


class Everything(Script):
    ticks = 0

    def start(self):
        e = self.entity
        check(not e.Name and not e.Collider and not e.Parent, "empty")
        e.Name = "Box"
        e.Collider = {"shape": {"Box": Vector(1, 2, 3)}, "sensor": True}
        check(e.Name == "Box" and "Box" in str(e), "name")
        check(e.Collider.shape["Box"] == Vector(1, 2, 3), "shape")
        check(e.Collider.friction > 0.59 and e.Collider.sensor, "collider")
        e.Collider.shape = "Hull"
        check(e.Collider.shape == "Hull", "hull")
        e.Transform.translation += Vector(0, 5, 0)
        e.Transform.rotation = rotation.around(Vector.up, 90)
        ahead = e.Transform.rotation.forward()
        check(near(ahead, Vector(-1, 0, 0)), "ahead")
        towards = rotation.towards(Vector(-1, 0, 0))
        check(near(towards * Vector(0, 0, -1), ahead), "towards")
        none = towards * towards.inverse()
        check(near(none.forward(), Vector(0, 0, -1)), "inverse")
        check(near(rotation.identity.blend(towards, 1).forward(), ahead), "blend")

        child = world.spawn(
            Name="Child",
            Parent=e,
            Transform={"translation": Vector(0, 0, -2)},
        )
        check(child.Parent == e and world.find("Child") == child, "child")
        check(near(child.position(), Vector(-2, 5, 0)), "position")
        check(len(world.each("Parent")) == 1 and not world.find("Nobody"), "each")
        child.Name = None
        check(not child.Name, "no name")

        check(e.Data.missing is None, "missing")
        e.Data.count = 1
        e.Data.count += double(1)
        e.Data.label = "hi"
        e.Data.open = False
        e.Data.place = Vector(1, 2, 3)
        e.Data.friend = child
        check(e.Data.friend == child and e.Data.open is False and e.Data.label == "hi", "data")
        e.Data.label = None
        check(not e.Data.label, "no label")

        game.memory.score = 5
        game.memory.list = [1, {"two": 2}]
        check(game.memory.score == 5 and game.memory.list[1]["two"] == 2, "memory")
        save.write("first", 2, {"gold": 7, "names": ["a", "b"]})
        data, version = save.read("first")
        check(version == 2 and data["gold"] == 7 and data["names"][1] == "b", "save")
        check(not save.read("other") and len(save.list()) == 1, "saves")
        save.delete("first")
        check(not save.list(), "deleted")

        hit = world.cast(Vector(0, 50, 0), Vector(0, -1, 0), 100)
        check(hit and hit["entity"].Name == "Floor" and hit["normal"].y > 0.9, "cast")
        check(not world.near(Vector.zero, 5, ignore=hit["entity"]), "near")
        check(abs(math.sin(math.pi / 2) - 1) < 1e-9 and math.floor(-1.5) == -2, "math")
        check(all(1 <= random.randint(1, 6) <= 6 for _ in range(50)), "random")
        self.counter = Counter()
        e.send("hello", {"list": [1, 2], "who": e})

    def tick(self, dt):
        self.ticks = self.counter.next()
        self.entity.Data.ticks = self.ticks
        self.entity.Data.time = world.time() + dt

    def touched(self, other):
        self.entity.Data.touched = other

    def message(self, name, data, player):
        if name == "ask" and data["list"][1] == 2 and data["who"] == self.entity:
            self.entity.Data.answer = player

    def removed(self):
        game.memory.removed = True
