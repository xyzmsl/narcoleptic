# Scripting

Scripts are written in [Luau](https://luau.org) and live in the project's `scripts` folder. Create them in the [editor](editor.md), under **Files** or in the properties of an object. An entity runs the scripts in its `Scripts` component:

```ron
"Scripts": ["scripts/lamp.luau", "scripts/lamp.client.luau"],
"Data": {"brightness": Number(800.0)},
"Usable": "Switch",
```

- Files ending in `.client.luau` run on every player's computer. All others run on the server.
- The server decides what happens in the game. Use client scripts for what only one player sees, such as text on the screen or decoration.
- In single player, both run in the same program.

## A first script

A script returns a table of functions. All of them are optional.

```lua
local lamp = {}

function lamp:start()
    self.on = true
    self.brightness = self.entity.Data.brightness or 1000
end

function lamp:used(player)
    self.on = not self.on
    self.entity.PointLight = if self.on then { candela = self.brightness } else nil
    sound.play("sounds/impact.wav", self.entity:position(), 0.3)
end

return lamp
```

| Function | Called |
|---|---|
| `start()` | Once, before anything else |
| `tick(dt)` | 60 times per second |
| `touched(other)` | When something starts touching the entity. Server only |
| `left(other)` | When it stops touching. Server only |
| `used(player)` | When a player looks at the entity from close by and presses E. The project settings say how close. Needs a `Usable` component with the text to show. Server only |
| `removed()` | When the entity or its script is gone |

`self` belongs to one entity. `self.entity` is the entity, and you can store anything else in it.

`touched` works for things that physics moves, and for sensors. A sensor is a collider that lets everything through: `"Collider": (shape: Sphere(0.5), sensor: true)`. Touching or using a child entity counts for its parent too, if the child has no script for it.

## Entities and components

```lua
local example = {}

function example:start()
    local entity = self.entity
    entity.Transform.translation += vector.create(0, 1, 0)
    entity.PointLight = { candela = 500 }
    entity.PointLight = nil
    entity.Collider = { shape = { Box = vector.create(1, 2, 1) }, friction = 0.2 }

    if entity.RigidBody then
        entity.Velocity = { linear = vector.create(0, 5, 0) }
    end
end

return example
```

- Components have the same names and fields as in scene files. One that isn't there is `nil`.
- Fields you leave out get their default.
- Positions in `Transform` are relative to the parent. `entity:position()` is the place in the world.
- Lists and tables you read from a component are copies. To change one, assign a new one.

| | |
|---|---|
| `entity:exists()` | Whether it is still there |
| `entity:position()` | Its place in the world |
| `entity:destroy()` | Removes it and its children |

### Data

`Data` holds named values: true or false, numbers, text, vectors and entities. Everyone can see them, so it is how server scripts tell client scripts what is going on:

```lua
local shop = {}

function shop:used(player)
    player.Data.coins = (player.Data.coins or 0) + 1
end

return shop
```

It is also saved in scene files. What you store in `self` is not.

## Libraries

Luau's own `math`, `string`, `table`, `vector` and so on are available, and also:

| | |
|---|---|
| `world.spawn({ Name = "Box", Transform = {} })` | Creates an entity |
| `world.find("Box")` | The first entity with that name, or `nil` |
| `world.each("RigidBody")` | A list of all entities with that component |
| `world.players()` | A list of the players' characters. Server only |
| `world.player()` | Your own character, or `nil`. Client only |
| `world.time()` | Seconds since the scripts started |
| `rotation.around(axis, degrees)` | A rotation. Combine two with `*`, or turn a vector with `rotation * vector` |
| `rotation.towards(direction)` | A rotation that faces a direction |
| `rotation.identity` | No rotation |
| `sound.play(file, position, volume)` | Plays a sound. From the server, everyone hears it |
| `screen.show(key, text)` | Shows a line of text, or removes it if the text is `nil`. Client only |
| `require("scripts/tools")` | What `scripts/tools.luau` returns |
| `print(...)` | Writes to the terminal |

Rotations also have `:inverse()`, `:forward()` and `:blend(other, amount)`.

## Client scripts

Client scripts can read everything, but change only entities they created themselves. An entity with a `Parent` disappears together with it:

```lua
local glow = {}

function glow:start()
    self.light = world.spawn({ Parent = self.entity, Transform = {}, PointLight = { candela = 200 } })
end

function glow:tick()
    self.light.PointLight.candela = 200 + 100 * math.sin(world.time() * 3)
end

return glow
```

Every player needs the same script files, because they aren't sent by the server.

## Completion in your code editor

Projects contain descriptions of everything scripts can use, in `.narcoleptic/types.d.luau`. The editor updates that file by itself. In VS Code, install the extension **Luau Language Server**, which reads them through `.vscode/settings.json`.

To get suggestions for `self.entity`, write functions like this, as new scripts do:

```lua
local lamp = {}

function lamp.used(self: Script, player: Entity)
    self.entity.PointLight = nil
end

return lamp
```

It does the same as `function lamp:used(player)`.

Checking for mistakes is turned off in `.luaurc`, because the descriptions haven't been tested with it yet. To try it, change `nocheck` to `nonstrict`.

## While you work

- Save a script while the game runs, and it is replaced within half a second. `self` keeps its values, and `start` isn't called again.
- If the new version has a mistake in its syntax, the old one keeps running.
- Mistakes are written to the terminal with file and line. The latest one is also in the debug overlay (F1).

## Limits

- A script that works for more than about 0.1 seconds at once, or runs out of memory, is stopped until a script file changes. All scripts of one side share 64 MB.
- Scripts can't open files, use the network or start programs.
- Random numbers are the same every time the game starts, so that problems can be repeated.

## Examples

These are in `demo/scripts`:

- `door.luau`: a door that swings away from whoever opens it
- `coin.luau` and `coin.client.luau`: a pickup, and its spinning model
- `player.client.luau`: the number of coins on the screen
