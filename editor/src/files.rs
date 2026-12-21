use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use narcoleptic_assets::{Assets, SHAPES};
use narcoleptic_runtime::egui::{self, Ui};
use narcoleptic_script::{Language, Side, is_script};

const REFRESH: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Model(String),
    Mesh(String, String),
    Sound(String),
    Script(String),
    Scene(String),
}

impl Item {
    fn name(&self) -> &str {
        match self {
            Self::Mesh(_, mesh) => mesh,
            Self::Model(file) | Self::Sound(file) | Self::Script(file) | Self::Scene(file) => file,
        }
    }
}

pub enum FileAction {
    Open(Item),
    Edit(String),
    NewScript,
}

pub struct Files {
    assets: Rc<Assets>,
    pub models: Vec<String>,
    pub sounds: Vec<String>,
    pub scripts: Vec<String>,
    pub scenes: Vec<String>,
    read: Instant,
}

impl Files {
    pub fn new(assets: Rc<Assets>) -> Self {
        let mut files = Self {
            assets,
            models: Vec::new(),
            sounds: Vec::new(),
            scripts: Vec::new(),
            scenes: Vec::new(),
            read: Instant::now(),
        };
        files.read();
        files
    }

    pub fn refresh(&mut self) -> bool {
        let due = self.read.elapsed() > REFRESH;
        if due {
            self.read();
        }
        due
    }

    pub fn read(&mut self) {
        self.read = Instant::now();
        let files = match self.assets.files() {
            Ok(files) => files,
            Err(error) => {
                log::error!("could not list the files: {error:#}");
                return;
            }
        };
        let with = |endings: &[&str]| {
            let fits = |file: &&String| endings.iter().any(|ending| file.ends_with(ending));
            files.iter().filter(fits).cloned().collect::<Vec<_>>()
        };
        self.models = with(&[".glb", ".gltf"]);
        self.sounds = with(&[".wav", ".ogg"]);
        self.scripts = files
            .iter()
            .filter(|file| is_script(file))
            .cloned()
            .collect();
        self.scenes = with(&[".scene.ron"]);
        self.scenes.retain(|scene| !scene.contains('/'));
        self.models.insert(0, SHAPES.to_owned());
    }

    pub fn meshes(&self, model: &str) -> Vec<String> {
        let model = if model.is_empty() {
            None
        } else {
            self.assets.model(model)
        };
        let meshes = model.iter().flat_map(|model| &model.meshes);
        meshes.map(|mesh| mesh.name.clone()).collect()
    }

    pub fn show(&self, ui: &mut Ui) -> Option<FileAction> {
        let mut action = None;
        let mut entry = |ui: &mut Ui, item: Item, hint: &str| {
            let label = egui::Button::selectable(false, item.name())
                .sense(egui::Sense::click_and_drag())
                .truncate();
            let response = ui.add(label).on_hover_text(hint);
            if !matches!(item, Item::Scene(_)) {
                response.dnd_set_drag_payload(item.clone());
                if response.dragged() {
                    ui.set_cursor_icon(egui::CursorIcon::Grabbing);
                }
            }
            if response.double_clicked() {
                action = Some(match item {
                    Item::Script(file) => FileAction::Edit(file),
                    item => FileAction::Open(item),
                });
            }
        };
        let mut new_script = false;
        let add = "Drag into the view, or double-click to add";
        ui.horizontal_wrapped(|ui| {
            ui.weak("Drag things into the view, or double-click them.");
        });
        section(ui, "Scenes", |ui| {
            for file in &self.scenes {
                entry(ui, Item::Scene(file.clone()), "Double-click to open");
            }
        });
        section(ui, "Models", |ui| {
            for file in &self.models {
                let title = if file == SHAPES { "Basic shapes" } else { file };
                egui::CollapsingHeader::new(title)
                    .id_salt(file)
                    .default_open(file == SHAPES)
                    .show(ui, |ui| {
                        if file != SHAPES {
                            entry(ui, Item::Model(file.clone()), add);
                            ui.separator();
                        }
                        for mesh in self.meshes(file) {
                            entry(ui, Item::Mesh(file.clone(), mesh), add);
                        }
                    });
            }
        });
        section(ui, "Scripts", |ui| {
            for file in &self.scripts {
                let hint = "Drag onto an object to add it there, or double-click to edit";
                entry(ui, Item::Script(file.clone()), hint);
            }
            new_script = ui.small_button("➕ New script…").clicked();
        });
        section(ui, "Sounds", |ui| {
            for file in &self.sounds {
                entry(ui, Item::Sound(file.clone()), add);
            }
        });
        if new_script {
            action = Some(FileAction::NewScript);
        }
        action
    }
}

fn section(ui: &mut Ui, title: &str, contents: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(egui::RichText::new(title).strong())
        .default_open(title == "Models")
        .show(ui, contents);
}

pub fn scene_file(name: &str) -> Option<String> {
    named(name, ".scene.ron")
}

pub fn script_file(name: &str, side: Side, language: Language) -> Option<String> {
    let name = name.trim();
    let name = match name.rsplit_once('.') {
        Some((start, _)) if Language::of(name).is_some() => start,
        _ => name,
    };
    let name = name.trim_end_matches(".client").trim_end_matches(".move");
    let ending = language.file("", side);
    Some(format!("scripts/{}", named(name, &ending)?))
}

fn named(name: &str, ending: &str) -> Option<String> {
    let name = name.trim();
    let name = name.strip_suffix(ending).unwrap_or(name);
    let allowed = |c: char| c.is_alphanumeric() || " -_().".contains(c);
    let fits = !name.is_empty() && !name.starts_with('.') && name.chars().all(allowed);
    fits.then(|| format!("{name}{ending}"))
}
