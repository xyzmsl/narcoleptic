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

## Phase 7: Projects (M)

**Done when:** you can create two different games in the editor and give someone a playable copy of each, without touching the engine's code.

- [x] A project folder with a settings file: name, first scene, number of players, gravity, reach, fall limits, sounds, controls. 2D and looks are added in phases 10 and 12
- [x] Start screen in the editor: new project, open project, recent projects
- [x] Choices for a new project, which fill in its settings and first scene. Choices appear once the engine supports them
- [x] Project settings in the editor, so that every choice can be changed later
- [x] Move rules out of the engine and into the project: reach, fall limits, footstep and impact sounds, number of players
- [x] Turn the demo into a project
- [x] Export a project as a Linux or Windows folder that runs by itself
- [x] Create scripts from the editor, and type definitions so that code editors can complete them
- [ ] Try the type definitions in a code editor, and turn on checking for mistakes
- [x] Reload models while the editor or the game runs
- [ ] Test an exported game on a real Windows PC

## Phase 8: Gameplay from scripts (L)

**Done when:** a third-person game with its own movement, menus and two levels is made only from scripts, and feels right with 100 ms of lag.

- [x] Movement written in scripts, which runs on the server and is predicted by the client
- [x] Cameras controlled by scripts, with third-person, first-person, top-down and side view included
- [x] Controls that each project defines itself
- [x] Messages between client and server scripts
- [x] Game UI: menus, health bars, inventories, with gamepad support
- [ ] Try the menus and movement with a real gamepad
- [x] Let scripts look for what is in a direction or near a place
- [x] Hit detection that is fair to players with lag
- [x] Change levels while playing, and keep chosen data
- [x] Saved games, with versions so that old ones keep working
- [x] Play with several players from the editor

## Phase 8b: More languages (M)

**Done when:** the same adventure can be created, played and won in every language.

- [x] Python, JavaScript, TypeScript, Rust and C++ beside Luau, mixed as you like
- [x] A language for new projects, and every start in all of them
- [x] Language packs such as Rust + Luau, and your own mix
- [x] Show key presses at once instead of one or two frames later
- [x] Build Rust and C++ scripts from the editor, and put them into exported games
- [x] Descriptions for code editors in every language
- [ ] Try the descriptions in a code editor with every language
- [ ] Build Rust and C++ scripts on a real Windows PC
- [ ] Wait for the display before reading the keys, on Windows and X11. That saves about one more frame
- [ ] Exchange components with the other languages as fast as with Luau
- [ ] Leave languages out of exported games that they don't use. All of them together add about 35 MB

## Phase 9: Characters and effects (L)

**Done when:** a small co-op mission with animated enemies that find their way to the players is fun to play.

- [ ] Skeletal animation from glTF
- [ ] Blending, separate upper and lower body, and events such as footsteps
- [ ] Attach things to bones, such as weapons
- [ ] Particles and trails
- [ ] Pathfinding for enemies
- [ ] Sound groups with their own volume, and music that changes with the action

## Phase 10: 2D (M)

**Done when:** a small 2D platformer with two players is made in the editor.

- [ ] Flat camera without perspective
- [ ] Sprites, sprite sheets and frame animation, with layers
- [ ] Tile maps, with painting in the editor
- [ ] Physics and movement limited to a plane
- [ ] 2D view, gizmos and snapping in the editor
- [ ] 2D starting points for new projects

## Phase 11: Large worlds (L)

**Done when:** you can cross a world of 4 x 4 km without pauses, with four players in different places.

- [ ] Load models, sounds and scenes in the background
- [ ] Split a world into pieces that load and unload around the players
- [ ] Reusable groups of objects, placed many times and edited once
- [ ] Terrain, with shaping and painting in the editor
- [ ] Grass and trees in large numbers
- [ ] Simpler models in the distance, and skipping what is hidden behind walls
- [ ] Precise positions far from the center of the world
- [ ] Send players only what is near them
- [ ] Faster replication. Inside one program, 10,000 moving objects take about 17 ms per tick, which is too slow for 60 ticks per second. Over a network, about 400 moving objects fit in one tick
- [ ] Levels built by scripts while the game runs, such as rooms in a random order
- [ ] Compressed textures in cooked files, to use less GPU memory
- [ ] Keep still objects in shadow maps while others move. One moving object currently redraws every map it is in

## Phase 12: Looks (L)

**Done when:** the same scene looks good as a realistic, a stylized and a low-poly game, only by changing project settings.

- [ ] Materials as files of their own, with an editor for them
- [ ] Spot lights (currently skipped with a warning)
- [ ] All looks: smooth edges, bloom, fog, color grading
- [ ] Realistic: reflections and indirect light from the scene itself, so that rooms don't get sky light through their roof, and soft contact shadows
- [ ] Stylized: light in steps, outlines, colored shadows
- [ ] Low-poly and retro: low resolution, few colors, hard pixels
- [ ] Custom shaders
- [ ] Graphics settings for players, from weak to strong computers

## Phase 13: Online and release (M)

**Done when:** a developer we don't know makes a small game with the guides alone, and their friends join it over the internet.

- [ ] Parties: invite friends from your own solo world, then move to a level together
- [ ] Join without forwarding a port in the router
- [ ] Names, passwords or invitations for servers. Anyone who can reach the port can join
- [ ] Notice when a player has different models or scripts, or send them
- [ ] Guides for a first 3D game and a first 2D game
- [ ] Downloads of the editor for Linux and Windows
- [ ] Linux exports that also run on older systems. For now they need a system as new as the one they were built on
- [ ] A menu in exported games to host and join
- [ ] Automatic tests on GitHub for every change
- [x] A license, so that others may use the engine

## Unscheduled

Found while building, not yet assigned to a phase.

- [x] Draw many copies of the same mesh at once
- [x] Characters that can be seen
- [ ] Save what physics remembers, so that a saved scene continues exactly
- [ ] Copy and paste between scenes
- [ ] Look at and change objects in the editor while playing
- [ ] Remember the layout of the editor
- [ ] FBX models

## Not in v1

Servers for more than 32 players, accounts and matchmaking, visual scripting, macOS, mobile and consoles.
