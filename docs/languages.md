# Script languages

You can write a game in any of these, and mix them. For a new project you choose one language or a [language pack](#language-packs), such as Rust + Luau. **Project → Settings** changes it, and **New script** lets you pick another for each script.

| | Files | Good for | Needs |
|---|---|---|---|
| Luau | `.luau` | Most games. Simple, fast, and changes keep the script's values | Nothing |
| Python | `.py` | People who know Python, and games with few scripts. The slowest one | Nothing |
| JavaScript | `.js` | People who know the web | Nothing |
| TypeScript | `.ts` | The same, with types, so your code editor helps more | Nothing |
| Rust | `.rs` | Heavy calculations | [Rust](https://rustup.rs) and `rustup target add wasm32-unknown-unknown` |
| C++ | `.cpp` | The same | [LLVM](https://releases.llvm.org) with `clang++` and `wasm-ld` |

Only you need Rust or LLVM. Players of an exported game need nothing.

All of them can do the same things, with the same names. The [scripting guide](scripting.md) explains those, with examples in Luau. This page shows how they look in the other languages. For larger examples, create an **Adventure** in the languages you like: it is always the same game.

## Language packs

A pack says which language each part of the game is written in:

| Part | What it contains | In Rust + Luau |
|---|---|---|
| Rules | Health, pickups, levels and saved games | Luau |
| Movement | How the player walks, jumps and dashes | Rust |
| Enemies | Enemies and moving platforms | Rust |
| Menus | Menus, and everything else that one player sees | Luau |

There are packs of Rust or C++ with Luau, Python or TypeScript. **Your own mix** lets you choose a language for every part. The first scripts of the project are then written that way, and new scripts start with the language of their part. In `project.ron`, a pack looks like this:

```ron
language: Luau,
other_languages: {
    Movement: Rust,
    Enemies: Rust,
},
```

## Mixing by hand

The end of a file's name says which language it is, and `.client` and `.move` work everywhere. An entity can have scripts in different languages:

```ron
"Scripts": ["scripts/hero.move.cpp", "scripts/hero.py", "scripts/hero.client.luau"],
```

They work together through [Data](scripting.md#data), [messages](scripting.md#messages) and `game.memory`. A script can only load helper files in its own language.

## Python

```python
from narcoleptic import *


class Lamp(Script):
    def start(self):
        self.on = True

    def used(self, player):
        self.on = not self.on
        self.entity.PointLight = {"candela": 800} if self.on else None
        self.entity.Transform.translation += Vector(0, 0.1, 0)
        player.Data.coins = (player.Data.coins or 0) + 1
```

- Options are named arguments: `world.spawn(Name="Box", Transform={})`, `world.near(place, 5, ignore=self.entity)`, `ui.text("Hello", size=30)`.
- What you read from `Data` or get in a message is a dictionary: `data["coins"]`. A hit is one too: `hit["entity"]`.
- `save.read(name)` returns `(data, version)`, or `None`.
- You can import your own files, `math` and `random`. Other modules and packages from the internet aren't available.
- Changing a list or dictionary you read from a component or `game.memory` does nothing. Assign a new one.

## JavaScript and TypeScript

```ts
export default class Lamp extends Script {
    on = true;

    used(player: Entity) {
        this.on = !this.on;
        this.entity.PointLight = this.on ? { candela: 800 } : null;
        const place = this.entity.Transform;
        place.translation = place.translation.add(new Vector(0, 0.1, 0));
        player.Data.coins = (player.Data.coins ?? 0) + 1;
    }
}
```

- JavaScript is the same without the types.
- Vectors have methods instead of operators: `a.add(b)`, `a.sub(b)`, `a.scale(2)`. Turn one with `rotation.apply(vector)`.
- Options come last: `ui.column([...], { gap: 8 })`.
- `save.read(name)` returns `{ data, version }`, or `null`.
- Import your own files with `import { tool } from "./tools"`. Packages from npm aren't available.
- The types are removed before running and not checked. Your code editor does that. `enum` and `namespace` don't work.

## Rust

```rust
use narcoleptic::*;

#[derive(Default)]
pub struct Lamp {
    off: bool,
}

impl Script for Lamp {
    fn used(&mut self, me: Entity, player: Entity) {
        self.off = !self.off;
        if self.off {
            me.remove::<PointLight>();
        } else {
            me.set(PointLight {
                candela: 800.0,
                ..Default::default()
            });
        }
        me.change(|place: &mut Transform| place.translation.y += 0.1);
        player.set_data("coins", player.data("coins").number() + 1.0);
    }
}
```

- The entity is an argument, `me`. A script has to be `pub` and have a `Default`.
- Movement scripts implement `Mover`, whose function is called `steer`, because `move` means something else in Rust.
- `game::remember(name, value)` and `game::recall(name)` are `game.memory`.
- Use other files with `use crate::scripts::tools::tool;`.
- Cargo packages aren't available.

## C++

```cpp
#include <narcoleptic.hpp>

struct Lamp : Script {
    bool on = true;

    void used(Entity player) override {
        on = !on;
        if (on) {
            entity.set(PointLight{.candela = 800});
        } else {
            entity.remove<PointLight>();
        }
        entity.change<Transform>([](Transform &place) { place.translation.y += 0.1f; });
        player.set_data("coins", player.data("coins").number() + 1);
    }
};

SCRIPT(Lamp)
```

- End every script with `SCRIPT(Name)`. Every class needs its own name.
- The C++ standard library isn't available. Use `String`, `List` and `Maybe`, and `min`, `max`, `sin` and so on without `std::`.
- `game::remember(name, value)` and `game::recall(name)` are `game.memory`.
- Put shared code into `.hpp` files.

## Building Rust and C++

The editor builds them when you open a project, press **Play** or save a file while playing. That takes a few seconds. Mistakes appear at the bottom with file and line, and the last version that worked keeps running. `cargo run -- my_game` builds them too.

They become WebAssembly, so one build works on Linux and Windows. Exported games contain only the result, not the source code.

After a change, Rust and C++ scripts start from the beginning. The other languages keep what is in `self` or `this`.

## Limits

- **Time:** a script that works for more than about 0.1 seconds at once is stopped, in every language.
- **Memory:** 64 MB for each engine and side. Luau, JavaScript with TypeScript, Rust and C++ are separate engines. Python has no limit.
- **Trust:** no script can open files, use the network or start programs in the normal way. Python is easier to break out of than the others, so only play Python games from people you trust.

## Speed

Measured in the development build. Exported games are faster.

| | 1000 scripts that each move something, per tick | Arithmetic, compared to Luau |
|---|---|---|
| Luau | 5 ms | |
| Rust | 9 ms | 4 times as fast |
| C++ | 14 ms | 4 times as fast |
| JavaScript, TypeScript | 18 ms | 3 times as slow |
| Python | 26 ms | 20 times as slow |

A tick has 16 ms for everything. So Luau is the best choice for many small scripts, because it exchanges things with the engine the fastest. Rust and C++ pay off when a script calculates a lot before it answers.

## Help in your code editor

The editor writes descriptions of everything scripts can use into `.narcoleptic`, for every language the project contains. In VS Code, install the extension for your language: Luau Language Server, Python with Pylance, rust-analyzer or clangd. JavaScript and TypeScript need none.

## Other languages

Anything that becomes WebAssembly could be added in the same way as Rust and C++, such as C, Zig, Go or C#. Each needs its own small library that talks to the engine.
