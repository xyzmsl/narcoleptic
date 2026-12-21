use std::{
    fs,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc::{Receiver, TryRecvError, channel},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use egui_dock::{DockArea, DockState, NodeIndex, TabViewer};
use glam::Vec3;
use narcoleptic_assets::{Assets, SHAPES};
use narcoleptic_ecs::{Registry, Value, World};
use narcoleptic_project::{Opened, PROJECT_FILE, Project, write_whole};
use narcoleptic_runtime::{
    Area, Controls, FlyCamera, Frame, Game, Input, Mouse,
    egui::{
        self, Color32, Key, KeyboardShortcut, Modifiers, Rect, Ui,
        containers::menu::{MenuButton, MenuConfig},
    },
};
use narcoleptic_scene::{save_scene_text, scene_of, spawn_model, spawn_scene};
use narcoleptic_script::{Builder, Language, Part, Side};
use player::{DEFAULT_CONTROLS, Line, Sandbox, Solo, load_controls, play_alone, starting_camera};
use server::{GameServer, registry, saves_folder};

use crate::{
    document::{Document, Id},
    files::{FileAction, Files, Item, scene_file, script_file},
    forms::{Answer, ERROR, ExportAnswer, ExportForm, SettingsForm, choose_language},
    gizmo::Mode,
    guests::{Guests, LAGS, MOST_GUESTS, PlayOptions},
    inspector::{Ask, Inspector},
    launch,
    pick::{Meshes, corners},
    projects::refresh_types,
    stage::Stage,
    starts::starting_script,
    templates::{self, OTHERS, SHAPE_NAMES, Template},
    tree::{Tree, TreeAction},
    viewport::{Scene, ViewAction, Viewport},
};

const CONTROLS_FILE: &str = "controls.ron";
const MESSAGE_TIME: Duration = Duration::from_secs(8);
const PLAYING: Color32 = Color32::from_rgb(90, 200, 120);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Tab {
    Objects,
    View,
    Properties,
    Files,
}

#[derive(Debug, Clone, PartialEq)]
enum Next {
    New,
    Open(String),
    Projects,
    Close,
}

#[derive(Debug, Clone, PartialEq)]
enum Dialog {
    Open,
    SaveAs {
        name: String,
        then: Option<Next>,
    },
    Unsaved(Next),
    Overwrite {
        file: String,
        then: Option<Next>,
    },
    NewScript {
        name: String,
        side: Side,
        language: Language,
        onto: Option<Id>,
    },
    Keys,
}

struct Message {
    text: String,
    problem: bool,
    since: Instant,
}

struct Playing {
    over: bool,
    game: Box<Sandbox>,
    stopped_world: World,
    _guests: Guests,
}

struct Building {
    result: Receiver<Result<(), String>>,
    state: String,
    then_play: bool,
}

pub struct Editor {
    assets: Rc<Assets>,
    folder: PathBuf,
    project: Project,
    pub code_editor: String,
    settings: Option<SettingsForm>,
    export: Option<ExportForm>,
    generation: u64,
    registry: Registry,
    file: Option<String>,
    on_disk: Option<String>,
    document: Document,
    stage: Stage,
    meshes: Meshes,
    files: Files,
    names: (Option<u64>, Vec<(Id, String)>),
    selected: Vec<Id>,
    tree: Tree,
    viewport: Viewport,
    dock: Option<DockState<Tab>>,
    camera: Option<FlyCamera>,
    controls: Controls,
    looking: bool,
    playing: Option<Playing>,
    builder: Option<Builder>,
    building: Option<Building>,
    failed: String,
    pub play_options: PlayOptions,
    dialog: Option<Dialog>,
    message: Option<Message>,
    closing: bool,
    to_projects: bool,
    pixels_per_point: f32,
}

impl Editor {
    pub fn open(path: &Path) -> Result<Self> {
        let Opened {
            folder,
            project,
            scene,
        } = Opened::open(path)?;
        let name = scene.file_name().unwrap_or_default().to_string_lossy();
        if !name.ends_with(".scene.ron") {
            bail!(
                "{} is not a .scene.ron file. Open or create a project, put your models \
                 in its folder, and drag them in from there",
                scene.display()
            );
        }
        let assets = Rc::new(Assets::new(&folder));
        let registry = registry();
        let is_project = folder.join(PROJECT_FILE).exists();
        let builder = is_project.then(|| Builder::new(&folder, &registry));
        let mut editor = Self {
            files: Files::new(assets.clone()),
            document: Document::new(registry.clone(), templates::new_scene()),
            controls: Controls::parse(DEFAULT_CONTROLS)?,
            generation: assets.generation(),
            assets,
            folder,
            project,
            code_editor: String::new(),
            settings: None,
            export: None,
            registry,
            file: None,
            on_disk: None,
            stage: Stage::default(),
            meshes: Meshes::default(),
            names: (None, Vec::new()),
            selected: Vec::new(),
            tree: Tree::default(),
            viewport: Viewport::default(),
            dock: Some(layout()),
            camera: None,
            looking: false,
            playing: None,
            builder,
            building: None,
            failed: String::new(),
            play_options: PlayOptions::default(),
            dialog: None,
            message: None,
            closing: false,
            to_projects: false,
            pixels_per_point: 1.0,
        };
        if scene.exists() {
            editor.load(&name)?;
        } else {
            editor.file = Some(name.into_owned());
            editor.say("This is a new scene. Save it to create the file");
        }
        editor.refresh_types();
        editor.build_scripts(false);
        Ok(editor)
    }

    fn refresh_types(&self) {
        refresh_types(&self.folder, &self.project.pack(), &self.files.scripts);
    }

    fn has_compiled_scripts(&self) -> bool {
        let compiled = |file: &String| Language::of(file).is_some_and(Language::is_compiled);
        self.files.scripts.iter().any(compiled)
    }

    fn build_scripts(&mut self, then_play: bool) -> bool {
        if let Some(building) = &mut self.building {
            building.then_play |= then_play;
            return true;
        }
        let Some(builder) = &self.builder else {
            return false;
        };
        if !self.has_compiled_scripts() || builder.is_ready() {
            return false;
        }
        let state = builder.state();
        if !then_play && state == self.failed {
            return true;
        }
        let builder = builder.clone();
        let (sender, result) = channel();
        thread::spawn(move || {
            let _ = sender.send(builder.build().map_err(|error| error.text));
        });
        self.building = Some(Building {
            result,
            state,
            then_play,
        });
        true
    }

    fn finish_building(&mut self, world: &mut World) {
        let Some(building) = &self.building else {
            return;
        };
        let result = match building.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("the scripts could not be built".to_owned()),
        };
        let Some(building) = self.building.take() else {
            return;
        };
        match result {
            Ok(()) => {
                self.failed.clear();
                self.message.take_if(|message| message.problem);
                if building.then_play && self.playing.is_none() {
                    self.play(world);
                }
            }
            Err(error) => {
                self.failed = building.state;
                self.complain(error);
            }
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn wants_start_screen(&self) -> bool {
        self.to_projects
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn selected(&self) -> &[Id] {
        &self.selected
    }

    pub fn view_rect(&self) -> Rect {
        self.viewport.rect
    }

    pub fn camera(&self) -> Option<&FlyCamera> {
        self.camera.as_ref()
    }

    pub fn is_playing(&self) -> bool {
        self.playing.is_some()
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_ref().map(|message| message.text.as_str())
    }

    fn say(&mut self, text: impl Into<String>) {
        self.message = Some(Message {
            text: text.into(),
            problem: false,
            since: Instant::now(),
        });
    }

    fn complain(&mut self, text: impl Into<String>) {
        let text = text.into();
        log::error!("{text}");
        self.message = Some(Message {
            text,
            problem: true,
            since: Instant::now(),
        });
    }

    fn load(&mut self, file: &str) -> Result<()> {
        let path = self.folder.join(file);
        let text = fs::read_to_string(&path)
            .with_context(|| format!("could not open {}", path.display()))?;
        let document = Document::read(self.registry.clone(), &text)
            .with_context(|| format!("could not open {}", path.display()))?;
        log::info!(
            "opened {} with {} objects",
            path.display(),
            document.scene().len()
        );
        self.replace(document, Some(file.to_owned()), Some(text));
        Ok(())
    }

    fn replace(&mut self, document: Document, file: Option<String>, on_disk: Option<String>) {
        let gone = self.document.scene().keys().copied().collect();
        self.document = document;
        self.document.touch(gone);
        self.file = file;
        self.on_disk = on_disk;
        self.selected.clear();
        self.tree = Tree::default();
        self.camera = None;
        self.message = None;
    }

    fn save(&mut self, file: &str, overwrite: bool, then: Option<Next>) {
        let path = self.folder.join(file);
        let there = fs::read_to_string(&path).ok();
        let known = self.file.as_deref() == Some(file) && there == self.on_disk;
        if there.is_some() && !known && !overwrite {
            let file = file.to_owned();
            self.dialog = Some(Dialog::Overwrite { file, then });
            return;
        }
        let written = self
            .document
            .write()
            .and_then(|text| save_scene_text(&path, &text).map(|()| text));
        match written {
            Ok(text) => {
                self.on_disk = Some(text);
                self.file = Some(file.to_owned());
                self.document.mark_saved();
                self.files.read();
                self.say(format!("Saved {file}"));
                if let Some(next) = then {
                    self.go(next);
                }
            }
            Err(error) => self.complain(format!("{error:#}")),
        }
    }

    fn save_or_ask(&mut self, then: Option<Next>) {
        match self.file.clone() {
            Some(file) => self.save(&file, false, then),
            None => {
                let name = String::new();
                self.dialog = Some(Dialog::SaveAs { name, then });
            }
        }
    }

    fn leave(&mut self, next: Next) {
        self.stop();
        if self.document.is_modified() {
            self.dialog = Some(Dialog::Unsaved(next));
        } else {
            self.go(next);
        }
    }

    fn go(&mut self, next: Next) {
        match next {
            Next::New => {
                let document = Document::new(self.registry.clone(), templates::new_scene());
                self.replace(document, None, None);
            }
            Next::Open(file) => {
                if let Err(error) = self.load(&file) {
                    self.complain(format!("{error:#}"));
                }
            }
            Next::Projects => self.to_projects = true,
            Next::Close => self.closing = true,
        }
    }

    fn select(&mut self, ids: Vec<Id>) {
        self.selected = ids;
        self.selected.retain(|&id| self.document.contains(id));
        if let Some(&id) = self.selected.last() {
            self.tree.reveal(&self.document, id);
        }
    }

    fn toggle(&mut self, id: Id, add: bool) {
        let mut selected = if add {
            self.selected.clone()
        } else {
            Vec::new()
        };
        if add && selected.contains(&id) {
            selected.retain(|&other| other != id);
        } else {
            selected.push(id);
        }
        self.select(selected);
    }

    fn undo(&mut self) {
        if let Some(selected) = self.document.undo() {
            self.select(selected);
        }
    }

    fn redo(&mut self) {
        if let Some(touched) = self.document.redo() {
            self.select(touched);
        }
    }

    fn duplicate(&mut self) {
        let copies = self.document.duplicate(&self.selected);
        self.select(copies);
    }

    fn delete(&mut self) {
        self.document.delete(&self.selected);
        self.selected.clear();
    }

    fn play(&mut self, world: &mut World) {
        self.viewport.cancel(&mut self.document);
        self.document.seal();
        self.files.read();
        if self.build_scripts(true) {
            return;
        }
        let start = || {
            let mut game_world = World::new();
            spawn_scene(self.document.scene(), &mut game_world, &self.registry)?;
            let has_view =
                self.document.scene().values().any(|entity| {
                    entity.contains_key("Character") || entity.contains_key("Camera")
                });
            let camera = self.camera.as_ref().filter(|_| !has_view).map(|camera| {
                let [x, y, z] = camera.position.to_array();
                [x, y, z, camera.yaw.to_degrees(), camera.pitch.to_degrees()]
            });
            let options = self.play_options;
            let project = Project {
                players: options.players,
                ..self.project.clone()
            };
            let mut server = GameServer::new(
                game_world,
                self.registry.clone(),
                self.assets.clone(),
                &project,
            );
            let name = self.file.clone().unwrap_or_default();
            server.set_scene(&name);
            let opened = if self.folder.join(PROJECT_FILE).exists() {
                self.folder.clone()
            } else {
                self.folder.join(name)
            };
            let guests = Guests::invite(&mut server, &opened, options)?;
            let solo = Solo {
                assets: self.assets.clone(),
                registry: self.registry.clone(),
                controls: load_controls(&self.assets)?,
                camera,
                saves: Some(self.saves(&project)),
                line: Line {
                    lag: options.lag as f32,
                    loss: 0.0,
                },
                project,
            };
            let mut game = play_alone(server, solo);
            game.enable_sound();
            let mut world = World::new();
            game.enter(&mut world);
            anyhow::Ok((game, world, guests))
        };
        match catch_unwind(AssertUnwindSafe(start)) {
            Ok(Ok((game, played, guests))) => {
                self.playing = Some(Playing {
                    over: false,
                    game: Box::new(game),
                    _guests: guests,
                    stopped_world: std::mem::replace(world, played),
                });
                self.message = None;
            }
            Ok(Err(error)) => self.complain(format!("The game could not start: {error:#}")),
            Err(_) => self.complain("The game crashed while starting. The terminal shows why"),
        }
    }

    fn saves(&self, project: &Project) -> PathBuf {
        if cfg!(test) {
            return std::env::temp_dir().join(format!("narcoleptic-saves-{}", std::process::id()));
        }
        saves_folder(project)
    }

    fn stop(&mut self) {
        if let Some(playing) = &mut self.playing {
            playing.over = true;
        }
    }

    fn guard<R>(&mut self, f: impl FnOnce(&mut Sandbox) -> R) -> Option<R> {
        let playing = self.playing.as_mut().filter(|playing| !playing.over)?;
        match catch_unwind(AssertUnwindSafe(|| f(&mut playing.game))) {
            Ok(result) => Some(result),
            Err(_) => {
                playing.over = true;
                self.complain("The game crashed. The terminal shows why. Your scene is safe");
                None
            }
        }
    }

    #[cfg(test)]
    pub fn crash(&mut self) {
        self.guard(|_| panic!("this is a test"));
    }

    fn settle(&mut self, world: &mut World) {
        if let Some(playing) = self.playing.take_if(|playing| playing.over) {
            *world = playing.stopped_world;
        }
        if self.playing.is_none() {
            self.stage.update(world, &mut self.document);
            if self.camera.is_none() {
                self.camera = Some(self.first_camera(world));
            }
        }
    }

    fn first_camera(&self, world: &World) -> FlyCamera {
        let scene = self.document.scene();
        let with = |name: &str| scene.iter().find(|(_, parts)| parts.contains_key(name));
        let player = with("Character").and_then(|(&id, _)| self.document.place(id));
        match player.filter(|_| with("Camera").is_none()) {
            Some(place) => {
                let offset = Vec3::new(5.0, 5.0, 8.0);
                let target = Vec3::from(place.translation) + Vec3::NEG_Z * 3.0;
                FlyCamera::new(target + offset, -offset.normalize(), 0.9)
            }
            None => starting_camera(world, &self.assets),
        }
    }

    fn focus(&mut self, world: &World) {
        let mut found: Option<(Vec3, Vec3)> = None;
        for id in self.document.with_children(&self.selected) {
            let Some(place) = self.document.place(id) else {
                continue;
            };
            let bounds = self
                .stage
                .entity(id)
                .and_then(|entity| self.meshes.bounds_of(&self.assets, world, entity));
            let bounds = bounds.unwrap_or((Vec3::splat(-0.5), Vec3::splat(0.5)));
            for corner in corners(bounds) {
                let point = place.transform_point3(corner);
                let (min, max) = found.unwrap_or((point, point));
                found = Some((min.min(point), max.max(point)));
            }
        }
        if let (Some((min, max)), Some(camera)) = (found, &mut self.camera) {
            let distance = ((max - min).length() * 0.5 / (camera.fov_y * 0.5).sin()).max(1.0);
            camera.position = (min + max) * 0.5 - camera.direction() * distance;
        }
    }

    fn add_parts(
        &mut self,
        step: &str,
        name: &str,
        parts: narcoleptic_scene::SavedScene,
        at: Vec3,
    ) {
        let parts = templates::group(name, parts);
        let added = self.document.insert(step, &parts, at);
        self.select(added);
    }

    fn add(&mut self, entity: narcoleptic_scene::SavedEntity) {
        let parts = [(1, entity)].into_iter().collect();
        self.add_parts("Add", "", parts, Vec3::ZERO);
    }

    fn add_item(&mut self, item: Item, at: Vec3, onto: Option<Id>) {
        match item {
            Item::Model(file) => {
                let Some(model) = self.assets.model(&file) else {
                    return self.complain(format!("{file} could not be loaded"));
                };
                let mut world = World::new();
                spawn_model(&mut world, &file, &model);
                let parts = scene_of(&world, &self.registry);
                self.add_parts("Add model", templates::stem(&file), parts, at);
            }
            Item::Mesh(file, mesh) => {
                let lowest = self.meshes.bounds(&self.assets, &file, &mesh);
                let lift = lowest.map_or(0.0, |(min, _)| -min.y);
                let mut entity = templates::mesh(&file, &mesh, at + Vec3::Y * lift);
                if file == SHAPES && mesh == "Floor" {
                    entity = templates::floor(at);
                } else if file == SHAPES {
                    let name = SHAPE_NAMES.into_iter().find(|name| *name == mesh);
                    if let Some(name) = name {
                        entity = Template::Shape(name).build(at);
                    }
                }
                self.add(entity);
            }
            Item::Sound(file) => self.add(templates::sound(&file, at + Vec3::Y)),
            Item::Script(file) => {
                let Some(id) = onto else {
                    return self.add(templates::script(&file, at + Vec3::Y));
                };
                self.add_script(id, file);
                self.select(vec![id]);
            }
            Item::Scene(file) => self.leave(Next::Open(file)),
        }
    }

    fn add_script(&mut self, id: Id, file: String) {
        let mut scripts = match self.document.component(id, "Scripts") {
            Some(Value::List(scripts)) => scripts.clone(),
            _ => Vec::new(),
        };
        let script = Value::String(file);
        if !scripts.contains(&script) {
            scripts.push(script);
            self.document.change("Add script", None, |edit| {
                edit.set(id, "Scripts", Value::List(scripts));
            });
        }
    }

    fn scene<'a>(
        &'a mut self,
        world: &'a World,
    ) -> (&'a mut Viewport, &'a mut FlyCamera, Scene<'a>) {
        let scene = Scene {
            document: &mut self.document,
            stage: &self.stage,
            world,
            assets: &self.assets,
            meshes: &self.meshes,
            selected: &self.selected,
        };
        let camera = self
            .camera
            .get_or_insert_with(|| FlyCamera::new(Vec3::Y * 2.0, Vec3::NEG_Z, 0.9));
        (&mut self.viewport, camera, scene)
    }

    fn ahead(&mut self, world: &World) -> Vec3 {
        let (viewport, camera, scene) = self.scene(world);
        viewport.place_ahead(camera, &scene)
    }

    fn menus(&mut self, ui: &mut Ui, world: &mut World) {
        let stopped = self.playing.is_none();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.add_enabled_ui(stopped, |ui| {
                ui.menu_button("Project", |ui| self.project_menu(ui));
                ui.menu_button("Scene", |ui| self.scene_menu(ui));
                ui.menu_button("Edit", |ui| self.edit_menu(ui));
                ui.menu_button("Add", |ui| self.add_menu(ui, world));
            });
            if ui.button("Keys").clicked() {
                self.dialog = Some(Dialog::Keys);
            }
            ui.separator();
            ui.add_enabled_ui(stopped, |ui| {
                for (mode, name, key) in [
                    (Mode::Move, "Move", "W"),
                    (Mode::Rotate, "Rotate", "E"),
                    (Mode::Scale, "Scale", "R"),
                ] {
                    ui.selectable_value(&mut self.viewport.mode, mode, name)
                        .on_hover_text(key);
                }
                ui.separator();
                ui.checkbox(&mut self.viewport.local, "Local")
                    .on_hover_text("Follow the object's own directions instead of the world's");
                ui.checkbox(&mut self.viewport.snap, "Snap")
                    .on_hover_text("Move in fixed steps. Hold Ctrl to switch for a moment");
                if self.viewport.snap {
                    let steps = &mut self.viewport.steps;
                    let drag = |value, suffix| {
                        egui::DragValue::new(value)
                            .speed(0.05)
                            .range(0.01..=90.0)
                            .suffix(suffix)
                    };
                    ui.add(drag(&mut steps.distance, " m"));
                    ui.add(drag(&mut steps.angle, "°"));
                }
            });
            ui.separator();
            let (text, color) = if stopped {
                ("▶ Play", None)
            } else {
                ("⏹ Stop", Some(PLAYING))
            };
            let mut button = egui::Button::new(text);
            if let Some(color) = color {
                button = button.fill(color.gamma_multiply(0.5));
            }
            if ui.add(button).on_hover_text("F5").clicked() {
                self.play_or_stop(world);
            }
            let options = &mut self.play_options;
            let text = match (options.players, options.lag) {
                (1, 0) => "1 player".to_owned(),
                (1, lag) => format!("1 player, {lag} ms"),
                (players, 0) => format!("{players} players"),
                (players, lag) => format!("{players} players, {lag} ms"),
            };
            ui.add_enabled_ui(stopped, |ui| {
                let stays =
                    MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                MenuButton::new(text).config(stays).ui(ui, |ui| {
                    ui.label("Each player gets a window");
                    ui.horizontal(|ui| {
                        for players in 1..=MOST_GUESTS {
                            ui.selectable_value(&mut options.players, players, players.to_string());
                        }
                    });
                    ui.separator();
                    ui.label("Pretend that everyone has a lag of");
                    ui.horizontal(|ui| {
                        for lag in LAGS {
                            ui.selectable_value(&mut options.lag, lag, format!("{lag} ms"));
                        }
                    });
                });
            });
        });
    }

    fn play_or_stop(&mut self, world: &mut World) {
        if self.playing.is_some() {
            self.stop();
        } else {
            self.play(world);
        }
    }

    fn project_menu(&mut self, ui: &mut Ui) {
        let entry = |ui: &mut Ui, name: &str| {
            let clicked = ui.button(name).clicked();
            if clicked {
                ui.close();
            }
            clicked
        };
        if entry(ui, "Settings…") {
            match load_controls(&self.assets) {
                Ok(controls) => {
                    self.files.read();
                    self.settings = Some(SettingsForm::new(self.project.clone(), controls));
                }
                Err(error) => self.complain(format!("{error:#}")),
            }
        }
        if entry(ui, "Export…") {
            match &mut self.export {
                Some(form) => form.open = true,
                None => {
                    let home = std::env::home_dir().unwrap_or_default();
                    self.export = Some(ExportForm::new(&home.join("Narcoleptic/Exported")));
                }
            }
        }
        if entry(ui, "Show the folder") {
            let shown = launch::show(&self.folder);
            self.try_or_complain(shown);
        }
        ui.separator();
        if entry(ui, "Close the project") {
            self.leave(Next::Projects);
        }
    }

    fn try_or_complain(&mut self, result: Result<()>) {
        if let Err(error) = result {
            self.complain(format!("{error:#}"));
        }
    }

    fn edit_script(&mut self, file: &str) {
        let opened = self
            .assets
            .path(file)
            .and_then(|path| launch::edit(&self.code_editor, &self.folder, &path));
        match opened {
            Ok(()) => self.say(format!("Opened {file} in your code editor")),
            Err(error) => self.complain(format!("{error:#}")),
        }
    }

    fn create_script(&mut self, file: &str, onto: Option<Id>) -> Result<()> {
        let path = self.assets.path(file)?;
        if path.exists() {
            bail!("{file} already exists");
        }
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        write_whole(&path, &starting_script(file))?;
        self.files.read();
        self.refresh_types();
        if let Some(id) = onto.filter(|&id| self.document.contains(id)) {
            self.add_script(id, file.to_owned());
        }
        Ok(())
    }

    fn project_forms(&mut self, context: &egui::Context) {
        if let Some(form) = &mut self.settings {
            match form.show(context, &self.files) {
                Some(Answer::Save) => {
                    let saved = form.project.save(&self.folder).and_then(|()| {
                        let path = self.folder.join(CONTROLS_FILE);
                        write_whole(&path, &form.controls.write()?)
                    });
                    match saved {
                        Ok(()) => {
                            self.project = form.project.clone();
                            self.settings = None;
                            self.refresh_types();
                            self.say("Saved the project settings");
                        }
                        Err(error) => form.problem = Some(format!("{error:#}")),
                    }
                }
                Some(Answer::Cancel) => self.settings = None,
                None => {}
            }
        }
        let modified = self.document.is_modified();
        let Some(form) = &mut self.export else { return };
        let finished = form.poll();
        let answer = if form.open {
            form.show(context, &self.folder, modified)
        } else {
            None
        };
        let open = form.open;
        match finished {
            Some(Ok(())) if !open => self.say("The game is exported"),
            Some(Err(_)) if !open => self.complain("The export failed. Project, Export shows why"),
            _ => {}
        }
        match answer {
            Some(ExportAnswer::Show(folder)) => {
                let shown = launch::show(&folder);
                self.try_or_complain(shown);
            }
            Some(ExportAnswer::Start(order)) => {
                if modified {
                    self.save_or_ask(None);
                }
                if !self.folder.join(PROJECT_FILE).exists() {
                    let saved = self.project.save(&self.folder);
                    self.try_or_complain(saved);
                }
                if let (false, Some(form)) = (self.document.is_modified(), &mut self.export) {
                    form.start(order);
                } else if let Some(form) = &mut self.export {
                    form.open = false;
                }
            }
            None => {}
        }
    }

    fn scene_menu(&mut self, ui: &mut Ui) {
        let entry = |ui: &mut Ui, name: &str, keys: &str| {
            let clicked = ui
                .add(egui::Button::new(name).shortcut_text(keys))
                .clicked();
            if clicked {
                ui.close();
            }
            clicked
        };
        if entry(ui, "New", "Ctrl+N") {
            self.leave(Next::New);
        }
        if entry(ui, "Open…", "Ctrl+O") {
            self.files.read();
            self.dialog = Some(Dialog::Open);
        }
        ui.separator();
        if entry(ui, "Save", "Ctrl+S") {
            self.save_or_ask(None);
        }
        if entry(ui, "Save as…", "Ctrl+Shift+S") {
            self.save_as();
        }
        ui.separator();
        if entry(ui, "Quit", "") {
            self.leave(Next::Close);
        }
    }

    fn ask_for_script(&mut self, onto: Option<Id>) {
        self.dialog = Some(Dialog::NewScript {
            name: String::new(),
            side: Side::Server,
            language: self.project.pack().language(Part::Rules),
            onto,
        });
    }

    fn save_as(&mut self) {
        let name = self.file.as_deref().unwrap_or_default();
        self.dialog = Some(Dialog::SaveAs {
            name: name.trim_end_matches(".scene.ron").to_owned(),
            then: None,
        });
    }

    fn edit_menu(&mut self, ui: &mut Ui) {
        let entry = |ui: &mut Ui, on: bool, name: String, keys: &str| {
            let button = egui::Button::new(name).shortcut_text(keys);
            let clicked = ui.add_enabled(on, button).clicked();
            if clicked {
                ui.close();
            }
            clicked
        };
        let name = |action: &str, step: Option<&str>| match step {
            Some(step) => format!("{action}: {step}"),
            None => action.to_owned(),
        };
        let undo = self.document.undo_name();
        let redo = self.document.redo_name();
        let (can_undo, undo) = (undo.is_some(), name("Undo", undo));
        let (can_redo, redo) = (redo.is_some(), name("Redo", redo));
        if entry(ui, can_undo, undo, "Ctrl+Z") {
            self.undo();
        }
        if entry(ui, can_redo, redo, "Ctrl+Y") {
            self.redo();
        }
        ui.separator();
        let any = !self.selected.is_empty();
        if entry(ui, any, "Duplicate".into(), "Ctrl+D") {
            self.duplicate();
        }
        if entry(ui, any, "Delete".into(), "Delete") {
            self.delete();
        }
        if entry(ui, true, "Select all".into(), "Ctrl+A") {
            self.selected = self.document.scene().keys().copied().collect();
        }
    }

    fn add_menu(&mut self, ui: &mut Ui, world: &World) {
        let mut chosen = None;
        for name in SHAPE_NAMES {
            if ui.button(name).clicked() {
                chosen = Some(Template::Shape(name));
            }
        }
        ui.separator();
        for (name, template) in OTHERS {
            if ui.button(name).clicked() {
                chosen = Some(template);
            }
        }
        if let Some(template) = chosen {
            let at = self.ahead(world);
            self.add(template.build(at));
            ui.close();
        }
    }

    fn status(&mut self, ui: &mut Ui) {
        self.message
            .take_if(|message| !message.problem && message.since.elapsed() > MESSAGE_TIME);
        let problem = self
            .playing
            .as_ref()
            .and_then(|playing| playing.game.script_problem());
        ui.horizontal(|ui| {
            if let Some(problem) = problem {
                show_problem(ui, &problem);
            } else if let Some(message) = &self.message {
                if message.problem {
                    show_problem(ui, &message.text);
                } else {
                    ui.label(&message.text);
                }
            } else if self.playing.is_some() {
                ui.colored_label(
                    PLAYING,
                    "Playing. Click the view to look around, Esc frees the mouse, F5 stops. \
                     Changes made by the game aren't kept",
                );
            } else {
                ui.weak("Right mouse: look and fly (WASD, Q, E). Wheel: zoom. Middle mouse: pan");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.building.is_some() {
                    ui.spinner();
                    ui.label("Building the scripts");
                }
                if let Some(line) = self.export.as_ref().and_then(ExportForm::progress) {
                    ui.spinner();
                    ui.label(line);
                }
                let count = self.document.scene().len();
                let selected = self.selected.len();
                if selected > 1 {
                    ui.weak(format!("{selected} of {count} objects selected"));
                } else {
                    ui.weak(format!("{count} objects"));
                }
            });
        });
    }

    fn shortcuts(&mut self, context: &egui::Context, world: &mut World) {
        let pressed = |modifiers: Modifiers, key: Key| {
            let shortcut = KeyboardShortcut::new(modifiers, key);
            context.input_mut(|input| input.consume_shortcut(&shortcut))
        };
        const CTRL: Modifiers = Modifiers::COMMAND;
        const CTRL_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);
        if self.dialog.is_some()
            || self.settings.is_some()
            || self.export.as_ref().is_some_and(|form| form.open)
        {
            return;
        }
        if pressed(Modifiers::NONE, Key::F5) {
            return self.play_or_stop(world);
        }
        if self.playing.is_some() || self.looking {
            return;
        }
        if pressed(CTRL_SHIFT, Key::S) {
            self.save_as();
        }
        if pressed(CTRL, Key::S) {
            self.save_or_ask(None);
        }
        if pressed(CTRL, Key::O) {
            self.files.read();
            self.dialog = Some(Dialog::Open);
        }
        if pressed(CTRL, Key::N) {
            self.leave(Next::New);
        }
        if context.egui_wants_keyboard_input() {
            return;
        }
        if self.viewport.is_dragging() {
            if pressed(Modifiers::NONE, Key::Escape) {
                self.viewport.cancel(&mut self.document);
            }
            return;
        }
        if pressed(CTRL_SHIFT, Key::Z) || pressed(CTRL, Key::Y) {
            self.redo();
        }
        if pressed(CTRL, Key::Z) {
            self.undo();
        }
        if pressed(CTRL, Key::D) {
            self.duplicate();
        }
        if pressed(CTRL, Key::A) {
            self.selected = self.document.scene().keys().copied().collect();
        }
        if pressed(Modifiers::NONE, Key::Delete) {
            self.delete();
        }
        if pressed(Modifiers::NONE, Key::Escape) {
            self.selected.clear();
        }
        if pressed(Modifiers::NONE, Key::F) {
            self.focus(world);
        }
        if pressed(Modifiers::NONE, Key::F2)
            && let Some(&id) = self.selected.last()
        {
            self.tree.rename(&self.document, id);
        }
        for (key, mode) in [
            (Key::W, Mode::Move),
            (Key::E, Mode::Rotate),
            (Key::R, Mode::Scale),
        ] {
            if pressed(Modifiers::NONE, key) {
                self.viewport.mode = mode;
            }
        }
    }

    fn dialogs(&mut self, context: &egui::Context) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let mut open = Some(dialog.clone());
        let response = egui::Modal::new(egui::Id::unique("dialog")).show(context, |ui| {
            ui.set_width(380.0);
            match dialog {
                Dialog::Open => {
                    ui.heading("Open a scene");
                    ui.add_space(6.0);
                    let scenes = self.files.scenes.clone();
                    if scenes.is_empty() {
                        ui.label("There are no scenes in this folder yet.");
                    }
                    egui::ScrollArea::vertical()
                        .max_height(300.0)
                        .show(ui, |ui| {
                            for scene in scenes {
                                let here = self.file.as_ref() == Some(&scene);
                                if ui.selectable_label(here, &scene).clicked() {
                                    open = None;
                                    self.leave(Next::Open(scene));
                                }
                            }
                        });
                    ui.add_space(6.0);
                    if ui.button("Cancel").clicked() {
                        open = None;
                    }
                }
                Dialog::SaveAs { mut name, then } => {
                    ui.heading("Save the scene as");
                    ui.add_space(6.0);
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut name)
                            .hint_text("Name")
                            .desired_width(f32::INFINITY),
                    );
                    if ui.memory(|memory| memory.focused().is_none()) {
                        edit.request_focus();
                    }
                    let file = scene_file(&name);
                    match &file {
                        Some(file) => ui.weak(file),
                        None if name.trim().is_empty() => ui.weak("Enter a name"),
                        None => ui.colored_label(ERROR, "That name can't be used"),
                    };
                    ui.add_space(6.0);
                    let entered = ui.input(|input| input.key_pressed(Key::Enter));
                    ui.horizontal(|ui| {
                        let save = ui.add_enabled(file.is_some(), egui::Button::new("Save"));
                        if let (Some(file), true) = (&file, save.clicked() || entered) {
                            open = None;
                            self.save(file, false, then.clone());
                        } else if ui.button("Cancel").clicked() {
                            open = None;
                        } else {
                            open = Some(Dialog::SaveAs { name, then });
                        }
                    });
                }
                Dialog::Unsaved(next) => {
                    ui.heading("Save your changes?");
                    ui.label("Otherwise the changes since the last save are lost.");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            open = None;
                            self.save_or_ask(Some(next.clone()));
                        }
                        if ui.button("Don't save").clicked() {
                            open = None;
                            self.go(next);
                        }
                        if ui.button("Cancel").clicked() {
                            open = None;
                        }
                    });
                }
                Dialog::Overwrite { file, then } => {
                    ui.heading(format!("Replace {file}?"));
                    if self.file.as_ref() == Some(&file) {
                        ui.label("Another program changed this file after you opened it here.");
                    } else {
                        ui.label("There already is a scene with this name.");
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Replace").clicked() {
                            open = None;
                            self.save(&file, true, then);
                        }
                        if ui.button("Cancel").clicked() {
                            open = None;
                        }
                    });
                }
                Dialog::NewScript {
                    mut name,
                    mut side,
                    mut language,
                    onto,
                } => {
                    ui.heading("New script");
                    ui.add_space(6.0);
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut name)
                            .hint_text("Name")
                            .desired_width(f32::INFINITY),
                    );
                    if ui.memory(|memory| memory.focused().is_none()) {
                        edit.request_focus();
                    }
                    let pack = self.project.pack();
                    let before = side;
                    for (choice, text) in [
                        (Side::Server, "Server: what happens in the game"),
                        (Side::Client, "Client: what one player sees"),
                        (Side::Movement, "Movement: how a character moves"),
                    ] {
                        ui.radio_value(&mut side, choice, text);
                    }
                    if side != before && language == pack.language(Part::of(before)) {
                        language = pack.language(Part::of(side));
                    }
                    ui.horizontal(|ui| {
                        ui.label("Language");
                        choose_language(ui, &mut language);
                    });
                    let file = script_file(&name, side, language);
                    let there = file
                        .as_ref()
                        .filter(|file| self.files.scripts.contains(file));
                    let ready = file.is_some() && there.is_none();
                    match &file {
                        Some(file) if !ready => {
                            ui.colored_label(ERROR, format!("{file} already exists"))
                        }
                        Some(file) => ui.weak(file),
                        None if name.trim().is_empty() => ui.weak("Enter a name"),
                        None => ui.colored_label(ERROR, "That name can't be used"),
                    };
                    ui.add_space(6.0);
                    let entered = ui.input(|input| input.key_pressed(Key::Enter));
                    ui.horizontal(|ui| {
                        let create = ui.add_enabled(ready, egui::Button::new("Create and edit"));
                        let quietly = ui.add_enabled(ready, egui::Button::new("Create"));
                        let edits = create.clicked();
                        let wanted = edits || quietly.clicked() || entered;
                        if let (Some(file), true, true) = (&file, ready, wanted) {
                            open = None;
                            match self.create_script(file, onto) {
                                Ok(()) if edits => self.edit_script(file),
                                Ok(()) => self.say(format!("Created {file}")),
                                Err(error) => self.complain(format!("{error:#}")),
                            }
                        } else if ui.button("Cancel").clicked() {
                            open = None;
                        } else {
                            open = Some(Dialog::NewScript {
                                name,
                                side,
                                language,
                                onto,
                            });
                        }
                    });
                }
                Dialog::Keys => {
                    keys_table(ui);
                    ui.add_space(6.0);
                    if ui.button("Close").clicked() {
                        open = None;
                    }
                }
            }
        });
        if self.dialog.is_none() && !response.should_close() {
            self.dialog = open;
        }
    }
}

fn layout() -> DockState<Tab> {
    let mut dock = DockState::new(vec![Tab::View]);
    let surface = dock.main_surface_mut();
    let [view, _] = surface.split_right(NodeIndex::root(), 0.77, vec![Tab::Properties]);
    let [_, left] = surface.split_left(view, 0.22, vec![Tab::Objects]);
    surface.split_below(left, 0.55, vec![Tab::Files]);
    dock
}

fn keys_table(ui: &mut Ui) {
    ui.heading("Keys");
    ui.add_space(6.0);
    let groups: [&[(&str, &str)]; 3] = [
        &[
            ("Right mouse", "Look around, and fly with W, A, S, D, Q, E"),
            ("Shift, wheel", "While flying: faster, and change the speed"),
            ("Wheel", "Move closer or further away"),
            ("Middle mouse", "Move sideways"),
            ("F", "Go to the selected object"),
        ],
        &[
            ("Click", "Select. With Shift or Ctrl: select several"),
            ("W, E, R", "Move, rotate, scale"),
            ("Ctrl", "While dragging: switch snapping on or off"),
            ("Escape", "Cancel dragging, or select nothing"),
            ("F2", "Rename"),
            ("Ctrl+D, Delete", "Duplicate, delete"),
        ],
        &[
            ("Ctrl+Z, Ctrl+Y", "Undo, redo"),
            ("Ctrl+S, Ctrl+O", "Save, open"),
            ("F5", "Play or stop"),
            ("F1, F11", "Speed of the program, full screen"),
        ],
    ];
    for group in groups {
        egui::Grid::new(group[0].0)
            .num_columns(2)
            .min_col_width(120.0)
            .show(ui, |ui| {
                for (key, effect) in group {
                    ui.strong(*key);
                    ui.label(*effect);
                    ui.end_row();
                }
            });
        ui.add_space(8.0);
    }
}

struct Panels<'a> {
    editor: &'a mut Editor,
    world: &'a mut World,
}

impl TabViewer for Panels<'_> {
    type Tab = Tab;

    fn id(&mut self, tab: &mut Tab) -> egui::Id {
        egui::Id::unique(*tab)
    }

    fn title(&mut self, tab: &mut Tab) -> egui::WidgetText {
        match tab {
            Tab::Objects => "Objects",
            Tab::View => "View",
            Tab::Properties => "Properties",
            Tab::Files => "Files",
        }
        .into()
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Tab) {
        let editor = &mut *self.editor;
        if *tab != Tab::View && editor.playing.is_some() {
            ui.disable();
        }
        match tab {
            Tab::Objects => editor.objects(ui, self.world),
            Tab::View => editor.view(ui, self.world),
            Tab::Properties => editor.properties(ui, self.world),
            Tab::Files => {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| match editor.files.show(ui) {
                        Some(FileAction::Open(item)) => {
                            let at = editor.ahead(self.world);
                            editor.add_item(item, at, None);
                        }
                        Some(FileAction::Edit(file)) => editor.edit_script(&file),
                        Some(FileAction::NewScript) => editor.ask_for_script(None),
                        None => {}
                    });
            }
        }
    }

    fn is_closeable(&self, _: &Tab) -> bool {
        false
    }

    fn allowed_in_windows(&self, tab: &mut Tab) -> bool {
        *tab != Tab::View
    }

    fn clear_background(&self, tab: &Tab) -> bool {
        *tab != Tab::View
    }

    fn scroll_bars(&self, tab: &Tab) -> [bool; 2] {
        [false, *tab == Tab::Properties]
    }
}

impl Editor {
    fn objects(&mut self, ui: &mut Ui, world: &World) {
        let action = self.tree.show(ui, &mut self.document, &self.selected);
        match action {
            Some(TreeAction::Select { id, add }) => self.toggle(id, add),
            Some(TreeAction::Focus(id)) => {
                self.select(vec![id]);
                self.focus(world);
            }
            Some(TreeAction::Adopt { ids, parent }) => {
                if self.document.adopt(&ids, parent) {
                    self.select(ids);
                } else {
                    self.complain("An object can't be inside itself");
                }
            }
            Some(TreeAction::Duplicate) => self.duplicate(),
            Some(TreeAction::Delete) => self.delete(),
            None => {}
        }
    }

    fn view(&mut self, ui: &mut Ui, world: &World) {
        if let Some(playing) = &mut self.playing {
            let rect = ui.max_rect();
            let response = ui.allocate_rect(rect, egui::Sense::click());
            self.viewport.rect = rect;
            self.viewport.hovered = response.contains_pointer();
            let painter = ui.painter_at(rect);
            playing.game.draw_hud(world, &painter, rect);
            let edge = egui::Stroke::new(2.0, PLAYING);
            painter.rect_stroke(rect, 0.0, edge, egui::StrokeKind::Inside);
            return;
        }
        let (viewport, camera, scene) = self.scene(world);
        match viewport.show(ui, camera, scene) {
            Some(ViewAction::Select { id: Some(id), add }) => self.toggle(id, add),
            Some(ViewAction::Select { id: None, add }) => {
                if !add {
                    self.selected.clear();
                }
            }
            Some(ViewAction::Drop { item, at, onto }) => self.add_item(item, at, onto),
            None => {}
        }
    }

    fn properties(&mut self, ui: &mut Ui, world: &World) {
        let Some(&id) = self.selected.last() else {
            ui.weak("Select an object to see its properties.");
            return;
        };
        if self.selected.len() > 1 {
            ui.weak(format!(
                "{} objects are selected. This is the last one:",
                self.selected.len()
            ));
        }
        if self.names.0 != Some(self.document.revision()) {
            let ids = self.document.scene().keys();
            let names = ids.map(|&id| (id, self.document.name(id))).collect();
            self.names = (Some(self.document.revision()), names);
        }
        let bounds = self
            .stage
            .entity(id)
            .and_then(|entity| self.meshes.bounds_of(&self.assets, world, entity));
        let inspector = Inspector {
            ask: Default::default(),
            files: &self.files,
            bounds,
            names: &self.names.1,
        };
        ui.push_id(id, |ui| inspector.show(ui, &mut self.document, id));
        match inspector.ask.take() {
            Some(Ask::Edit(file)) => self.edit_script(&file),
            Some(Ask::NewScript) => self.ask_for_script(Some(id)),
            None => {}
        }
    }
}

impl Game for Editor {
    fn assets(&self) -> Rc<Assets> {
        self.assets.clone()
    }

    fn tick(&mut self, world: &mut World, dt: f32) {
        self.guard(|game| game.tick(world, dt));
    }

    fn update(&mut self, world: &mut World, dt: f32, alpha: f32) {
        let quits = self.guard(|game| {
            game.update(world, dt, alpha);
            game.wants_to_close()
        });
        if quits == Some(true) {
            self.stop();
        }
    }

    fn take_input(&mut self, world: &mut World, dt: f32, input: &Input) {
        self.looking = false;
        if let Some(form) = &mut self.settings {
            return form.take_input(input);
        }
        if self.playing.is_some() {
            self.guard(|game| game.take_input(world, dt, input));
            return;
        }
        let Some(camera) = &mut self.camera else {
            return;
        };
        self.looking = input.mouse_captured();
        if self.looking {
            camera.update(dt, input, &self.controls);
        } else if input.scroll() != 0.0 {
            let target = self.selected.last().and_then(|&id| self.document.place(id));
            let distance = target.map_or(8.0, |place| {
                camera.position.distance(place.translation.into())
            });
            let step = (distance * 0.12).clamp(0.1, 5.0);
            camera.position += camera.direction() * step * input.scroll();
        }
    }

    fn frame(&self, world: &World, alpha: f32) -> Frame {
        let rect = self.viewport.rect;
        let pixels = |length: f32| (length * self.pixels_per_point).round().max(0.0) as u32;
        let (x, y) = (pixels(rect.left()), pixels(rect.top()));
        let area = Some(Area {
            x,
            y,
            width: pixels(rect.right()).saturating_sub(x),
            height: pixels(rect.bottom()).saturating_sub(y),
        });
        if let Some(playing) = self.playing.as_ref().filter(|playing| !playing.over) {
            let frame = playing.game.frame(world, alpha);
            return Frame { area, ..frame };
        }
        let start = FlyCamera::new(Vec3::Y * 2.0, Vec3::NEG_Z, 0.9);
        Frame {
            area,
            grid: true,
            ..Frame::new(self.camera.as_ref().unwrap_or(&start).camera())
        }
    }

    fn mouse(&self) -> Mouse {
        let playing = self.playing.as_ref();
        playing.map_or(Mouse::Drag, |playing| playing.game.mouse())
    }

    fn screen_ui(&mut self, world: &mut World, ui: &mut Ui) {
        let context = ui.ctx().clone();
        self.pixels_per_point = context.pixels_per_point();
        self.finish_building(world);
        if self.files.refresh() {
            if self.playing.is_some() {
                self.build_scripts(false);
            } else {
                for file in self.assets.refresh() {
                    self.say(format!("Reloaded {file}"));
                }
            }
        }
        if self.generation != self.assets.generation() {
            self.generation = self.assets.generation();
            self.meshes = Meshes::default();
        }
        self.settle(world);
        self.document.remember_selection(&self.selected);
        self.shortcuts(&context, world);
        self.settle(world);
        egui::Panel::top("menus").show(ui, |ui| self.menus(ui, world));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        self.settle(world);
        if let Some(mut dock) = self.dock.take() {
            let mut style = egui_dock::Style::from_egui(ui.style());
            style.tab.tab_body.inner_margin = egui::Margin::same(6);
            let mut panels = Panels {
                editor: self,
                world,
            };
            DockArea::new(&mut dock)
                .style(style)
                .show_close_buttons(false)
                .show_leaf_close_all_buttons(false)
                .show_leaf_collapse_buttons(false)
                .show_inside(ui, &mut panels);
            self.dock = Some(dock);
        }
        self.dialogs(&context);
        self.project_forms(&context);
        let busy = context.input(|input| input.pointer.any_down());
        if !busy && !context.egui_wants_keyboard_input() {
            self.document.seal();
        }
        self.settle(world);
    }

    fn debug_ui(&mut self, world: &mut World, ui: &mut Ui) {
        self.guard(|game| game.debug_ui(world, ui));
    }

    fn pointer_in_view(&self) -> Option<bool> {
        Some(self.viewport.hovered)
    }

    fn title(&self) -> Option<String> {
        let file = self.file.as_deref().unwrap_or("New scene");
        let mark = if self.document.is_modified() { "*" } else { "" };
        Some(format!("{file}{mark} - {}", self.project.name))
    }

    fn may_close(&mut self) -> bool {
        if !self.document.is_modified() {
            return true;
        }
        self.leave(Next::Close);
        false
    }

    fn wants_to_close(&self) -> bool {
        self.closing
    }
}

fn show_problem(ui: &mut Ui, problem: &str) {
    let first = problem.lines().next().unwrap_or_default();
    let more = problem.lines().count().saturating_sub(1);
    let text = match more {
        0 => format!("⚠ {first}"),
        more => format!("⚠ {first} (and {more} more)"),
    };
    let label = ui.colored_label(ERROR, text);
    if more > 0 {
        label.on_hover_text(problem);
    }
}
