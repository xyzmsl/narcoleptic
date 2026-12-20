# Narcoleptic

Narcoleptic is a 3D game engine written in Rust. It can currently run scenes made of Blender models, with physics and sound, and let you walk around in them, alone or with others. Games are scripted in Luau. See the [scripting guide](docs/scripting.md), the [plan](docs/plan.md) and the [roadmap](docs/roadmap.md).

```sh
cargo run                                      # run the demo scene
cargo run -- my_model.glb                      # look at your own model
cargo run -- --help                            # all options
cargo test --workspace                         # some tests need a GPU
cargo run --target x86_64-pc-windows-gnu       # Windows build, run through Wine
```

The Windows build needs `mingw-w64-gcc` and `rustup target add x86_64-pc-windows-gnu`.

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

To change them, edit `assets/controls.ron`. Scenes without a `Character` start out flying, and there you hold the right mouse button to look.

## Playing together

```sh
cargo run -- --host                       # play, and let others join
cargo run -p server                       # only a server, without a window
cargo run -- --connect 192.168.1.20       # join either of them
```

- Up to 8 people can play. Servers use UDP port 27600. To let people join over the internet, forward that port in your router.
- Everyone needs the same version of the game, and the same models and scripts.
- Anyone who can reach the port can join, because there are no passwords yet.
- The first visit to a server remembers its fingerprint. If it changes later, the connection is refused.
- `--lag 100 --loss 2` pretends to have a bad connection, to try out how that feels.

## Making a scene

1. Export from Blender as glTF 2.0 (`.glb`) with **Punctual Lights** and **Cameras** turned on. Sun and point lights are supported.
2. Turn the model into a scene, keeping both files in the same folder:

   ```sh
   cargo run -- assets/my_model.glb --save assets/my_model.scene.ron
   ```

3. Edit the scene file. For example, add `"Spin": (degrees_per_second: 90.0),` to an entity to make it turn.
4. Run it with `cargo run -- assets/my_model.scene.ron`.

Saving again replaces the scene file, including your edits.

Some useful components. `assets/demo.scene.ron` has examples of all of them:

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
| `crates/assets` | Models, the glTF loader and cooked files |
| `crates/scene` | Built-in components, parents and scene files |
| `crates/physics` | Solid things and characters |
| `crates/audio` | Sounds and music |
| `crates/net` | Multiplayer |
| `crates/script` | Luau scripts |
| `crates/render` | The renderer |
| `crates/runtime` | Window, main loop, controls and debug overlay |
| `player` | The program that runs a scene, with or without a window |
| `server` | The rules of the game, and the dedicated server |
| `assets` | The demo scene, its scripts and sounds, and the controls |
| `tools` | Scripts that make the demo's models and sounds |
