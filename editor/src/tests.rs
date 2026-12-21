use std::{
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use glam::{Quat, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::{Entity, Reflect, Value, World};
use narcoleptic_project::{Opened, Project};
use narcoleptic_runtime::{
    Game, Input, KeyCode, Mouse, MouseButton, TICK_RATE,
    egui::{self, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, vec2},
    run_ticks,
};
use narcoleptic_scene::{CameraView, Parent, Transform, spawn_scene, write_scene};
use narcoleptic_script::{Language, Pack, Part};
use player::{Line, Solo};
use server::{GameServer, registry};

use crate::{
    Editor, Shell,
    document::{Document, Id},
    projects::{Choices, Start, create},
    stage::Stage,
    templates::{self, Template},
    viewport::SYMBOLS,
};

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../demo");

fn demo() -> Document {
    let text = fs::read_to_string(Path::new(ASSETS).join("demo.scene.ron")).unwrap();
    Document::read(registry(), &text).unwrap()
}

fn find(document: &Document, name: &str) -> Id {
    let mut ids = document.scene().keys();
    *ids.find(|&&id| document.name(id) == name)
        .unwrap_or_else(|| panic!("there is no {name}"))
}

fn move_to(document: &mut Document, id: Id, place: Vec3, key: Option<&str>) {
    document.change("Move", key, |edit| {
        edit.set(
            id,
            "Transform",
            Transform::from_translation(place).to_value(),
        );
    });
}

fn translation(document: &Document, id: Id) -> Vec3 {
    let transform: Transform = document.get(id, "Transform").unwrap();
    transform.translation
}

#[test]
fn the_demo_is_stored_the_way_the_editor_saves_it() {
    let text = fs::read_to_string(Path::new(ASSETS).join("demo.scene.ron")).unwrap();
    assert!(
        demo().write().unwrap() == text,
        "open the demo in the editor and save it again"
    );
}

#[test]
fn one_drag_is_one_step() {
    let mut document = demo();
    let id = find(&document, "Ball 00");
    let start = translation(&document, id);
    for i in 1..10 {
        move_to(&mut document, id, Vec3::X * i as f32, Some("gizmo"));
    }
    document.seal();
    move_to(&mut document, id, Vec3::Y, Some("gizmo"));
    document.undo();
    assert_eq!(translation(&document, id), Vec3::X * 9.0);
    document.undo();
    assert_eq!(translation(&document, id), start);
    assert_eq!(document.undo_name(), None);
    document.redo();
    document.redo();
    assert_eq!(translation(&document, id), Vec3::Y);

    move_to(&mut document, id, Vec3::Z, Some("gizmo"));
    document.abandon();
    assert_eq!(translation(&document, id), Vec3::Y);
    assert_eq!(document.redo_name(), None);

    move_to(&mut document, id, Vec3::Z, Some("gizmo"));
    move_to(&mut document, id, Vec3::Y, Some("gizmo"));
    document.seal();
    document.undo();
    assert_eq!(translation(&document, id), Vec3::X * 9.0);
}

#[test]
fn unsaved_changes_are_noticed() {
    let mut document = demo();
    let id = find(&document, "Ball 00");
    assert!(!document.is_modified());
    move_to(&mut document, id, Vec3::X, Some("gizmo"));
    assert!(document.is_modified());
    document.mark_saved();
    assert!(!document.is_modified());
    move_to(&mut document, id, Vec3::Y, Some("gizmo"));
    assert!(document.is_modified());
    document.undo();
    assert!(!document.is_modified());
    document.undo();
    assert!(document.is_modified());
    move_to(&mut document, id, Vec3::Z, None);
    document.redo();
    assert!(document.is_modified());
    document.undo();
    assert!(document.is_modified(), "the saved state can't be reached");
}

#[test]
fn deleting_takes_children_along_and_undo_brings_all_back() {
    let mut document = Document::new(registry(), templates::new_scene());
    let parts = [(1, Template::Empty.build(Vec3::X))].into_iter().collect();
    let parent = document.insert("Add", &parts, Vec3::ZERO)[0];
    let child = document.insert("Add", &parts, Vec3::Y)[0];
    assert_eq!(document.name(child), "Empty 2");
    assert!(document.adopt(&[child], Some(parent)));
    let watcher = find(&document, "Player");
    let data = Value::Map(
        [(
            "target".to_owned(),
            Value::Enum(
                "Entity",
                Some(Box::new(Value::Entity(Entity::from_bits(child)))),
            ),
        )]
        .into(),
    );
    document.change("Data", None, |edit| edit.set(watcher, "Data", data));
    let before = document.write().unwrap();
    document.delete(&[parent]);
    assert!(!document.contains(parent) && !document.contains(child));
    let text = document.write().unwrap();
    assert!(text.contains("Entity(0)"), "{text}");
    Document::read(registry(), &text).unwrap();
    document.undo();
    assert_eq!(document.write().unwrap(), before);
}

#[test]
fn a_new_parent_leaves_things_where_they_are() {
    let mut document = demo();
    let (ball, door) = (find(&document, "Ball 00"), find(&document, "House door"));
    document.change("Turn", None, |edit| {
        let place = Transform {
            translation: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::from_rotation_y(1.0),
            scale: Vec3::splat(2.0),
        };
        edit.set(door, "Transform", place.to_value());
    });
    let before = document.place(ball).unwrap();
    assert!(document.adopt(&[ball], Some(door)));
    let after = document.place(ball).unwrap();
    assert!(after.abs_diff_eq(before, 1e-3), "{before} {after}");
    assert!(!document.adopt(&[door], Some(ball)), "it would be a loop");
    assert!(!document.adopt(&[door], Some(door)));
    assert!(document.adopt(&[ball], None));
    let after = document.place(ball).unwrap();
    assert!(after.abs_diff_eq(before, 1e-3), "{before} {after}");
}

#[test]
fn copies_refer_to_their_own_parts() {
    let mut document = demo();
    let (ball, door) = (find(&document, "Ball 00"), find(&document, "House door"));
    document.adopt(&[ball], Some(door));
    let copies = document.duplicate(&[ball, door]);
    assert_eq!(copies.len(), 1);
    let copied_ball = *document.families()[&Some(copies[0])].first().unwrap();
    assert_ne!(copied_ball, ball);
    assert_eq!(document.name(copies[0]), "House door 2");
    assert_eq!(document.name(copied_ball), "Ball 00");
    let parent: Parent = document.get(copied_ball, "Parent").unwrap();
    assert_eq!(parent.0.to_bits(), copies[0]);
}

#[test]
fn any_edits_can_be_undone_and_redone_and_are_shown() {
    let mut document = demo();
    let (mut stage, mut world) = (Stage::default(), World::new());
    let original = document.write().unwrap();
    let mut random = 12345_u32;
    let mut next = |below: usize| {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (random >> 8) as usize % below
    };
    let mut check = |document: &mut Document| {
        stage.update(&mut world, document);
        assert_eq!(world.len(), document.scene().len());
        for (&id, components) in document.scene() {
            let entity = stage.entity(id).unwrap();
            assert_eq!(stage.id(entity), Some(id));
            for info in document.registry().iter() {
                let mut shown = info.get(&world, entity);
                if let Some(value) = &mut shown {
                    value.map_entities(&mut |target| {
                        stage.id(target).map_or(Entity::NONE, Entity::from_bits)
                    });
                }
                assert_eq!(shown.as_ref(), components.get(info.name), "{}", info.name);
            }
        }
    };
    check(&mut document);
    for round in 0..400 {
        let ids: Vec<Id> = document.scene().keys().copied().collect();
        let (a, b) = (ids[next(ids.len())], ids[next(ids.len())]);
        match next(8) {
            0 => drop(document.duplicate(&[a])),
            1 if ids.len() > 30 => document.delete(&[a]),
            2 | 3 => drop(document.adopt(&[a], Some(b))),
            4 => drop(document.adopt(&[a, b], None)),
            5 => drop(document.undo()),
            6 => drop(document.redo()),
            _ => move_to(&mut document, a, Vec3::splat(next(9) as f32), Some("gizmo")),
        }
        if round % 10 == 0 {
            check(&mut document);
        }
    }
    let last = document.write().unwrap();
    let mut steps = 0;
    while document.undo_name().is_some() {
        document.undo();
        steps += 1;
    }
    check(&mut document);
    assert!(steps > 50);
    assert!(document.write().unwrap() == original);
    for _ in 0..steps {
        document.redo();
    }
    check(&mut document);
    let mut redone = document.write().unwrap();
    while document.redo_name().is_some() && redone != last {
        document.redo();
        redone = document.write().unwrap();
    }
    assert!(redone == last);
}

#[test]
fn every_new_object_can_be_saved_and_played() {
    let registry = registry();
    let mut scene = templates::new_scene();
    let shapes = templates::SHAPE_NAMES.map(Template::Shape);
    let others = templates::OTHERS.map(|(_, template)| template);
    for (id, template) in (10..).zip(shapes.into_iter().chain(others)) {
        scene.insert(id, template.build(Vec3::X * id as f32));
    }
    let text = write_scene(&scene, &registry).unwrap();
    let again = Document::read(registry.clone(), &text).unwrap();
    assert!(*again.scene() == scene);
    let mut world = World::new();
    spawn_scene(&scene, &mut world, &registry).unwrap();
    let assets = Rc::new(Assets::new(ASSETS));
    let mut server = GameServer::new(world, registry, assets, &Project::default());
    for _ in 0..60 {
        server.simulate();
    }
}

struct Window<G: Game = Editor> {
    editor: G,
    world: World,
    context: egui::Context,
    folder: PathBuf,
    texts: Vec<(String, Rect)>,
    time: f64,
    modifiers: Modifiers,
}

impl Window {
    fn new(name: &str, scene: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("narcoleptic-editor-{name}-{}", std::process::id()));
        fs::create_dir_all(folder.join("scripts")).unwrap();
        for file in [
            "demo.scene.ron",
            "demo.glb",
            "props.glb",
            "player.glb",
            "scripts/door.luau",
            "scripts/coin.luau",
            "scripts/coin.client.luau",
            "scripts/player.client.luau",
        ] {
            fs::copy(Path::new(ASSETS).join(file), folder.join(file)).unwrap();
        }
        let editor = Editor::open(&folder.join(scene)).unwrap();
        Self::around(editor, folder)
    }

    fn selected(&self) -> String {
        let id = *self.editor.selected().last().expect("nothing is selected");
        self.editor.document().name(id)
    }

    fn on_screen(&self, name: &str) -> Pos2 {
        let id = find(self.editor.document(), name);
        let place = self.editor.document().place(id).unwrap();
        self.project(place.translation.into())
    }

    fn project(&self, point: Vec3) -> Pos2 {
        let camera = self.editor.camera().unwrap().camera();
        crate::view::View::new(camera, self.editor.view_rect())
            .project(point)
            .unwrap()
    }
}

impl<G: Game> Window<G> {
    fn around(editor: G, folder: PathBuf) -> Self {
        let mut window = Self {
            editor,
            world: World::new(),
            context: egui::Context::default(),
            folder,
            texts: Vec::new(),
            time: 0.0,
            modifiers: Modifiers::NONE,
        };
        for _ in 0..4 {
            window.frame(vec![]);
        }
        window
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 1.0 / 60.0;
        let dt = 1.0 / TICK_RATE as f32;
        self.editor
            .take_input(&mut self.world, dt, &Input::default());
        run_ticks(&mut self.editor, &mut self.world, 1);
        self.editor.update(&mut self.world, dt, 1.0);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let (editor, world) = (&mut self.editor, &mut self.world);
        let mut output = self.context.run_ui(input, |ui| editor.screen_ui(world, ui));
        output.textures_delta.clear();
        self.texts.clear();
        for shape in output.shapes {
            collect_texts(&shape.shape, shape.clip_rect, &mut self.texts);
        }
        self.editor.frame(&self.world, 1.0);
    }

    fn shows(&self, text: &str) -> bool {
        self.texts.iter().any(|(shown, _)| shown.contains(text))
    }

    fn place(&self, text: &str) -> Pos2 {
        let found = self.texts.iter().rev().find(|(shown, _)| shown == text);
        let shown: Vec<_> = self.texts.iter().map(|(text, _)| text).collect();
        found
            .unwrap_or_else(|| panic!("\"{text}\" isn't on the screen: {shown:?}"))
            .1
            .center()
    }

    fn button(&mut self, pos: Pos2, pressed: bool) {
        let modifiers = self.modifiers;
        self.frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        }]);
    }

    fn click_at(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.button(at, true);
        self.button(at, false);
        for _ in 0..30 {
            self.frame(vec![]);
        }
    }

    fn click(&mut self, text: &str) {
        self.click_at(self.place(text));
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.button(from, true);
        for i in 1..=10 {
            self.frame(vec![Event::PointerMoved(from.lerp(to, i as f32 / 10.0))]);
        }
        self.button(to, false);
        self.frame(vec![]);
    }

    fn press(&mut self, modifiers: Modifiers, key: Key) {
        self.modifiers = modifiers;
        self.frame(vec![Event::ModifiersChanged(modifiers)]);
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
        self.modifiers = Modifiers::NONE;
        self.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    }

    fn text(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.to_owned())]);
    }
}

impl<G: Game> Drop for Window<G> {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn collect_texts(shape: &Shape, clip: Rect, texts: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Text(text) => {
            let rect = text.visual_bounding_rect();
            if clip.contains(rect.center()) {
                texts.push((text.galley.text().to_owned(), rect));
            }
        }
        Shape::Vec(shapes) => shapes
            .iter()
            .for_each(|shape| collect_texts(shape, clip, texts)),
        _ => {}
    }
}

#[test]
fn a_level_can_be_built_and_played_without_editing_files() {
    let mut window = Window::new("build", "level.scene.ron");
    let file = window.folder.join("level.scene.ron");
    assert!(!file.exists() && window.shows("This is a new scene"));
    let count = window.editor.document().scene().len();

    window.click("Add");
    window.click("Falling crate");
    assert_eq!(window.selected(), "Crate");
    assert!(window.shows("Rigid body"));
    window.press(Modifiers::COMMAND, Key::D);
    assert_eq!(window.selected(), "Crate 2");
    assert_eq!(window.editor.document().scene().len(), count + 2);
    window.press(Modifiers::COMMAND, Key::Z);
    assert_eq!(window.editor.document().scene().len(), count + 1);
    assert_eq!(window.selected(), "Crate");

    let from = window.place("Ramp");
    let to = window.editor.view_rect().center() + vec2(120.0, 80.0);
    window.drag(from, to);
    assert_eq!(window.selected(), "Ramp");

    window.press(Modifiers::COMMAND, Key::S);
    assert!(window.shows("Saved level.scene.ron"));
    assert!(!window.editor.document().is_modified());
    let saved = fs::read_to_string(&file).unwrap();
    assert!(saved.contains("\"Crate\"") && saved.contains("\"Ramp\""));

    window.press(Modifiers::NONE, Key::F5);
    assert!(window.editor.is_playing() && window.shows("Playing"));
    for _ in 0..30 {
        window.frame(vec![]);
    }
    assert!(window.editor.mouse() == Mouse::Look, "there is a player");
    window.press(Modifiers::COMMAND, Key::D);
    window.click("⏹ Stop");
    assert!(!window.editor.is_playing());
    assert!(window.editor.document().write().unwrap() == saved);
    assert_eq!(window.world.len(), window.editor.document().scene().len());

    let assets = Rc::new(Assets::new(&window.folder));
    let server = GameServer::open(&file, assets, &Project::default()).unwrap();
    assert_eq!(server.world.len(), window.editor.document().scene().len());
}

#[test]
fn things_are_moved_with_the_mouse() {
    let mut window = Window::new("mouse", "demo.scene.ron");
    let ball = find(window.editor.document(), "Ball 11");
    let start = translation(window.editor.document(), ball);
    let at = window.on_screen("Ball 11");
    window.click_at(at);
    assert_eq!(window.selected(), "Ball 11");

    let arrow = at + (window.project(start + Vec3::X * 0.1) - at).normalized() * 70.0;
    window.drag(arrow, arrow + vec2(120.0, 0.0));
    let moved = translation(window.editor.document(), ball);
    assert!(moved.x > start.x + 0.5, "{moved}");
    assert_eq!((moved.y, moved.z), (start.y, start.z));
    assert_eq!(window.selected(), "Ball 11");
    window.press(Modifiers::COMMAND, Key::Z);
    assert_eq!(translation(window.editor.document(), ball), start);
    assert_eq!(window.editor.document().undo_name(), None);

    window.frame(vec![Event::PointerMoved(arrow)]);
    window.button(arrow, true);
    window.frame(vec![Event::PointerMoved(arrow + vec2(90.0, 0.0))]);
    assert_ne!(translation(window.editor.document(), ball), start);
    window.press(Modifiers::NONE, Key::Escape);
    window.button(arrow, false);
    assert_eq!(translation(window.editor.document(), ball), start);
    assert!(!window.editor.document().is_modified());

    let sky = window.editor.view_rect().center_top() + vec2(0.0, 30.0);
    window.click_at(sky);
    assert!(window.editor.selected().is_empty());
}

#[test]
fn objects_are_arranged_in_the_tree() {
    let mut window = Window::new("tree", "demo.scene.ron");
    let (from, to) = (window.place("Ball 01"), window.place("Ball 00"));
    window.drag(from, to);
    let document = window.editor.document();
    let parent = document.parent(find(document, "Ball 01"));
    assert_eq!(parent, Some(find(document, "Ball 00")));

    window.click("Ball 00");
    window.press(Modifiers::NONE, Key::F2);
    window.press(Modifiers::COMMAND, Key::A);
    window.text("Marble");
    window.press(Modifiers::NONE, Key::Enter);
    assert_eq!(window.selected(), "Marble");
    window.press(Modifiers::NONE, Key::Delete);
    let document = window.editor.document();
    let count = document.scene().len();
    assert!(
        !document
            .scene()
            .keys()
            .any(|&id| ["Marble", "Ball 01"].contains(&document.name(id).as_str()))
    );
    window.press(Modifiers::COMMAND, Key::Z);
    assert_eq!(window.editor.document().scene().len(), count + 2);
    assert_eq!(window.selected(), "Marble");
    for _ in 0..3 {
        window.press(Modifiers::COMMAND, Key::Z);
    }
    assert!(!window.editor.document().is_modified());
    window.click("Ball 00");
    window.press(Modifiers::COMMAND, Key::Z);
    assert_eq!(window.selected(), "Ball 00");
}

#[test]
fn typing_does_not_trigger_shortcuts() {
    let mut window = Window::new("typing", "demo.scene.ron");
    window.click("Ball 00");
    let count = window.editor.document().scene().len();
    window.click("Search");
    window.text("coin");
    window.press(Modifiers::NONE, Key::Delete);
    assert_eq!(window.editor.document().scene().len(), count);
    assert!(window.shows("Coin 1") && !window.shows("Ball 01"));
}

#[test]
fn work_is_not_lost_by_accident() {
    let mut window = Window::new("unsaved", "demo.scene.ron");
    let file = window.folder.join("demo.scene.ron");
    assert!(window.editor.may_close());
    window.click("Ball 00");
    window.press(Modifiers::NONE, Key::Delete);
    assert!(
        window
            .editor
            .title()
            .unwrap()
            .starts_with("demo.scene.ron*")
    );
    assert!(!window.editor.may_close());
    window.frame(vec![]);
    window.frame(vec![]);
    assert!(window.shows("Save your changes?"));
    window.click("Cancel");
    assert!(!window.editor.wants_to_close() && !window.shows("Save your changes?"));

    let mut changed = fs::read_to_string(&file).unwrap();
    changed.push('\n');
    fs::write(&file, &changed).unwrap();
    window.press(Modifiers::COMMAND, Key::S);
    window.frame(vec![]);
    assert!(window.shows("Another program changed this file"));
    assert!(fs::read_to_string(&file).unwrap() == changed);
    window.click("Replace");
    assert!(fs::read_to_string(&file).unwrap() != changed);
    assert!(!window.editor.document().is_modified());

    window.press(Modifiers::COMMAND, Key::N);
    assert_eq!(window.world.len(), window.editor.document().scene().len());
    window.press(Modifiers::COMMAND, Key::S);
    window.frame(vec![]);
    window.text("second");
    window.click("Save");
    assert!(window.folder.join("second.scene.ron").exists());

    window.press(Modifiers::NONE, Key::F5);
    assert!(window.editor.is_playing());
    window.editor.crash();
    window.frame(vec![]);
    assert!(!window.editor.is_playing() && window.shows("The game crashed"));
    assert!(window.editor.may_close());
}

#[test]
fn broken_scenes_are_not_opened() {
    let mut window = Window::new("broken", "demo.scene.ron");
    let before = window.editor.document().write().unwrap();
    fs::write(window.folder.join("broken.scene.ron"), "(version: 1").unwrap();
    window.press(Modifiers::COMMAND, Key::O);
    window.frame(vec![]);
    window.click("broken.scene.ron");
    assert!(window.shows("could not open"));
    assert!(window.editor.document().write().unwrap() == before);
    for wrong in ["models.glb", "notes.txt", ""] {
        assert!(Editor::open(&window.folder.join(wrong)).is_err());
    }
}

#[test]
fn all_symbols_can_be_shown() {
    let context = egui::Context::default();
    let mut output = context.run_ui(RawInput::default(), |_| {});
    output.textures_delta.clear();
    let font = egui::FontId::proportional(14.0);
    let used = SYMBOLS.iter().map(|(_, symbol)| *symbol);
    for symbol in used.chain(["▶", "⏹", "✖", "➕", "⚠", "⏵", "⏷", "×", "✔", "…", "²"])
    {
        let shown = context.fonts_mut(|fonts| fonts.has_glyphs(&font, symbol));
        assert!(shown, "{symbol}");
    }
}

fn temporary(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("narcoleptic-{name}-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn endings(pack: &Pack) -> String {
    let endings = Part::ALL.map(|part| pack.language(part).ending());
    endings.join("-")
}

fn starts_run(pack: impl Into<Pack>) {
    let pack = pack.into();
    let folder = temporary(&format!("starts-{}", endings(&pack)));
    for (start, name, _) in Start::ALL {
        let choices = Choices {
            folder: folder.join(name),
            name: name.into(),
            start,
            pack: pack.clone(),
            view: CameraView::FirstPerson,
            players: 3,
            gravity: 5.0,
        };
        create(&choices).unwrap();
        assert!(create(&choices).is_err(), "it would replace a project");
        let opened = Opened::open(&choices.folder).unwrap();
        assert_eq!(opened.project.name, name);
        assert_eq!(opened.project.pack(), pack);
        assert_eq!((opened.project.players, opened.project.gravity), (3, 5.0));
        let text = fs::read_to_string(&opened.scene).unwrap();
        let document = Document::read(registry(), &text).unwrap();
        assert!(document.write().unwrap() == text, "{name}");

        let assets = Rc::new(Assets::new(&opened.folder));
        let files = assets.files().unwrap();
        for used in text.split('"').filter(|part| part.starts_with("scripts/")) {
            assert!(pack.languages().contains(&Language::of(used).unwrap()));
            assert!(files.iter().any(|file| file == used), "{used}");
        }
        let sounds = &opened.project.sounds;
        for sound in [&sounds.step, &sounds.jump, &sounds.land, &sounds.impact] {
            assert!(files.contains(sound), "{sound}");
        }
        server::build_scripts(&opened.folder).unwrap();
        let server = GameServer::open(&opened.scene, assets.clone(), &opened.project).unwrap();
        let controls = player::load_controls(&assets).unwrap();
        let mut game = player::play_alone(
            server,
            Solo {
                assets,
                project: opened.project.clone(),
                registry: registry(),
                controls,
                camera: None,
                saves: Some(folder.join("saves")),
                line: Line::default(),
            },
        );
        let mut world = World::new();
        game.enter(&mut world);
        run_ticks(&mut game, &mut world, 240);
        assert_eq!(game.script_problem(), None, "{name}");
        let expected = match start {
            Start::Empty => Mouse::Drag,
            Start::Adventure => Mouse::Pointer,
            _ => Mouse::Look,
        };
        assert_eq!(game.mouse(), expected);
    }
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn every_start_runs_in_luau() {
    starts_run(Language::Luau);
}

#[test]
fn every_start_runs_in_python() {
    starts_run(Language::Python);
}

#[test]
fn every_start_runs_in_javascript() {
    starts_run(Language::JavaScript);
}

#[test]
fn every_start_runs_in_typescript() {
    starts_run(Language::TypeScript);
}

#[test]
fn every_start_runs_in_rust() {
    starts_run(Language::Rust);
}

#[test]
fn every_start_runs_in_cpp() {
    starts_run(Language::Cpp);
}

#[test]
fn language_packs_can_be_chosen_and_changed() {
    let folder = temporary("packs");
    let shell = Shell::new(folder.join("editor.ron"), folder.join("projects"));
    let mut window = Window::around(shell, folder.clone());
    window.click("➕ New project");
    window.click("Adventure");
    window.click("Rust + Luau");
    assert!(window.shows("Luau for rules and menus, Rust for movement and enemies."));
    window.click("Rust + Python");
    window.click("Your own mix");
    for name in ["Rules", "Movement", "Enemies", "Menus"] {
        assert!(window.shows(name), "{name}");
    }
    window.click("C++ + Luau");
    assert!(!window.shows("Movement"));
    window.click("Create");
    let project = folder.join("projects/My game");
    let scripts = project.join("scripts");
    for file in [
        "hero.luau",
        "hero.client.luau",
        "hero.move.cpp",
        "enemy.cpp",
    ] {
        assert!(scripts.join(file).exists(), "{file}");
    }
    assert!(!scripts.join("hero.move.luau").exists());
    let opened = Opened::open(&project).unwrap();
    let pack = Pack::pair(Language::Cpp, Language::Luau);
    assert_eq!(opened.project.pack(), pack);

    window.frame(vec![]);
    window.click("Project");
    window.click("Settings…");
    assert!(window.shows("Enemies") && window.shows("C++"));
    window.click("Cancel");
    for _ in 0..600 {
        window.frame(vec![]);
        if !window.shows("Building the scripts") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[test]
fn a_project_can_be_created_changed_and_closed() {
    let folder = temporary("shell");
    let shell = || Shell::new(folder.join("editor.ron"), folder.join("projects"));
    let mut window = Window::around(shell(), folder.clone());
    assert!(window.shows("Projects you open appear here"));
    window.click("➕ New project");
    window.click("My game");
    window.press(Modifiers::COMMAND, Key::A);
    window.text("Coin: hunt");
    window.click("Small game");
    window.click("Python");
    window.click("Moon");
    window.click("Create");
    let project = folder.join("projects/Coin_ hunt");
    let text = fs::read_to_string(project.join("project.ron")).unwrap();
    assert!(text.contains("Coin: hunt") && text.contains("gravity: 1.62"));
    assert!(text.contains("language: Python") && project.join("scripts/coin.py").exists());
    assert!(project.join(".narcoleptic/python/narcoleptic.pyi").exists());
    window.frame(vec![]);
    assert_eq!(
        window.world.len(),
        window.editor.editor().unwrap().document().scene().len()
    );
    assert_eq!(
        window.editor.title().unwrap(),
        "main.scene.ron - Coin: hunt"
    );

    window.press(Modifiers::NONE, Key::F5);
    for _ in 0..30 {
        window.frame(vec![]);
    }
    assert!(window.shows("Coins: 0, 8 left"), "{:?}", window.texts);
    window.press(Modifiers::NONE, Key::F5);

    window.click("Project");
    window.click("Settings…");
    window.click("Coin: hunt");
    window.press(Modifiers::COMMAND, Key::A);
    window.text("Treasure");
    window.press(Modifiers::NONE, Key::F5);
    assert!(!window.editor.editor().unwrap().is_playing());
    window.click("Controls");
    assert!(window.shows("Space ✖") && window.shows("W"));
    window.click("Space ✖");
    window.click("Save");
    let opened = Opened::open(&project).unwrap();
    assert_eq!(opened.project.name, "Treasure");
    let controls = player::load_controls(&Assets::new(&project)).unwrap();
    assert_eq!(controls.buttons["jump"].len(), 1);
    assert!(window.editor.title().unwrap().ends_with("Treasure"));

    window.click("Project");
    window.click("Close the project");
    window.frame(vec![]);
    assert!(window.editor.editor().is_none() && window.shows("Treasure"));
    assert_eq!(window.world.len(), 0);
    let mut again = Window::around(shell(), folder.join("unused"));
    again.click("Treasure");
    assert!(again.editor.editor().is_some());
    assert_eq!(again.editor.settings().recent.len(), 1);
}

#[test]
fn scripts_are_created_where_they_are_needed() {
    let mut window = Window::new("scripts", "demo.scene.ron");
    window.click("Ball 00");
    window.click("➕ Add component");
    window.click("Scripts");
    window.click("➕ Add script");
    window.click("New script…");
    window.text("door");
    window.frame(vec![]);
    window.frame(vec![]);
    assert!(window.shows("scripts/door.luau already exists"));
    window.press(Modifiers::NONE, Key::Enter);
    assert!(window.shows("New script"));
    window.click("Client: what one player sees");
    window.click("Create");
    let file = "scripts/door.client.luau";
    assert!(window.folder.join(file).exists() && window.shows(file));
    let document = window.editor.document();
    let scripts = document.component(find(document, "Ball 00"), "Scripts");
    let expected = Value::List(vec![Value::String(file.into())]);
    assert_eq!(scripts, Some(&expected));

    window.press(Modifiers::NONE, Key::F5);
    for _ in 0..30 {
        window.frame(vec![]);
    }
    assert!(window.editor.is_playing() && !window.shows("⚠"));
}

#[test]
fn keys_are_chosen_by_pressing_them() {
    use narcoleptic_runtime::{ButtonSource, Controls, KeyCode, StickSource};
    let mut controls = Controls::parse(player::DEFAULT_CONTROLS).unwrap();
    let mut form = crate::forms::SettingsForm::new(Project::default(), controls.clone());
    form.wait_for_button("jump");
    form.take_source(ButtonSource::Key(KeyCode::F1));
    form.take_source(ButtonSource::Key(KeyCode::KeyJ));
    form.take_source(ButtonSource::Key(KeyCode::KeyK));
    let jump = controls.buttons.get_mut("jump").unwrap();
    jump.push(ButtonSource::Key(KeyCode::KeyJ));
    assert_eq!(form.controls.buttons, controls.buttons);
    form.wait_for_button("jump");
    form.take_source(ButtonSource::Key(KeyCode::Escape));
    form.take_source(ButtonSource::Key(KeyCode::KeyK));
    assert_eq!(form.controls.buttons, controls.buttons);
    form.wait_for_stick("move", 0, 1);
    form.take_source(ButtonSource::Key(KeyCode::KeyQ));
    let StickSource::Keys { up, left, .. } = form.controls.sticks["move"][0] else {
        panic!("there are no keys");
    };
    assert_eq!((up, left), (KeyCode::KeyW, KeyCode::KeyQ));
}

#[test]
fn changed_models_are_reloaded_while_editing() {
    let mut window = Window::new("reload", "demo.scene.ron");
    let before = window.editor.assets().generation();
    let player = window.folder.join("player.glb");
    fs::copy(player, window.folder.join("props.glb")).unwrap();
    let start = std::time::Instant::now();
    while !window.shows("Reloaded props.glb") {
        assert!(start.elapsed().as_secs() < 20, "the model wasn't reloaded");
        std::thread::sleep(std::time::Duration::from_millis(50));
        window.frame(vec![]);
    }
    assert!(window.editor.assets().generation() > before);
    let model = window.editor.assets().model("props.glb").unwrap();
    assert!(model.meshes.iter().all(|mesh| mesh.name != "Coin"));
}

#[test]
fn coins_in_the_small_game_can_be_collected() {
    let folder = temporary("coins");
    let choices = Choices {
        folder: folder.join("game"),
        name: "Coins".into(),
        start: Start::Coins,
        pack: Language::Luau.into(),
        view: CameraView::FirstPerson,
        players: 1,
        gravity: 9.81,
    };
    create(&choices).unwrap();
    let scene = choices.folder.join("main.scene.ron");
    let text = fs::read_to_string(&scene).unwrap();
    let coins = [
        "(-4.0, 0.8, 9.0)",
        "(4.0, 0.8, 9.0)",
        "(-10.0, 0.8, -2.0)",
        "(-1.8, 2.8, 1.5)",
        "(1.8, 2.8, -1.5)",
        "(9.0, 5.6, 0.0)",
        "(-1.2, 5.8, -14.0)",
        "(1.2, 5.8, -14.0)",
    ];
    for (moved, expected) in [(1, "Coins: 1, 7 left"), (8, "All done! You found 8 coins")] {
        let mut text = text.clone();
        for place in &coins[..moved] {
            assert_eq!(text.matches(place).count(), 1, "{place}");
            text = text.replace(place, "(0.0, 0.8, 14.0)");
        }
        fs::write(&scene, text).unwrap();
        let editor = Editor::open(&choices.folder).unwrap();
        let mut window = Window::around(editor, folder.join("unused"));
        window.press(Modifiers::NONE, Key::F5);
        for _ in 0..60 {
            window.frame(vec![]);
        }
        assert!(window.shows(expected), "{:?}", window.texts);
    }
    fs::remove_dir_all(&folder).unwrap();
}

fn ahead_of(input: &Input) -> bool {
    input.key(KeyCode::KeyW)
}

struct Bot {
    game: player::Sandbox,
    world: World,
    input: Input,
    context: egui::Context,
    path: Vec<Vec3>,
    worst: f32,
    worst_alone: f32,
    ticks: u32,
    fighting: u32,
}

impl Bot {
    fn named(&self, name: &str) -> Vec<Vec3> {
        let mut found = Vec::new();
        self.world
            .each::<(&narcoleptic_scene::Name, &Transform)>(|_, (other, place)| {
                if other.0 == name {
                    found.push(place.translation);
                }
            });
        found
    }

    fn hero(&self) -> Option<Vec3> {
        let place = self.world.get::<Transform>(self.game.player()?)?;
        Some(place.translation)
    }

    fn data(&self, name: &str) -> f64 {
        let data = self
            .game
            .player()
            .and_then(|player| self.world.get::<narcoleptic_scene::Data>(player));
        match data.as_ref().and_then(|data| data.0.get(name)) {
            Some(narcoleptic_scene::Datum::Number(number)) => *number,
            _ => 0.0,
        }
    }

    fn step(&mut self) {
        self.ticks += 1;
        let dt = 1.0 / TICK_RATE as f32;
        self.game.take_input(&mut self.world, dt, &self.input);
        self.input.end_frame();
        run_ticks(&mut self.game, &mut self.world, 1);
        self.game.update(&mut self.world, dt, 1.0);
        let (game, world) = (&mut self.game, &mut self.world);
        let mut output = self
            .context
            .run_ui(RawInput::default(), |ui| game.screen_ui(world, ui));
        output.textures_delta.clear();
        assert_eq!(self.game.script_problem(), None);
        if let Some(hero) = self.hero() {
            let correction = self.game.stats().correction;
            self.worst = self.worst.max(correction);
            let guards = self.named("Guard");
            if guards.iter().all(|guard| guard.distance(hero) > 4.0) {
                self.worst_alone = self.worst_alone.max(correction);
            }
        }
    }

    fn tap(&mut self, key: KeyCode) {
        self.input.set_key(key, true);
        self.step();
        self.input.set_key(key, false);
        self.step();
    }

    fn look_at(&mut self, target: Vec3) -> f32 {
        let view = self.game.shown();
        let wanted = (target - view.position).normalize();
        let now = view.rotation * Vec3::NEG_Z;
        let (yaw, pitch) = narcoleptic_physics::angles(wanted).unwrap();
        let (old_yaw, old_pitch) = narcoleptic_physics::angles(now).unwrap();
        let turn = (yaw - old_yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        let motion = glam::Vec2::new(-turn, -(pitch - old_pitch)) / 0.0022;
        self.input.add_motion(motion.clamp_length_max(150.0));
        wanted.angle_between(now)
    }

    fn fight(&mut self) -> bool {
        let Some(hero) = self.hero() else {
            return false;
        };
        let guards = self.named("Guard");
        let near = guards
            .into_iter()
            .min_by(|a, b| a.distance(hero).total_cmp(&b.distance(hero)));
        let near = near.filter(|guard| guard.distance(hero) < 12.0);
        self.fighting = if near.is_some() { self.fighting + 1 } else { 0 };
        let near = near.filter(|_| self.fighting % 240 < 150);
        let fights = near.is_some();
        let aimed = near.is_some_and(|guard| self.look_at(guard + Vec3::Y * 1.2) < 0.03);
        self.input.set_mouse_button(MouseButton::Left, aimed);
        fights
    }

    fn walk_the_path(&mut self) {
        let mut still = 0;
        let mut last = Vec3::ZERO;
        let path = std::mem::take(&mut self.path);
        let mut next = 0;
        while let Some(&goal) = path.get(next) {
            assert!(
                self.ticks < 15_000,
                "stuck at {:?} before {goal}",
                self.hero()
            );
            let Some(hero) = self.hero() else {
                self.step();
                continue;
            };
            if self.data("health") < 45.0 && self.data("potions") > 0.0 {
                self.input.set_mouse_button(MouseButton::Left, false);
                self.tap(KeyCode::KeyB);
                self.tap(KeyCode::Enter);
                for _ in 0..15 {
                    self.step();
                }
            }
            if hero.y < -1.0 {
                next = 0;
            }
            let fights = self.fight();
            let arrived = (goal - hero).with_y(0.0).length() < 0.8;
            if arrived && !fights {
                next += 1;
            }
            if !fights && !arrived {
                let ahead = self.look_at(goal + Vec3::Y * 1.5);
                self.input.set_key(KeyCode::KeyW, ahead < 0.4);
            } else {
                self.input.set_key(KeyCode::KeyW, false);
            }
            still = if fights || hero.distance(last) > 0.03 {
                0
            } else {
                still + 1
            };
            last = hero;
            let climbs = !fights && goal.y > hero.y + 0.5 && ahead_of(&self.input);
            let jumps = (climbs || still > 10) && self.ticks.is_multiple_of(18);
            self.input.set_key(KeyCode::Space, jumps);
            self.step();
        }
        self.input.set_key(KeyCode::KeyW, false);
    }

    fn use_the_gate(&mut self) {
        let before = self.game.scene().to_owned();
        for i in 0..240 {
            if self.game.scene() != before {
                break;
            }
            let gate = self.named("Gate")[0];
            self.look_at(gate);
            self.input.set_key(KeyCode::KeyE, i % 60 == 40);
            self.step();
        }
        self.input.set_key(KeyCode::KeyE, false);
        assert_ne!(self.game.scene(), before, "{:?}", self.hero());
    }
}

fn adventure_can_be_won(pack: impl Into<Pack>) {
    let pack = pack.into();
    let folder = temporary(&format!("adventure-{}", endings(&pack)));
    let choices = Choices {
        folder: folder.join("game"),
        name: "Adventure".into(),
        start: Start::Adventure,
        pack,
        view: CameraView::FirstPerson,
        players: 4,
        gravity: 9.81,
    };
    create(&choices).unwrap();
    let opened = Opened::open(&choices.folder).unwrap();
    server::build_scripts(&opened.folder).unwrap();
    let play = || {
        let assets = Rc::new(Assets::new(&opened.folder));
        let server = GameServer::open(&opened.scene, assets.clone(), &opened.project).unwrap();
        let solo = Solo {
            controls: player::load_controls(&assets).unwrap(),
            assets,
            project: opened.project.clone(),
            registry: registry(),
            camera: Some([0.0, 30.0, 0.0, 0.0, 0.0]),
            saves: Some(folder.join("saves")),
            line: Line {
                lag: 100.0,
                loss: 1.0,
            },
        };
        let mut bot = Bot {
            game: player::play_alone(server, solo),
            world: World::new(),
            input: Input::default(),
            context: egui::Context::default(),
            path: Vec::new(),
            worst: 0.0,
            worst_alone: 0.0,
            ticks: 0,
            fighting: 0,
        };
        bot.game.count_time_in_ticks();
        bot.game.enter(&mut bot.world);
        for _ in 0..60 {
            bot.step();
        }
        bot
    };
    let start = |bot: &mut Bot| {
        assert_eq!(bot.game.scene(), "main.scene.ron");
        assert_eq!(bot.game.mouse(), Mouse::Pointer);
        bot.tap(KeyCode::Enter);
        for _ in 0..90 {
            bot.step();
        }
        assert_eq!(bot.game.mouse(), Mouse::Look);
        bot.input.set_mouse_captured(true);
        bot.worst = 0.0;
        bot.worst_alone = 0.0;
    };

    let mut bot = play();
    start(&mut bot);
    assert_eq!(bot.game.scene(), "island.scene.ron");
    assert_eq!(bot.named("Guard").len(), 3);
    let behind = bot.game.shown().position.distance(bot.hero().unwrap());
    assert!(
        (3.0..5.0).contains(&behind),
        "the camera is {behind} m away"
    );
    assert_eq!(bot.data("health"), 100.0, "nobody attacks at once");

    bot.tap(KeyCode::Escape);
    assert_eq!(bot.game.mouse(), Mouse::Pointer, "the game is paused");
    bot.tap(KeyCode::Escape);
    assert_eq!(bot.game.mouse(), Mouse::Look);

    let at = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    bot.path = vec![
        at(0.0, 0.0, 11.0),
        at(7.0, 0.0, 11.0),
        at(-5.6, 0.0, 6.0),
        at(-4.0, 0.0, 2.0),
        at(-4.0, 1.4, -2.5),
        at(-4.0, 2.8, -7.5),
        at(0.0, 2.8, -9.0),
        at(-8.5, 2.8, -12.0),
        at(-8.5, 2.8, -16.5),
        at(8.0, 2.8, -15.0),
        at(0.0, 2.8, -16.2),
    ];
    bot.walk_the_path();
    assert_eq!(bot.named("Guard").len(), 0);
    let coins = bot.data("coins");
    assert!(coins >= 2.0, "{coins} coins");
    assert!(
        bot.worst_alone < 0.005,
        "the own movement was predicted {} m wrong",
        bot.worst_alone
    );
    assert!(bot.worst < 0.3, "{} m when pushed by others", bot.worst);
    bot.use_the_gate();
    for _ in 0..60 {
        bot.step();
    }
    assert_eq!(bot.game.scene(), "temple.scene.ron");
    assert_eq!(bot.data("coins"), coins, "coins are kept");
    drop(bot);

    let mut bot = play();
    start(&mut bot);
    assert_eq!(
        bot.game.scene(),
        "temple.scene.ron",
        "it goes on from the save"
    );
    assert_eq!(bot.data("coins"), coins);
    bot.path = vec![
        at(0.0, 0.0, 9.0),
        at(0.0, 0.0, 4.0),
        at(12.0, 0.0, 2.0),
        at(12.0, 0.0, -3.0),
        at(11.5, 0.0, -9.0),
        at(8.0, 0.0, -12.0),
        at(0.0, 0.0, -11.0),
        at(-7.0, 0.0, -17.0),
        at(0.0, 0.0, -18.2),
    ];
    bot.walk_the_path();
    assert_eq!(bot.named("Guard").len(), 0);
    bot.use_the_gate();
    for _ in 0..60 {
        bot.step();
    }
    assert_eq!(bot.game.scene(), "main.scene.ron");
    assert!(bot.game.player().is_none());
    let panels = format!("{:?}", bot.game.panels()["title"].element);
    assert!(panels.contains("You made it, with"), "{panels}");
    assert!(!panels.contains("Continue"), "the save is used up");
    drop(bot);
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_adventure_can_be_won_with_lag_in_luau() {
    adventure_can_be_won(Language::Luau);
}

#[test]
fn the_adventure_can_be_won_with_lag_in_python() {
    adventure_can_be_won(Language::Python);
}

#[test]
fn the_adventure_can_be_won_with_lag_in_javascript() {
    adventure_can_be_won(Language::JavaScript);
}

#[test]
fn the_adventure_can_be_won_with_lag_in_typescript() {
    adventure_can_be_won(Language::TypeScript);
}

#[test]
fn the_adventure_can_be_won_with_lag_in_rust() {
    adventure_can_be_won(Language::Rust);
}

#[test]
fn the_adventure_can_be_won_with_lag_in_cpp() {
    adventure_can_be_won(Language::Cpp);
}

#[test]
fn the_adventure_can_be_won_in_rust_and_luau() {
    adventure_can_be_won(Pack::pair(Language::Rust, Language::Luau));
}

#[test]
fn the_adventure_can_be_won_in_cpp_and_luau() {
    adventure_can_be_won(Pack::pair(Language::Cpp, Language::Luau));
}

#[test]
fn the_adventure_can_be_won_in_four_languages() {
    let mut pack = Pack::pair(Language::Rust, Language::Python);
    pack.set(Part::Movement, Language::Cpp);
    pack.set(Part::Menus, Language::TypeScript);
    adventure_can_be_won(pack);
}

fn wait_for<G: Game>(window: &mut Window<G>, text: &str) {
    let start = std::time::Instant::now();
    while !window.shows(text) {
        assert!(start.elapsed().as_secs() < 60, "{:?}", window.texts);
        std::thread::sleep(std::time::Duration::from_millis(30));
        window.frame(vec![]);
    }
}

#[test]
fn compiled_scripts_are_built_when_playing_and_mix_with_others() {
    let folder = temporary("mixed");
    let mut pack = Pack::from(Language::Rust);
    pack.set(Part::Enemies, Language::Cpp);
    pack.set(Part::Menus, Language::Python);
    let choices = Choices {
        folder: folder.join("game"),
        name: "Mixed".into(),
        start: Start::Coins,
        pack,
        view: CameraView::FirstPerson,
        players: 1,
        gravity: 9.81,
    };
    create(&choices).unwrap();
    let game = &choices.folder;
    let scene = game.join("main.scene.ron");
    let text = fs::read_to_string(&scene).unwrap();
    assert!(text.contains("score.client.py") && text.contains("platform.cpp"));
    let text = text.replace("(-4.0, 0.8, 9.0)", "(0.0, 0.8, 14.0)");
    fs::write(&scene, text).unwrap();
    let coin = game.join("scripts/coin.rs");
    let good = fs::read_to_string(&coin).unwrap();
    fs::write(&coin, good.replace("me.destroy()", "me.destry()")).unwrap();

    let mut window = Window::around(Editor::open(game).unwrap(), folder.join("unused"));
    window.press(Modifiers::NONE, Key::F5);
    wait_for(&mut window, "⚠ scripts/coin.rs:");
    assert!(!window.editor.is_playing());
    fs::write(&coin, &good).unwrap();
    window.press(Modifiers::NONE, Key::F5);
    wait_for(&mut window, "Coins: 1, 7 left");
    assert!(window.editor.is_playing() && !window.shows("⚠"));

    let more = good.replace("+ 1.0", "+ 5.0");
    fs::write(&coin, good.replace("+ 1.0", "+ wrong")).unwrap();
    wait_for(&mut window, "⚠ scripts/coin.rs:");
    assert!(window.editor.is_playing());
    fs::write(&coin, more).unwrap();
    let start = std::time::Instant::now();
    while window.shows("⚠") {
        assert!(start.elapsed().as_secs() < 60);
        std::thread::sleep(std::time::Duration::from_millis(30));
        window.frame(vec![]);
    }
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_own_character_answers_at_once_and_moves_smoothly() {
    const FRAMES: u32 = 3;
    let folder = temporary("smooth");
    for (name, start, view) in [
        ("inside", Start::Basic, CameraView::FirstPerson),
        ("behind", Start::Basic, CameraView::ThirdPerson),
        ("above", Start::Coins, CameraView::TopDown),
    ] {
        let choices = Choices {
            folder: folder.join(name),
            name: name.into(),
            start,
            pack: Pack::default(),
            view,
            players: 1,
            gravity: 9.81,
        };
        create(&choices).unwrap();
        let opened = Opened::open(&choices.folder).unwrap();
        let assets = Rc::new(Assets::new(&opened.folder));
        let server = GameServer::open(&opened.scene, assets.clone(), &opened.project).unwrap();
        let mut game = player::play_alone(
            server,
            Solo {
                controls: player::load_controls(&assets).unwrap(),
                assets,
                project: opened.project.clone(),
                registry: registry(),
                camera: None,
                saves: None,
                line: Line::default(),
            },
        );
        let mut world = World::new();
        game.enter(&mut world);
        run_ticks(&mut game, &mut world, 60);
        let dt = 1.0 / (TICK_RATE * FRAMES) as f32;
        let mut frame = |number: u32, keys: &[KeyCode]| {
            let mut input = Input::default();
            for &key in keys {
                input.set_key(key, true);
            }
            game.take_input(&mut world, dt, &input);
            let part = number % FRAMES;
            if part == 0 {
                run_ticks(&mut game, &mut world, 1);
            }
            game.update(&mut world, dt, part as f32 / FRAMES as f32);
            let hero = game.player().unwrap();
            let place = world
                .get::<narcoleptic_scene::GlobalTransform>(hero)
                .unwrap()
                .at(part as f32 / FRAMES as f32);
            (game.shown().position, Vec3::from(place.translation))
        };

        let (camera, hero) = frame(0, &[]);
        let (moved_camera, moved_hero) = frame(1, &[KeyCode::KeyS]);
        assert!(moved_camera.distance(camera) > 1e-3, "{name}");
        assert!(moved_hero.distance(hero) > 1e-3, "{name}");

        let mut last = moved_camera;
        let mut steps = Vec::new();
        for number in 2..FRAMES * 40 {
            let (camera, _) = frame(number, &[KeyCode::KeyS]);
            steps.push(camera.distance(last));
            last = camera;
        }
        let steady = &steps[steps.len() / 2..];
        let least = steady.iter().copied().fold(f32::MAX, f32::min);
        let most = steady.iter().copied().fold(0.0, f32::max);
        assert!(least > 0.0 && most - least < 1e-3, "{name}: {least} {most}");

        let mut heights = Vec::new();
        for number in FRAMES * 40..FRAMES * 100 {
            let jumps = [KeyCode::Space];
            let keys: &[KeyCode] = if number < FRAMES * 42 { &jumps } else { &[] };
            heights.push(frame(number, keys).0.y);
        }
        let speeds: Vec<f32> = heights.windows(2).map(|pair| pair[1] - pair[0]).collect();
        let highest = heights.iter().copied().fold(f32::MIN, f32::max);
        assert!(highest > heights[0] + 0.5, "{name}");
        let bumps = speeds
            .windows(2)
            .filter(|pair| (pair[1] - pair[0]).abs() > 0.01)
            .count();
        assert!(bumps <= 4, "{name}: {bumps} bumps in {speeds:?}");
    }
    fs::remove_dir_all(&folder).unwrap();
}
