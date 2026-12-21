import sys as _sys

_op = {name: number for number, name in enumerate(_ops)}
_module = type(_sys)
_new = object.__new__
_set = object.__setattr__


class ScriptError(Exception):
    pass


class Vector(tuple):
    __slots__ = ()

    def __new__(cls, x=0.0, y=0.0, z=0.0):
        return tuple.__new__(cls, (float(x), float(y), float(z)))

    x = property(lambda self: self[0])
    y = property(lambda self: self[1])
    z = property(lambda self: self[2])

    def __add__(self, other):
        if not isinstance(other, Vector):
            return NotImplemented
        return Vector(self[0] + other[0], self[1] + other[1], self[2] + other[2])

    def __sub__(self, other):
        if not isinstance(other, Vector):
            return NotImplemented
        return Vector(self[0] - other[0], self[1] - other[1], self[2] - other[2])

    def __mul__(self, by):
        if isinstance(by, Vector):
            return Vector(self[0] * by[0], self[1] * by[1], self[2] * by[2])
        if not isinstance(by, (int, float)):
            return NotImplemented
        return Vector(self[0] * by, self[1] * by, self[2] * by)

    __rmul__ = __mul__

    def __truediv__(self, by):
        return self * (1 / by)

    def __neg__(self):
        return Vector(-self[0], -self[1], -self[2])

    def __repr__(self):
        return f"Vector({self[0]}, {self[1]}, {self[2]})"

    def dot(self, other):
        return self[0] * other[0] + self[1] * other[1] + self[2] * other[2]

    def cross(self, other):
        return Vector(
            self[1] * other[2] - self[2] * other[1],
            self[2] * other[0] - self[0] * other[2],
            self[0] * other[1] - self[1] * other[0],
        )

    def length(self):
        return self.dot(self) ** 0.5

    def distance(self, other):
        return (self - other).length()

    def normalized(self):
        length = self.length()
        return self * (1 / length) if length > 0 else self

    def lerp(self, other, amount):
        return self + (other - self) * amount

    def replace(self, x=None, y=None, z=None):
        return Vector(
            self[0] if x is None else x,
            self[1] if y is None else y,
            self[2] if z is None else z,
        )


Vector.zero = Vector()
Vector.one = Vector(1, 1, 1)
Vector.up = Vector(0, 1, 0)


class Rotation(tuple):
    __slots__ = ()

    def __new__(cls, x, y, z, w):
        return tuple.__new__(cls, (x, y, z, w))

    def __mul__(self, other):
        if isinstance(other, Vector):
            return _nl(_op["turn.apply"], self, other)
        if isinstance(other, Rotation):
            return _nl(_op["turn.combine"], self, other)
        raise TypeError("a rotation can only be multiplied with a vector or another rotation")

    def __repr__(self):
        return f"Rotation({self[0]}, {self[1]}, {self[2]}, {self[3]})"

    def inverse(self):
        return _nl(_op["turn.inverse"], self)

    def forward(self):
        return self * Vector(0, 0, -1)

    def blend(self, other, amount):
        return _nl(_op["turn.blend"], self, other, amount)


class Input:
    __slots__ = ("_who",)

    def __init__(self, who=None):
        self._who = who

    yaw = property(lambda self: _nl(_op["input.yaw"], self._who))
    pitch = property(lambda self: _nl(_op["input.pitch"], self._who))

    def held(self, name):
        return _nl(_op["input.held"], self._who, name)

    def pressed(self, name):
        return _nl(_op["input.pressed"], self._who, name)

    def stick(self, name):
        return _nl(_op["input.stick"], self._who, name)

    def direction(self):
        return _nl(_op["input.direction"], self._who)

    def aim(self):
        return _nl(_op["input.aim"], self._who)

    def set_aim(self, direction):
        _nl(_op["input.set_aim"], self._who, direction)


class Part:
    __slots__ = ("_entity", "_name")

    def __init__(self, entity, name):
        _set(self, "_entity", entity)
        _set(self, "_name", name)

    def __getattr__(self, name):
        return _nl(_op["field.get"], self._entity, self._name, name)

    def __setattr__(self, name, value):
        _nl(_op["field.set"], self._entity, self._name, name, value)

    def __delattr__(self, name):
        _nl(_op["field.set"], self._entity, self._name, name, None)

    __getitem__ = __getattr__
    __setitem__ = __setattr__
    __delitem__ = __delattr__

    def __contains__(self, name):
        return name in self.values()

    def __iter__(self):
        return iter(self.values())

    def values(self):
        return _nl(_op["entity.get"], self._entity, self._name) or {}

    def __repr__(self):
        return f"{self._name}: {self.values()}"


class Entity:
    __slots__ = ("_bits",)

    def __init__(self, bits):
        _set(self, "_bits", bits)

    def __getattr__(self, name):
        found = _nl(_op["entity.look"], self, name)
        if found is True:
            return Part(self, name)
        return found[0] if found else None

    def __setattr__(self, name, value):
        _nl(_op["entity.set"], self, name, value)

    def __delattr__(self, name):
        _nl(_op["entity.set"], self, name, None)

    def __eq__(self, other):
        return isinstance(other, Entity) and self._bits == other._bits

    def __hash__(self):
        return hash(self._bits)

    def __repr__(self):
        return _nl(_op["entity.describe"], self)

    def exists(self):
        return _nl(_op["entity.exists"], self)

    def position(self):
        return _nl(_op["entity.position"], self)

    def rotation(self):
        return _nl(_op["entity.rotation"], self)

    def eyes(self):
        return _nl(_op["entity.eyes"], self)

    def input(self):
        return Input(self) if _nl(_op["entity.has_input"], self) else None

    def send(self, name, data=None, player=None):
        _nl(_op["entity.send"], self, name, data, player)

    def destroy(self):
        _nl(_op["entity.destroy"], self)


_current = [None]


class Script:
    def __new__(cls, *_, **__):
        self = _new(cls)
        self.entity = _current[0]
        return self


class _State:
    __slots__ = ()

    def __getattr__(self, name):
        return _nl(_op["mover.state"], name)

    def __setattr__(self, name, value):
        _nl(_op["mover.set_state"], name, value)

    def __delattr__(self, name):
        _nl(_op["mover.set_state"], name, None)

    __getitem__ = __getattr__
    __setitem__ = __setattr__
    __delitem__ = __delattr__


class Mover:
    def __new__(cls, *_, **__):
        self = _new(cls)
        self.entity = _current[0]
        return self

    state = _State()
    position = property(lambda self: _nl(_op["mover.position"]))
    velocity = property(
        lambda self: _nl(_op["mover.velocity"]),
        lambda self, value: _nl(_op["mover.set_velocity"], value),
    )
    grounded = property(
        lambda self: _nl(_op["mover.grounded"]),
        lambda self, value: _nl(_op["mover.set_grounded"], value),
    )
    rotation = property(
        lambda self: _nl(_op["mover.rotation"]),
        lambda self, value: _nl(_op["mover.set_rotation"], value),
    )

    def walk(self, velocity, acceleration):
        _nl(_op["mover.walk"], velocity, acceleration)

    def fall(self, scale=None):
        _nl(_op["mover.fall"], scale)

    def jump(self, height):
        _nl(_op["mover.jump"], height)

    def turn(self, direction, degrees=None):
        _nl(_op["mover.turn"], direction, degrees)


def _function(number, name):
    def call(*values):
        return _nl(number, *values)

    call.__name__ = name
    return call


def _library(of):
    library = _module(of)
    for number, name in enumerate(_ops):
        first, _, short = name.partition(".")
        if first == of:
            setattr(library, short, _function(number, short))
    return library


def _with_options(number, count):
    def call(*values, **options):
        return _nl(number, *values, *[None] * (count - len(values)), options)

    return call


world = _library("world")
world.cast = _with_options(_op["world.cast"], 3)
world.near = _with_options(_op["world.near"], 2)
world.spawn = lambda **components: _nl(_op["world.spawn"], components)
rotation = _library("rotation")
rotation.identity = Rotation(0.0, 0.0, 0.0, 1.0)
sound = _library("sound")
screen = _library("screen")
camera = _library("camera")
game = _library("game")
save = _library("save")


def _read(name):
    found = _nl(_op["save.read"], name)
    return tuple(found) if found else None


save.read = _read


class _Memory:
    __slots__ = ()

    def __getattr__(self, name):
        return _nl(_op["memory.get"], name)

    def __setattr__(self, name, value):
        _nl(_op["memory.set"], name, value)

    def __delattr__(self, name):
        _nl(_op["memory.set"], name, None)

    __getitem__ = __getattr__
    __setitem__ = __setattr__
    __delitem__ = __delattr__


game.memory = _Memory()


def _box(kind):
    return lambda children=(), **style: {**style, "kind": kind, "children": children}


def _shape(kind):
    return lambda value, **style: {**style, "kind": kind, "value": value}


ui = _library("ui")
ui.show = _with_options(_op["ui.show"], 2)
for _kind in ("column", "row", "grid", "stack"):
    setattr(ui, _kind, _box(_kind))
for _kind in ("text", "bar", "image", "space"):
    setattr(ui, _kind, _shape(_kind))
ui.button = lambda value, clicked, **style: {
    **style, "kind": "button", "value": value, "clicked": clicked,
}
ui.slider = lambda value, changed, **style: {
    **style, "kind": "slider", "value": value, "changed": changed,
}

if _side == "client":
    input = Input()


def print(*values, sep=" ", end=""):
    _nl(_op["print"], sep.join(str(value) for value in values))


math = _library("math")
math.pi = 3.141592653589793
math.tau = 2 * math.pi
math.inf = float("inf")
math.nan = float("nan")
math.sqrt = lambda x: x**0.5 if x >= 0 else _fail("math domain error")
math.floor = lambda x: int(x // 1)
math.ceil = lambda x: -int(-x // 1)
math.trunc = int
math.fabs = lambda x: abs(float(x))
math.radians = lambda degrees: degrees * math.pi / 180
math.degrees = lambda radians: radians * 180 / math.pi
math.hypot = lambda *parts: sum(part * part for part in parts) ** 0.5
math.atan = lambda x: math.atan2(x, 1)
math.isnan = lambda x: x != x
math.isfinite = lambda x: x - x == 0
math.copysign = lambda size, sign: abs(size) if sign >= 0 else -abs(size)


def _fail(text):
    raise ValueError(text)


class Random:
    def __init__(self, seed=1):
        self.seed(seed)

    def seed(self, seed):
        self._now = (int(seed) * 2654435769 + 1013904223) & 0xFFFFFFFFFFFFFFFF

    def random(self):
        self._now = (self._now + 0x9E3779B97F4A7C15) & 0xFFFFFFFFFFFFFFFF
        mixed = self._now
        mixed = ((mixed ^ (mixed >> 30)) * 0xBF58476D1CE4E5B9) & 0xFFFFFFFFFFFFFFFF
        mixed = ((mixed ^ (mixed >> 27)) * 0x94D049BB133111EB) & 0xFFFFFFFFFFFFFFFF
        return ((mixed ^ (mixed >> 31)) >> 11) / (1 << 53)

    def uniform(self, low, high):
        return low + (high - low) * self.random()

    def randint(self, low, high):
        return low + int(self.random() * (high - low + 1))

    def randrange(self, start, stop=None):
        return self.randint(0, start - 1) if stop is None else self.randint(start, stop - 1)

    def choice(self, items):
        return items[self.randint(0, len(items) - 1)]

    def shuffle(self, items):
        for i in range(len(items) - 1, 0, -1):
            other = self.randint(0, i)
            items[i], items[other] = items[other], items[i]


_shared = Random()
random = _module("random")
random.Random = Random
for _name in ("seed", "random", "uniform", "randint", "randrange", "choice", "shuffle"):
    setattr(random, _name, getattr(_shared, _name))

_public = [name for name in list(globals()) if not name.startswith("_")]
_public = [name for name in _public if name not in ("math", "random", "Random", "ScriptError")]
_own = _module("narcoleptic")
for _name in _public:
    setattr(_own, _name, globals()[_name])
_own.__all__ = _public
_builtin = {"narcoleptic": _own, "math": math, "random": random}
if _side == "movement":
    del _builtin["random"]
_modules = {}


def _load(file, name):
    module = _module(name)
    module.__file__ = file
    module.__dict__.update((name, getattr(_own, name)) for name in _public)
    _modules[file] = module
    try:
        _run(file, module.__dict__)
    except BaseException:
        _modules.pop(file, None)
        raise
    return module


def _import(name, globals=None, locals=None, fromlist=(), level=0):
    if name in _builtin and not level:
        return _builtin[name]
    folder = (globals or {}).get("__file__", "").rpartition("/")[0]
    for _ in range(level - 1):
        folder = folder.rpartition("/")[0]
    path = name.replace(".", "/")
    places = [folder] if level else [folder, ""]
    for place in places:
        start = f"{place}/" if place else ""
        file = f"{start}{path}.py"
        if path and (file in _modules or _exists(file)):
            module = _modules.get(file) or _load(file, name)
            if fromlist or "." not in name:
                return module
            for part in reversed(name.split(".")[1:]):
                outer = _module("folder")
                setattr(outer, part, module)
                module = outer
            return module
        if fromlist and all(_exists(f"{start}{path}/{item}.py".lstrip("/")) for item in fromlist):
            outer = _module(name)
            for item in fromlist:
                inside = f"{start}{path}/{item}.py".lstrip("/")
                setattr(outer, item, _modules.get(inside) or _load(inside, item))
            return outer
    known = ", ".join(sorted(_builtin))
    raise ImportError(f"there is no module {name} here, only your own scripts, {known}")


_builtins = _sys.modules["builtins"]
_builtins.__import__ = _import
_builtins.print = print
for _name in (
    "breakpoint", "compile", "copyright", "credits", "eval", "exec", "exit", "help", "input",
    "license", "open", "quit",
):
    if hasattr(_builtins, _name):
        delattr(_builtins, _name)

_base = Mover if _side == "movement" else Script
_events = (
    "start", "tick", "frame", "touched", "left", "used", "message", "joined", "leaving", "move",
    "removed",
)


def _load_class(file):
    _modules.pop(file, None)
    module = _load(file, file)
    found = None
    for value in list(module.__dict__.values()):
        if isinstance(value, type) and issubclass(value, _base) and value.__module__ == file:
            found = value
    if found is None:
        raise ScriptError(f"{file} has to contain a class that extends {_base.__name__}")
    events = sum(1 << i for i, name in enumerate(_events) if callable(getattr(found, name, None)))
    return found, events


def _create(found, entity):
    _current[0] = entity
    return found()


def _renew(known, found):
    known.__class__ = found


def _steer(found, entity, dt):
    _current[0] = entity
    found().move(Input(), dt)


def _forget_modules():
    _modules.clear()
