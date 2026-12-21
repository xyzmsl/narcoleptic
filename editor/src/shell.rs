use std::{
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use anyhow::Result;
use narcoleptic_assets::Assets;
use narcoleptic_ecs::World;
use narcoleptic_project::{MOST_PLAYERS, PROJECT_FILE, Project, write_whole};
use narcoleptic_runtime::{
    FlyCamera, Frame, Game, Input, Mouse,
    egui::{self, RichText, Ui},
};
use narcoleptic_scene::CameraView;
use narcoleptic_script::{Language, Pack};
use serde::{Deserialize, Serialize};

use crate::{
    Editor,
    export::file_name,
    forms::{ERROR, choose_languages, grid, number, row},
    launch::FolderPicker,
    projects::{Choices, Start, create},
};

const MOST_RECENT: usize = 12;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub recent: Vec<PathBuf>,
    pub code_editor: String,
}

impl Settings {
    fn load(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        ron::from_str(&text).unwrap_or_else(|error| {
            log::warn!("{}: {error}", path.display());
            Self::default()
        })
    }

    fn save(&self, path: &Path) -> Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let style = ron::ser::PrettyConfig::new().new_line("\n");
        write_whole(path, &(ron::ser::to_string_pretty(self, style)? + "\n"))
    }

    fn remember(&mut self, folder: &Path) {
        self.recent.retain(|other| other != folder);
        self.recent.insert(0, folder.to_owned());
        self.recent.truncate(MOST_RECENT);
    }
}

struct Recent {
    folder: PathBuf,
    name: Option<String>,
}

struct NewProject {
    name: String,
    parent: String,
    start: Start,
    pack: Pack,
    own_mix: bool,
    view: CameraView,
    players: u32,
    gravity: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Picking {
    Parent,
    Project,
}

pub struct Shell {
    assets: Rc<Assets>,
    editor: Option<Box<Editor>>,
    settings: Settings,
    settings_file: PathBuf,
    projects: PathBuf,
    demo: Option<PathBuf>,
    recent: Vec<Recent>,
    new: Option<NewProject>,
    picker: Option<FolderPicker>,
    picking: Picking,
    problem: Option<String>,
}

impl Shell {
    pub fn new(settings_file: PathBuf, projects: PathBuf) -> Self {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../demo");
        let demos = [PathBuf::from("demo"), source];
        let demo = demos.iter().find_map(|folder| {
            let there = folder.join(PROJECT_FILE).is_file();
            there.then(|| folder.canonicalize().ok()).flatten()
        });
        let mut shell = Self {
            assets: Rc::new(Assets::new("")),
            editor: None,
            settings: Settings::load(&settings_file),
            settings_file,
            projects,
            demo,
            recent: Vec::new(),
            new: None,
            picker: None,
            picking: Picking::Project,
            problem: None,
        };
        shell.read_recent();
        shell
    }

    pub fn editor(&self) -> Option<&Editor> {
        self.editor.as_deref()
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn read_recent(&mut self) {
        let read = |folder: &PathBuf| Recent {
            folder: folder.clone(),
            name: Project::load(folder).ok().map(|project| project.name),
        };
        self.recent = self.settings.recent.iter().map(read).collect();
    }

    fn save_settings(&self) {
        if let Err(error) = self.settings.save(&self.settings_file) {
            log::warn!("{error:#}");
        }
    }

    pub fn open(&mut self, path: &Path) -> Result<()> {
        let mut editor = Editor::open(path)?;
        editor.code_editor.clone_from(&self.settings.code_editor);
        if editor.folder().join(PROJECT_FILE).exists()
            && let Ok(folder) = editor.folder().canonicalize()
        {
            self.settings.remember(&folder);
            self.save_settings();
        }
        self.editor = Some(Box::new(editor));
        self.new = None;
        self.problem = None;
        Ok(())
    }

    fn try_to_open(&mut self, path: &Path) {
        if let Err(error) = self.open(path) {
            log::error!("{error:#}");
            self.problem = Some(format!("{error:#}"));
        }
    }

    fn create(&mut self, choices: &Choices) {
        match create(choices) {
            Ok(()) => self.try_to_open(&choices.folder),
            Err(error) => self.problem = Some(format!("{error:#}")),
        }
    }

    fn start_screen(&mut self, ui: &mut Ui) {
        if let Some(folder) = FolderPicker::poll(&mut self.picker) {
            match (self.picking, &mut self.new) {
                (Picking::Parent, Some(new)) => new.parent = folder.display().to_string(),
                (Picking::Parent, None) => {}
                (Picking::Project, _) => self.try_to_open(&folder),
            }
        }
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.set_max_width(640.0);
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            self.contents(ui);
                        });
                    });
                });
        });
    }

    fn contents(&mut self, ui: &mut Ui) {
        ui.add_space(40.0);
        ui.label(RichText::new("Narcoleptic").size(34.0).strong());
        ui.add_space(16.0);
        let mut chosen = None;
        ui.horizontal(|ui| {
            if ui
                .add(egui::Button::new("➕ New project").selected(self.new.is_some()))
                .clicked()
            {
                self.problem = None;
                self.new = match self.new {
                    Some(_) => None,
                    None => Some(NewProject {
                        name: "My game".into(),
                        parent: self.projects.display().to_string(),
                        start: Start::Basic,
                        pack: Pack::default(),
                        own_mix: false,
                        view: CameraView::FirstPerson,
                        players: 4,
                        gravity: Project::default().gravity,
                    }),
                };
            }
            let open = egui::Button::new("Open a project…");
            if ui.add_enabled(self.picker.is_none(), open).clicked() {
                self.problem = None;
                self.picking = Picking::Project;
                self.picker = Some(FolderPicker::open("Open a project", &self.projects));
            }
            if let Some(demo) = &self.demo
                && ui.button("Open the demo").clicked()
            {
                chosen = Some(demo.clone());
            }
        });
        if let Some(problem) = &self.problem {
            ui.add_space(6.0);
            ui.colored_label(ERROR, problem);
        }
        ui.add_space(16.0);
        if self.new.is_some() {
            self.new_project(ui);
            ui.add_space(20.0);
        }
        self.recent_projects(ui, &mut chosen);
        ui.add_space(20.0);
        ui.horizontal(|ui| {
            ui.label("Code editor for scripts");
            let edit = egui::TextEdit::singleline(&mut self.settings.code_editor)
                .hint_text("Automatic")
                .desired_width(180.0);
            if ui.add(edit).lost_focus() {
                self.save_settings();
            }
        })
        .response
        .on_hover_text("The name of a program, such as \"code\"");
        if let Some(folder) = chosen {
            self.try_to_open(&folder);
        }
    }

    fn new_project(&mut self, ui: &mut Ui) {
        let Some(new) = &mut self.new else { return };
        let mut pick = false;
        let mut choices = None;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let folder = Path::new(new.parent.trim()).join(file_name(&new.name));
            grid(ui, "new project", |ui| {
                row(ui, "Name", "", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut new.name).desired_width(300.0));
                });
                row(ui, "Where", "", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut new.parent).desired_width(300.0));
                    let choose = egui::Button::new("Choose…");
                    pick = ui.add_enabled(self.picker.is_none(), choose).clicked();
                });
                ui.label("Start with");
                ui.vertical(|ui| {
                    for (start, name, effect) in Start::ALL {
                        ui.radio_value(&mut new.start, start, name);
                        ui.weak(effect);
                        ui.add_space(4.0);
                    }
                });
                ui.end_row();
                ui.label("Languages");
                ui.vertical(|ui| choose_pack(ui, &mut new.pack, &mut new.own_mix));
                ui.end_row();
                let hint = "Where players see the game from";
                row(ui, "Camera", hint, |ui| {
                    ui.add_enabled_ui(new.start.has_a_choice_of_view(), |ui| {
                        for (view, name) in [
                            (CameraView::FirstPerson, "First person"),
                            (CameraView::ThirdPerson, "Third person"),
                            (CameraView::TopDown, "From above"),
                            (CameraView::Side, "From the side"),
                        ] {
                            ui.selectable_value(&mut new.view, view, name);
                        }
                    });
                });
                row(ui, "Players", "How many can play together", |ui| {
                    ui.add(egui::Slider::new(&mut new.players, 1..=MOST_PLAYERS));
                });
                row(ui, "Gravity", "", |ui| {
                    number(ui, &mut new.gravity, 0.0..=1000.0, " m/s²");
                    for (name, gravity) in [("Earth", 9.81), ("Moon", 1.62), ("None", 0.0)] {
                        ui.selectable_value(&mut new.gravity, gravity, name);
                    }
                });
            });
            ui.weak("You can change all of this later.");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let ready = !new.name.trim().is_empty() && folder.is_absolute();
                if ui.add_enabled(ready, egui::Button::new("Create")).clicked() {
                    choices = Some(Choices {
                        folder: folder.clone(),
                        name: new.name.clone(),
                        start: new.start,
                        pack: new.pack.clone(),
                        view: new.view,
                        players: new.players,
                        gravity: new.gravity,
                    });
                }
                ui.weak(folder.display().to_string());
            });
        });
        if pick {
            self.picking = Picking::Parent;
            self.picker = Some(FolderPicker::open("Where", Path::new(&new.parent)));
        }
        if let Some(choices) = choices {
            self.create(&choices);
        }
    }

    fn recent_projects(&mut self, ui: &mut Ui, chosen: &mut Option<PathBuf>) {
        ui.heading("Recent projects");
        ui.add_space(4.0);
        if self.recent.is_empty() {
            ui.weak("Projects you open appear here.");
        }
        let mut forget = None;
        for recent in &self.recent {
            ui.horizontal(|ui| {
                let forgets = ui.small_button("✖");
                if forgets
                    .on_hover_text("Remove from this list. The files stay")
                    .clicked()
                {
                    forget = Some(recent.folder.clone());
                }
                match &recent.name {
                    Some(name) => {
                        if ui.button(RichText::new(name).strong()).clicked() {
                            *chosen = Some(recent.folder.clone());
                        }
                    }
                    None => {
                        ui.weak("Missing");
                    }
                }
                ui.weak(recent.folder.display().to_string());
            });
        }
        if let Some(folder) = forget {
            self.settings.recent.retain(|other| *other != folder);
            self.save_settings();
            self.read_recent();
        }
    }
}

fn choose_pack(ui: &mut Ui, pack: &mut Pack, own_mix: &mut bool) {
    let mut offer = |ui: &mut Ui, offered: Pack, name: String| {
        let chosen = !*own_mix && *pack == offered;
        if ui.selectable_label(chosen, name).clicked() {
            *pack = offered;
            *own_mix = false;
        }
    };
    ui.horizontal(|ui| {
        for language in Language::ALL {
            offer(ui, language.into(), language.name().to_owned());
        }
    });
    for pairs in Pack::PAIRS.chunks(3) {
        ui.horizontal(|ui| {
            for &(world, rules) in pairs {
                let name = format!("{} + {}", world.name(), rules.name());
                offer(ui, Pack::pair(world, rules), name);
            }
        });
    }
    if ui.selectable_label(*own_mix, "Your own mix").clicked() {
        *own_mix = true;
    }
    if *own_mix {
        choose_languages(ui, pack);
    }
    ui.weak(pack.about());
}

impl Game for Shell {
    fn assets(&self) -> Rc<Assets> {
        match &self.editor {
            Some(editor) => editor.assets(),
            None => self.assets.clone(),
        }
    }

    fn tick(&mut self, world: &mut World, dt: f32) {
        if let Some(editor) = &mut self.editor {
            editor.tick(world, dt);
        }
    }

    fn take_input(&mut self, world: &mut World, dt: f32, input: &Input) {
        if let Some(editor) = &mut self.editor {
            editor.take_input(world, dt, input);
        }
    }

    fn update(&mut self, world: &mut World, dt: f32, alpha: f32) {
        if let Some(editor) = &mut self.editor {
            editor.update(world, dt, alpha);
        }
    }

    fn frame(&self, world: &World, alpha: f32) -> Frame {
        match &self.editor {
            Some(editor) => editor.frame(world, alpha),
            None => {
                let camera = FlyCamera::new(glam::Vec3::Y, glam::Vec3::NEG_Z, 0.9);
                Frame::new(camera.camera())
            }
        }
    }

    fn mouse(&self) -> Mouse {
        let editor = self.editor.as_ref();
        editor.map_or(Mouse::Drag, |editor| editor.mouse())
    }

    fn screen_ui(&mut self, world: &mut World, ui: &mut Ui) {
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.wants_start_screen())
        {
            self.editor = None;
            *world = World::new();
            self.read_recent();
        }
        let editing = self.editor.is_some();
        match &mut self.editor {
            Some(editor) => editor.screen_ui(world, ui),
            None => self.start_screen(ui),
        }
        if !editing && self.editor.is_some() {
            *world = World::new();
        }
    }

    fn debug_ui(&mut self, world: &mut World, ui: &mut Ui) {
        if let Some(editor) = &mut self.editor {
            editor.debug_ui(world, ui);
        }
    }

    fn pointer_in_view(&self) -> Option<bool> {
        match &self.editor {
            Some(editor) => editor.pointer_in_view(),
            None => Some(false),
        }
    }

    fn title(&self) -> Option<String> {
        match &self.editor {
            Some(editor) => editor.title(),
            None => Some("Narcoleptic editor".into()),
        }
    }

    fn may_close(&mut self) -> bool {
        self.editor.as_mut().is_none_or(|editor| editor.may_close())
    }

    fn wants_to_close(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|editor| editor.wants_to_close())
    }
}
