# The editor

```sh
cargo run -p editor
```

This opens the demo. To open another scene, add its file: `cargo run -p editor -- assets/my_level.scene.ron`. If the file doesn't exist, you start with a floor, a sun, a sky and a player, and the file is created when you save.

A scene has to be in the same folder as its models, sounds and scripts.

## Building a level

- **Add objects:** use the **Add** menu, or drag a shape, model or sound from **Files** into the view. Drag a script onto an object to add it there.
- **Arrange them:** select an object and drag its arrows, rings or handles. In **Objects**, drag one object onto another to attach it, so that they move together.
- **Change them:** **Properties** shows everything about the selected object. **Add component** gives it new abilities, such as a collider, a light or a script.
- **Try it:** press **Play** (F5). This runs the real game, including its server and scripts. When you stop, the scene is as it was before.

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

- New files show up by themselves, but a model that you export again is only reloaded when you restart the editor.
- Scripts are written in your own code editor. While playing, changes to them apply at once.
- Scene files stay readable text. The editor leaves out values that are at their default, and doesn't keep comments.
- If another program changes the scene file, the editor asks before replacing it.
- If the game crashes while you play, the editor keeps running and your scene is safe.
