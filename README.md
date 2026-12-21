# Narcoleptic

Narcoleptic is a 3D game engine written in Rust. It has a level editor, physics, sound, multiplayer, game menus and scripts in Luau, Python, JavaScript, TypeScript, Rust or C++, and uses models from Blender. See the [editor guide](docs/editor.md), the [scripting guide](docs/scripting.md), the [languages](docs/languages.md), the [plan](docs/plan.md) and the [roadmap](docs/roadmap.md).

```sh
cargo run                                      # run the demo
cargo run -- my_game                           # run the project in this folder
cargo run -p editor                            # create games
cargo run -- my_model.glb                      # look at your own model
cargo run -- --help                            # all options
cargo test --workspace                         # some tests need a GPU
cargo run --target x86_64-pc-windows-gnu       # Windows build, run through Wine
```

Building needs a C++ compiler, for Luau and JavaScript. Games with Rust or C++ scripts [need a little more](docs/languages.md), and so do the tests. The Windows build needs `mingw-w64-gcc` and `rustup target add x86_64-pc-windows-gnu`.

## Controls

| | Keyboard and mouse | Gamepad |
|---|---|---|
| Look | Click, then move the mouse. Esc shows the pointer again | Right stick |
| Walk | WASD | Left stick |
| Run | Shift | Press the left stick |
| Jump | Space | A / cross |
| Use | E | X / square |
| Fly or walk | F | Y / triangle |
| Up and down while flying | E and Q | RB / R1 and LB / L1 |
| Debug overlay | F1 | |
| Full screen | F11 | |

Every project has its own, which you can change in the editor under **Project → Settings**. Flying has to be turned on there too, as it is in the demo. Scenes without a `Character` start out flying, and there you hold the right mouse button to look.

## Playing together

```sh
cargo run -- --host                       # play, and let others join
cargo run -p server                       # only a server, without a window
cargo run -- --connect 192.168.1.20       # join either of them
```

- The project settings say how many can play. Servers use UDP port 27600. To let people join over the internet, forward that port in your router.
- Everyone needs the same version of the game, and the same models and scripts.
- Anyone who can reach the port can join, because there are no passwords yet.
- The first visit to a server remembers its fingerprint. If it changes later, the connection is refused.
- `--lag 100 --loss 2` pretends to have a bad connection, to try out how that feels.

## Making a game

Start the [editor](docs/editor.md) and create a project. You can start from an empty level or from a small game, seen from any side. It can also export the game as a folder that runs on its own, for Linux and Windows.

To use your own models, export them from Blender as glTF 2.0 (`.glb`) into the folder of the project, and drag them into the view. Turn on **Punctual Lights** and **Cameras** in the export to include those. Sun and point lights are supported.

Scenes are text files, so you can also edit them by hand.

Some useful components. `demo/demo.scene.ron` has examples of all of them:

| Component | Effect |
|---|---|
| `"Collider": (shape: Box((1.0, 1.0, 1.0)))` | Makes an entity solid. Other shapes: `Sphere(0.5)`, `Capsule((radius: 0.5, height: 2.0))`, `Hull` and `Mesh` |
| `"RigidBody": ()` | Lets it fall and be pushed. Needs a `Collider` |
| `"Character": ()` | A place where players start, and what they are like |
| `"Scripts": ["scripts/door.luau"]` | What the entity does. See the [scripting guide](docs/scripting.md) |
| `"SoundSource": (file: "sounds/hum.ogg")` | A sound that comes from the entity |
| `"Music": (file: "sounds/music.ogg")` | Background music |

## Project layout

| Path | Contents |
|---|---|
| `crates/core` | Code that needs neither a window nor a GPU |
| `crates/ecs` | The world: entities, components and their descriptions |
| `crates/macros` | `#[derive(Component)]` |
| `crates/project` | Project settings |
| `crates/assets` | Models, the glTF loader and cooked files |
| `crates/scene` | Built-in components, parents and scene files |
| `crates/physics` | Solid things and characters |
| `crates/audio` | Sounds and music |
| `crates/net` | Multiplayer |
| `crates/script` | Scripts in all languages |
| `crates/render` | The renderer |
| `crates/runtime` | Window, main loop, controls and debug overlay |
| `editor` | The editor, which also creates and exports projects |
| `player` | The program that runs a scene, with or without a window |
| `server` | The rules of the game, and the dedicated server |
| `demo` | The demo project |
| `tools` | Scripts that make the demo's models and sounds |

## License

You can use Narcoleptic under the [MIT license](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), whichever you prefer. This includes the demo. Games you make with it are yours, and they can be free or commercial.

Unless you say otherwise, contributions you submit are licensed in the same two ways.
