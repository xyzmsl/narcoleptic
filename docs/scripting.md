# Scripting

Scripts can be written in Luau, Python, JavaScript, TypeScript, Rust and C++. They can all do the same. The examples here use [Luau](https://luau.org), and [Script languages](languages.md) shows what is different in the others.

Scripts live in the project's `scripts` folder. Create them in the [editor](editor.md), under **Files** or in the properties of an object. An entity runs the scripts in its `Scripts` component:

```ron
"Scripts": ["scripts/lamp.luau", "scripts/lamp.client.luau"],
"Data": {"brightness": Number(800.0)},
"Usable": "Switch",
```

| File name | Where it runs |
|---|---|
| `lamp.luau` | On the server, which decides what happens in the game |
| `lamp.client.luau` | On every player's computer. For what only one player sees: menus, cameras, decoration |
| `hero.move.luau` | On both. Says how a character [moves](#movement) |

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
| `message(name, data, player)` | When the other side [sent something](#messages) |
| `joined(player)`, `leaving(player)` | When a player comes or goes. Every script hears this. Server only |
| `frame(dt)` | Before every picture. For [cameras](#cameras) and smooth decoration. Client only |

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
| `entity:position()`, `entity:rotation()` | Its place in the world, and where it faces |
| `entity:eyes()` | Where a character looks from |
| `entity:input()` | What its player does, or `nil` without a player. Server only |
| `entity:send(name, data, player)` | Sends a [message](#messages) |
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
| `world.cast(from, direction, distance, search)` | The first solid thing [in a direction](#looking-around), or `nil` |
| `world.near(position, radius, search)` | A list of everything solid near a place |
| `world.gravity()` | The gravity from the project settings |
| `rotation.around(axis, degrees)` | A rotation. Combine two with `*`, or turn a vector with `rotation * vector` |
| `rotation.towards(direction)` | A rotation that faces a direction |
| `rotation.identity` | No rotation |
| `sound.play(file, position, volume)` | Plays a sound. From the server, everyone hears it |
| `screen.show(key, text)` | Shows a line of text, or removes it if the text is `nil`. Client only |
| `ui.show(name, element, placement)`, `ui.hide(name)` | Shows and removes [menus and bars](#menus-and-bars). Client only |
| `camera.set(position, rotation, degrees)` | Moves the [camera](#cameras). Client only |
| `game.load(scene)`, `game.scene()` | Changes the [level](#levels), and says which one it is |
| `game.quit()` | Closes the game. Client only |
| `save.write(name, version, data)` | [Saves](#saved-games) something |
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

## Controls

You decide what the actions are called and which buttons they use, in **Project → Settings** or in `controls.ron`. Scripts only know the names:

| | |
|---|---|
| `input:held("fire")` | Whether it is held down |
| `input:pressed("jump")` | Whether it was pressed just now |
| `input:stick("move")` | Two directions as a vector: `x` is right, `y` is forward |
| `input:direction()` | Where the player wants to go in the world, as a vector of up to length 1 |
| `input:aim()` | The direction the player aims in |
| `input:set_aim(direction)` | Turns the player's view. Client only |
| `input.yaw`, `input.pitch` | The same as angles |

Client scripts use the global `input`, server scripts `entity:input()`, and movement scripts get it as an argument. While a menu is open, nothing is pressed.

## Movement

Without a movement script, characters walk, run and jump as the `Character` component says. With one, the script decides everything. Collisions, steps and slopes are still handled by the engine.

```lua
local hero = {}

function hero.move(self: Mover, input: Input, dt: number)
    local direction = input:direction()
    self:walk(direction * 6, if self.grounded then 60 else 20)
    self:fall()
    self:turn(direction, 720)

    if self.grounded then
        self.state.jumps = 0
    end
    if input:pressed("jump") and self.state.jumps < 2 then
        self.state.jumps += 1
        self:jump(1.5)
    end
end

return hero
```

| | |
|---|---|
| `self.velocity` | The speed. You can also change it directly |
| `self.position`, `self.rotation`, `self.grounded` | Where it is, where it faces, and whether it stands on something |
| `self.state` | Up to 32 values to remember. Others can read them in `entity.CharacterState` |
| `self:walk(velocity, acceleration)` | Gets closer to this speed, without changing how fast it falls |
| `self:fall(scale)` | Applies gravity |
| `self:jump(height)` | Jumps this many metres high |
| `self:turn(direction, degrees_per_second)` | Turns towards a direction |

The player's computer runs this immediately, without waiting for the server. When an answer arrives, it repeats the steps the server didn't know about yet. So the script has to give the same result every time:

- Remember things only in `self.state`. Everything else in `self`, and variables outside the function, go wrong.
- It can read the world, but not change it, send messages or play sounds. Do that in the other scripts.
- There are no random numbers and no `world.time()`.

Enemies can have one too. Then `input` contains what their server script writes into `CharacterInput`, and no buttons are pressed.

## Cameras

Add a `PlayerCamera` to the character to choose a view: `FirstPerson`, `ThirdPerson`, `TopDown` or `Side`. Distance, angle and crosshair can be changed there. Without it, players look through the character's eyes.

For anything else, move the camera yourself in every `frame`. When you stop doing that, the normal view is back:

```lua
local orbit = {}

function orbit:start()
    self.angle = 0
end

function orbit:frame(dt)
    self.angle += dt * 10
    local middle = self.entity:position()
    local away = rotation.around(vector.create(0, 1, 0), self.angle) * vector.create(0, 3, 8)
    camera.set(middle + away, rotation.towards(-away), 50)
end

return orbit
```

`camera.position()` and `camera.rotation()` are what the normal view would be, so you can also add to it, for example to shake it.

## Messages

Scripts of both sides can talk about an entity. Data can be a value or a table of values, up to 12 KB.

```lua
local merchant = {}

function merchant:message(name, data, player)
    if name == "buy" and player and (player.Data.coins or 0) >= 5 then
        player.Data.coins -= 5
        self.entity:send("thanks", { left = player.Data.coins }, player)
    end
end

return merchant
```

- From the client, `self.entity:send("buy")` reaches the server scripts of the entity. They learn which player sent it.
- From the server it reaches the client scripts of all players, or only of the one you name.
- **Check everything** that comes from a player. Someone may have changed their game: are they close enough, and can they afford it?
- For something that lasts, such as health, use `Data`. Players who join later see it too.

## Looking around

```lua
local blaster = {}

function blaster:tick()
    local input = self.entity:input()
    if not input or not input:pressed("fire") then
        return
    end
    local search = { ignore = self.entity, seen_by = self.entity }
    local hit = world.cast(self.entity:eyes(), input:aim(), 50, search)
    if hit and hit.entity.Data.health then
        hit.entity.Data.health -= 1
    end
end

return blaster
```

A hit has `entity`, `position`, `normal` and `distance`. The search is optional:

| | |
|---|---|
| `ignore` | An entity or a list of them. Their children are ignored too |
| `radius` | Casts a ball instead of a thin line |
| `seen_by` | Looks at the world as this player saw it when they pressed the button. Server only |

With lag, players see others where they were a moment ago. `seen_by` makes shots fair: what was in the crosshair is hit. It goes back up to two thirds of a second, and only for things that move.

## Menus and bars

You describe what should be there, and show it again whenever something changes. That is cheap, even in every `tick`.

```lua
local hud = {}

function hud:tick()
    if self.entity ~= world.player() then
        return
    end
    local health = self.entity.Data.health or 100
    ui.show("health", ui.bar(health / 100, { width = 300, color = "#e0565b" }), { at = "bottom left" })
    if input:pressed("jump") and health < 100 then
        self:menu()
    end
end

function hud:menu()
    local function close()
        ui.hide("menu")
    end
    ui.show("menu", ui.column({
        background = "#101418",
        width = 360,
        ui.text("Paused", { size = 40, align = "center" }),
        ui.button("Go on", close),
        ui.button("Quit", game.quit),
    }), { menu = true, dim = 0.4, cancelled = close })
end

return hud
```

| Element | |
|---|---|
| `ui.column({ ... })`, `ui.row({ ... })` | Below or beside each other |
| `ui.grid({ columns = 4, ... })` | Cells of the same size, for inventories |
| `ui.stack({ ... })` | On top of each other |
| `ui.text(text, style)` | Text |
| `ui.button(label, clicked, style)` | The label is text or an element |
| `ui.slider(value, changed, style)` | Chooses a value from 0 to 1 |
| `ui.bar(value, style)` | Shows a value from 0 to 1 |
| `ui.image(file, style)` | A PNG or JPEG from the project |
| `ui.space(size)` | Empty space |

Styles are `width`, `height`, `gap`, `padding`, `color`, `background`, `radius` for round corners, `size` of the text, `align`, `opacity`, `wrap` and `disabled`. Sizes assume a screen that is 1080 high, and grow with the window. `false` in a list is skipped, which is useful with `if`.

The placement says where it goes:

| | |
|---|---|
| `at` | `"center"`, `"top"`, `"bottom right"` and so on |
| `over`, `offset` | Follows an entity, for names and health bars over heads |
| `margin` | Distance from the edge |
| `menu` | Shows the mouse pointer and pauses the player's controls. The game itself goes on. Menus work with the mouse, arrow keys, WASD and gamepads |
| `cancelled` | Called for Esc, or B on a gamepad |
| `dim` | How dark everything behind it gets, from 0 to 1 |

It disappears together with the script that showed it.

## Levels

`game.load("temple.scene.ron")` on the server takes everyone to another scene. Everything in the old one is gone, except for:

- `Data` of the players' characters
- `game.memory`, a table on the server for anything else, shared by the scripts of all languages. It lasts until the game is closed

## Saved games

```lua
local keeper = {}

function keeper:used(player)
    save.write("slot1", 2, { level = game.scene(), coins = player.Data.coins or 0 })
end

function keeper:start()
    local data, version = save.read("slot1")
    if data and version == 1 then
        data.coins = 0
    end
    self.found = data
end

return keeper
```

- You choose the version. Increase it when you change what is inside, and repair old data after reading it, as here.
- `save.read` returns `nil` if there is nothing. `save.list()` has all names, and `save.delete(name)` removes one.
- Data can be anything except entities and functions, up to 4 MB.
- What the server saves is on the computer that runs it. Client scripts save on the player's own computer, which is good for settings. The two don't mix.
- Files are in `~/.local/share/narcoleptic/saves`, or `%APPDATA%\narcoleptic\saves` on Windows. If one is damaged, the one before it is used.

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

- A script that works for more than about 0.1 seconds at once, or runs out of memory, is stopped until a script file changes. All scripts of one side share 64 MB. If that happens to a movement script, the character walks as if it had none.
- Scripts can't open files, use the network or start programs.
- Random numbers are the same every time the game starts, so that problems can be repeated.

## Examples

Create a project that starts with **Adventure** to see all of this together: a third-person game with its own movement, shooting, enemies, menus, two levels and a saved game.

These are in `demo/scripts`:

- `door.luau`: a door that swings away from whoever opens it
- `coin.luau` and `coin.client.luau`: a pickup, and its spinning model
- `player.client.luau`: the number of coins on the screen
