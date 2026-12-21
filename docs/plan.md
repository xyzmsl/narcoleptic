# Narcoleptic: plan

**Goal for v1:** an engine for many kinds of games, 2D and 3D, alone or together. Games are built in our own editor, scripted in the language you like, and run on Linux and Windows.

**What we measure it against:** a large indie co-op action game, with fast movement, parties of up to 4, a solo home base, small levels and open areas. If the engine can carry that, smaller games fit too. The game itself is a separate project.

## Design decisions to lock in early

1. **Server-authoritative from the start.** Single-player is just a client talking to a server in the same process, so multiplayer never has to be retrofitted.
2. **Register each component once.** One Rust derive feeds scene files, the editor inspector, script bindings and network replication.
3. **Separate simulation from rendering.** The simulation runs at a fixed 60 Hz and can run without a window, which gives us the dedicated server and automated tests.
4. **The engine has no game rules.** Whatever one game may want differently belongs in project settings or scripts. Choices for a new project only fill in settings, so they can all be changed later.

## Stack

| Area | Choice |
|---|---|
| **We write** | Renderer, ECS, reflection, scenes, asset pipeline, replication, editor |
| Graphics | `wgpu` **30**, not 31, because the current `egui-wgpu` requires 30. It uses Vulkan on both systems, and other APIs only if Vulkan is missing |
| Window and input | `winit`, `gilrs` |
| Physics | `rapier3d` |
| Scripting | `mlua` for Luau, `rustpython` for Python, `rquickjs` for JavaScript, `swc` to remove TypeScript's types, `wasmtime` for Rust and C++ |
| Network transport | `quinn` (encrypted QUIC), plus an in-process version |
| Audio | `kira` |
| Editor UI | `egui`, `egui_dock` |
| Files | `gltf` for models, `ron` for scenes, `postcard` for network and cooked data |

We write our own move/rotate/scale gizmo, since `transform-gizmo-egui` is still on an older `egui`.

## How the parts fit together

- **World** (`crates/ecs`): entities made of components. `#[derive(Component)]` describes a component's fields, and registering it makes it available by name. Scene files, replication, scripts and the editor use this.
- **Scene files** (`.scene.ron`): readable text, meant to be edited by hand and compared in Git. Missing fields get their default, and mistakes are reported with their line. Anything that shouldn't be saved implements `Component` by hand.
- **Models** (`crates/assets`): the first load converts a `.glb` into a cooked file in `.cooked`, next to the assets. Later loads use that until the source changes. Cooked files are safe to delete and aren't in Git.
- **Ticks:** game logic only changes the world in `Game::tick`. The same scene and number of ticks always give the same result on the same build.
- **Physics** (`crates/physics`): the components are what counts. Games can move things or change their speed at any time, and physics picks it up. Saved scenes contain places and speeds, but not how things touch, so stacks may settle slightly differently after loading.
- **Characters:** a `CharacterInput` says what to do in the next tick. The player, a script or the network can write it.
- **Input** (`crates/runtime`): games ask about actions such as `jump`. `controls.ron` next to the scene connects them to keys, mouse buttons and gamepads.
- **Audio** (`crates/audio`): follows the world, and exists only when there is a window. Nothing in a tick depends on it.
- **Game rules** (`server`): the `server` package is both a library and the dedicated server. The player program always runs as a client. In single player, the server runs inside it and both take their ticks together, so nothing is delayed.
- **Frame pacing:** on Wayland the desktop tells us when to draw, so we don't also wait for the display. Doing both gave 18 fps on a 180 Hz screen with an NVIDIA card.

## Multiplayer

All of this is in `crates/net`.

- **Transport:** a `Connection` carries reliable messages and packets that may get lost. There is one for inside the program, one for QUIC, and one that wraps another and adds delay and loss.
- **Replication:** every registered component is copied to all clients, unless it is registered with `.server_only()`. Each tick the server compares what changed, field by field, and sends each client whatever it hasn't confirmed yet. A lost packet needs no special treatment, because the next one contains the newest values.
- **Two worlds on the client:** one is an exact copy of the newest state, and is used for prediction. The other is what you see. It runs a few ticks behind, so that movement stays smooth when packets are late or lost. That delay adapts to the connection, and is zero in single player.
- **Prediction:** your own character moves immediately. Every answer from the server restarts from its state and repeats the inputs it hasn't seen yet. In the open, the result is the same as on the server, apart from a millimetre or two on some edges. When pushing crates it differs by a few centimetres, which is faded out.
- **No waiting for the next tick:** keys are read right before each tick, and the own character is drawn where it is at this moment, by predicting the part of a tick that has passed. Everything else is drawn between the last two ticks.
- **Changing levels:** every level has a number. Whatever still belongs to an older one is ignored, so nothing gets mixed up.
- **Fair shots:** the server remembers where moving things were in the last 40 ticks. A script can search the world as a player saw it. Only positions are kept, so this is cheap.
- **Clocks:** each tick uses exactly one input. Clients run up to 5% faster or slower to keep one input waiting on the server. If an input is late, the character waits for up to 15 ticks.
- **Security:** connections are encrypted. A server creates its own certificate, and clients remember it on the first visit and refuse a different one later. The server checks everything clients send. There are no accounts or passwords yet.

## Scripting

`crates/script` runs scripts in six languages. [scripting.md](scripting.md) and [languages.md](languages.md) explain how to use them.

- **One core for all languages:** everything a script can ask the engine for is one numbered function with neutral values. A language only translates its own values to those, so all of them can do the same, and one test describes what each has to manage.
- **Two kinds:** Luau, Python and JavaScript run directly. Rust and C++ are compiled to WebAssembly with the tools the developer already has, which gives one file for all systems, reloading and a sandbox. An engine is started when the first script needs it.
- **Why RustPython:** the normal Python would have to be shipped with every game, and it can't be locked in. RustPython is slower, but it is part of the program.

- **One environment per side:** the server and each client have their own environment, and the file name decides where a script runs. Every file gets its own global variables.
- **Access to components:** scripts use the same descriptions as scene files, so a new component is available without extra code. The world is handed to the scripts while they run, so no unsafe code is needed.
- **Callbacks instead of long-running scripts:** a script is a table or class with functions. That makes reloading simple, because only the functions are replaced.
- **Movement:** scripts with `.move` in their name get their own environment on the server and on each client. Everything they remember is part of the replicated state, so the client can go back and repeat ticks. The rest of the world is read-only for them.
- **User interface:** scripts describe what to show, and the engine lays it out and draws it. There is no separate format to learn, and nothing to keep in step by hand.
- **Trust:** scripts can't reach files, the network or other programs. A watchdog thread stops scripts that run too long, and normal scripts don't pay for it. Numbers that would break physics, such as infinity, are refused.
- **Using things:** the client sends where the player looks and whether they press E. The server decides what that is, and tells the client through the `LooksAt` component, so both always agree.
- **Cost:** 1000 scripts that each change something in every tick take 3 to 6 ms per tick in the development build.

## Editor

`editor` is a program of its own. [editor.md](editor.md) explains how to use it.

- **The scene file is the document:** the editor changes the scene as data and shows it through the normal renderer. Objects keep their numbers, so that a small change stays small in Git.
- **Undo:** every step stores the changed objects before and after. One drag is one step.
- **Play runs the real game:** it starts a server and a client from the document, so testing in the editor is the same as playing. The document isn't involved, and a crash of the game doesn't take it down.
- **Properties need no extra code:** they are made from the component descriptions. Only details such as units, color pickers and lists of files are added by hand.
- **Tests without a window:** they click, drag and type in the real interface.

## Projects

- **The folder is the project:** everything a game needs is in one folder, and the engine contains nothing about a specific game. `project.ron` has the rules, and `controls.ron` is separate because a server doesn't need it.
- **Players of different games can't meet:** client and server compare the game's name and gravity when someone joins.
- **An exported game is the player program plus the folder:** the program looks for `game/project.ron` next to itself. That way, exporting doesn't compile the game, only the engine, and only once.
- **Where the programs come from:** the editor uses `programs/Linux` and `programs/Windows` next to itself if they exist. Otherwise it builds them from source. The first way is meant for releases of the editor.
- **Choices appear when they work:** the editor doesn't show settings that the engine can't do yet.

## Performance

`cargo run -- --benchmark --size 1920x1080` measures the CPU and GPU time of a scene without a window. The debug overlay (F1) shows the same while playing. At the end of phase 3, the demo needs about 1 ms of each per frame on an RTX 2060, in the development build.

## Order of work

The phases and their checklists are in [roadmap.md](roadmap.md). Multiplayer comes before scripting and the editor because it is the riskiest part and affects both.

Phases 7 to 13 turn the engine from one demo into a tool for any game:

- **Projects come first**, because the engine still contains rules of the demo, such as how far a player can reach. Every later feature would add more of them.
- **Scripted movement comes next**, because it is now the riskiest part. Movement is built into the engine today, and clients predict it. Games need their own movement, and it has to give the same result on both sides.
- **2D uses the same world, physics, scripts and multiplayer as 3D**, seen by a flat camera and limited to a plane. That avoids a second engine. If tile maps show that the 3D physics isn't good enough for this, we use `rapier2d` there.
- **Looks come late**, because they change only the renderer. Low-poly and stylized need little, and realistic needs the most work.
- **Every phase ends with a small sample game.** It shows what is missing, and later becomes a starting point for new projects.

## Testing

- **Each phase:** simulation tests without a window, scene round-trip tests, and network tests with simulated lag and loss.
- **Windows:** Wine catches build and basic runtime problems, but not driver bugs. It also lacks some network options, so there we fall back to a plain socket. It mistakes some letters for media keys (D, for example), so a few editor shortcuts don't work there. We still need a test on a real Windows PC.

## Main risks

- **Editor scope:** it can grow forever, so it gets only what the roadmap lists.
- **Physics prediction:** we predict only the player's own character. Other objects follow the server, which avoids needing identical physics on every machine.
- **An engine for everything:** no engine is the best at every kind of game. The sample games decide what gets built, not a list of features.
- **Library upgrades:** `wgpu` and `egui` change often, so we pin versions and upgrade only between phases.
