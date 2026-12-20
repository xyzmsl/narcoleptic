# Narcoleptic: roadmap to v1

Everything planned for v1 is listed here, and this file is expected to change as we learn. The design and the reasons behind it are in [plan.md](plan.md).

Sizes are relative: S, M, L. A phase is finished when its "Done when" line is true.

## Phase 0: Foundation (S)

**Done when:** a lit, spinning cube runs on Linux and under Wine.

- [x] Cargo workspace
- [x] Window, resizing and presentation
- [x] Main loop with a fixed 60 Hz simulation and smooth rendering in between
- [x] Lit cube
- [x] Screenshots and simulation without a window, for automated tests
- [x] Windows cross-build, running under Wine

## Phase 1: Rendering (M)

**Done when:** you can fly through a Blender scene.

- [x] Load glTF meshes, materials, textures and node transforms
- [x] PBR materials, including normal maps, cutouts and glass
- [x] Sun and point lights
- [x] Shadows from the sun and from the four brightest point lights
- [x] Fly camera
- [x] Debug overlay with `egui`

## Phase 2: World and scenes (M)

**Done when:** a scene reloads identically and runs without a window.

- [x] Our own ECS
- [x] Reflection: one derive registers a component for every system that needs it
- [x] Scene save and load
- [x] Asset pipeline that cooks source files into fast-loading ones
- [x] Headless mode running a real scene

## Phase 3: Gameplay basics (M)

**Done when:** you can walk, jump and push objects.

- [x] Physics with `rapier3d`
- [x] Character controller
- [x] Input mapping for keyboard, mouse and gamepad
- [x] Sound effects, music and 3D audio

## Phase 4: Multiplayer (L)

**Done when:** two clients play smoothly with 100 ms latency and 2% packet loss.

- [x] Dedicated server
- [x] In-process transport, so single-player uses the same code
- [x] Network transport with `quinn`
- [x] Component replication
- [x] Client prediction for the player's own character
- [x] Interpolation for everything else
- [x] Automated tests with simulated lag and packet loss
- [ ] First test on a real Windows PC

## Phase 5: Luau scripting (M)

**Done when:** a door and a pickup work in multiplayer with no game-specific Rust.

- [x] Sandboxed Luau with time and memory limits
- [x] Component access from scripts
- [x] Separate client and server scripts
- [x] Hot reload

## Phase 6: Editor (L)

**Done when:** you can build and test a level without editing files.

- [x] Viewport
- [x] Scene tree
- [x] Inspector
- [x] Move, rotate and scale gizmos
- [x] Undo and redo
- [x] Scene save and load from the editor
- [x] Play button

## Phase 7: The game (L)

**Done when:** a friend can download it and join your server.

- [ ] Skeletal animation
- [ ] Game UI
- [ ] Messages from client scripts to server scripts, which menus will need
- [ ] Linux and Windows packages
- [ ] The game itself

## Unscheduled

Found while building, not yet assigned to a phase.

- [ ] Spot lights (currently skipped with a warning)
- [x] Draw many copies of the same mesh at once
- [ ] Keep still objects in shadow maps while others move. One moving object currently redraws every map it is in
- [ ] Save what physics remembers, so that a saved scene continues exactly
- [x] Characters that can be seen
- [ ] Third-person camera
- [ ] Faster replication. Inside one program, 10,000 moving objects take about 17 ms per tick, which is too slow for 60 ticks per second. Over a network, about 400 moving objects fit in one tick
- [ ] Names, passwords or invitations for servers. Anyone who can reach the port can join
- [ ] Send missing models and scripts to players who join, or at least notice that they differ
- [ ] Let scripts look for what is in a direction or near a place
- [ ] Type definitions for scripts, so that code editors can complete and check them
- [ ] Load models in the background, so that new ones don't cause a pause
- [ ] Reload models while the editor or the game runs
- [ ] Change the colors of a model in the editor
- [ ] Copy and paste between scenes
- [ ] Look at and change objects in the editor while playing
- [ ] Play with several players from the editor
- [ ] Compressed textures in cooked files, to use less GPU memory
- [ ] Reflections and indirect light from the scene itself, so that rooms don't get sky light through their roof

## Not in v1

Global illumination, terrain streaming, visual scripting, macOS, mobile and consoles.
