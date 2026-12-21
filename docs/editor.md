# The editor

```sh
cargo run -p editor
```

Here you create a project, open one, or try the demo. To open a project directly, add its folder: `cargo run -p editor -- demo`.

## Projects

A project is a folder with everything that belongs to a game:

| | |
|---|---|
| `project.ron` | The settings: name, first scene, languages, number of players, gravity and so on |
| `controls.ron` | Keys and gamepad buttons |
| `*.scene.ron` | The levels. They have to be directly in the project's folder |
| `*.glb`, `scripts`, `sounds` | Models, scripts and sounds. You can sort models and sounds into folders |
| `.cooked`, `.narcoleptic` | Made by the engine. You can delete them at any time |

What you choose for a new project only fills in the settings. The languages decide what its first scripts are written in. You can take one, a pack such as Rust + Luau, or [your own mix](languages.md#language-packs). Change them with **Project → Settings**. Choices for 2D and for different looks will appear there when the engine supports them.

The same window is where you add and remove the actions of the game, such as `dash` or `bag`, and choose their keys and gamepad buttons. [Scripts](scripting.md#controls) ask for them by name.

## Exporting

**Project → Export** makes a folder that runs on its own. Give the whole folder to others. They need a graphics card that supports Vulkan.

- The game contains scenes, scripts, sounds and prepared models, but not your `.glb` and `.blend` files. Anyone can read the scenes and scripts, except that scripts in Rust and C++ are included without their source code.
- When the editor runs from source, it builds the programs first. That can take ten minutes the first time. You can continue working, but keep the editor open. For Windows games on Linux, you need what the [readme](../README.md) lists for Windows builds.
- Linux games need a system that is about as new as the one they were built on.
- Playing together has no menu yet. Start the game from a terminal with `--host`, or `--connect ADDRESS`.
- If something goes wrong, look at `logs` in `~/.local/share/narcoleptic`, or `%APPDATA%\narcoleptic` on Windows.

The same works without a window: `cargo run -p editor -- my_game --export FOLDER --for linux,windows --server`.

## Building a level

- **Add objects:** use the **Add** menu, or drag a shape, model or sound from **Files** into the view. Drag a script onto an object to add it there.
- **Arrange them:** select an object and drag its arrows, rings or handles. In **Objects**, drag one object onto another to attach it, so that they move together.
- **Change them:** **Properties** shows everything about the selected object. **Add component** gives it new abilities, such as a collider, a light or a script.
- **Try it:** press **Play** (F5). This runs the real game, including its server and scripts. When you stop, the scene is as it was before.
- **Try it together:** the menu beside **Play** opens a window for each of up to four players, and can pretend that everyone has lag.

The small round icons are objects without a model, such as lights, sounds and zones. Green lines show the collider of the selected object.

If several objects are selected, they move, rotate and scale together, but **Properties** only changes the last one.

## Keys

| Key | Effect |
|---|---|
| Right mouse | Look around, and fly with W, A, S, D, Q and E. Shift is faster, and the wheel changes the speed |
| Wheel | Move closer or further away |
| Middle mouse | Move sideways |
| F | Go to the selected object |
| Click | Select. With Shift or Ctrl, select several |
| W, E, R | Move, rotate or scale |
| Ctrl while dragging | Switch snapping on or off |
| Escape | Cancel dragging, or select nothing |
| F2 | Rename |
| Ctrl+D, Delete | Duplicate, delete |
| Ctrl+Z, Ctrl+Y | Undo, redo |
| Ctrl+S, Ctrl+Shift+S | Save, save as |
| Ctrl+N, Ctrl+O | New scene, open a scene |
| F5 | Play or stop |
| F1 | Show how fast everything runs |

## Good to know

- New files show up by themselves, and models that you export again from Blender are reloaded, also while playing.
- Scripts are written in your own code editor. Double-click a script to open it. While playing, changes to it apply at once. [Rust and C++](languages.md#building-rust-and-c) need a few seconds.
- Scene files stay readable text. The editor leaves out values that are at their default, and doesn't keep comments.
- If another program changes the scene file, the editor asks before replacing it.
- While you edit, no game and no server runs. **Play** with one player runs everything inside the editor, without a network connection. Only with two or more players does the editor open a connection, on your own computer.
- If the game crashes while you play, the editor keeps running and your scene is safe.
