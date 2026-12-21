use std::{
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, channel},
    thread,
};

use narcoleptic_physics::{MOST_BUTTONS, MOST_STICKS};
use narcoleptic_project::{MOST_PLAYERS, Project};
use narcoleptic_runtime::{
    ButtonSource, Controls, Input, KeyCode, MouseButton, StickSource,
    egui::{self, Color32, ComboBox, DragValue, RichText, Ui},
    key_name,
};
use narcoleptic_script::{Language, Pack, Part};
use player::DEFAULT_CONTROLS;

use crate::{
    export::{Order, System, export},
    files::Files,
    inspector::words,
    launch::FolderPicker,
};

pub const ERROR: Color32 = Color32::from_rgb(255, 110, 100);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Page {
    Game,
    Sounds,
    Controls,
}

#[derive(Debug, Clone, PartialEq)]
enum Waiting {
    Button(String),
    Stick(String, usize, usize),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Answer {
    Save,
    Cancel,
}

pub struct SettingsForm {
    pub project: Project,
    pub controls: Controls,
    pub problem: Option<String>,
    page: Page,
    waiting: Option<Waiting>,
    new_action: String,
}

pub fn choose_language(ui: &mut Ui, language: &mut Language) {
    ComboBox::from_id_salt("language")
        .selected_text(language.name())
        .show_ui(ui, |ui| {
            for other in Language::ALL {
                ui.selectable_value(language, other, other.name())
                    .on_hover_text(other.about());
            }
        });
}

pub fn choose_languages(ui: &mut Ui, pack: &mut Pack) {
    egui::Grid::new("languages")
        .num_columns(3)
        .spacing([10.0, 4.0])
        .show(ui, |ui| {
            for part in Part::ALL {
                let mut language = pack.language(part);
                ui.label(part.name());
                ui.push_id(part, |ui| choose_language(ui, &mut language));
                ui.weak(part.about());
                ui.end_row();
                if language != pack.language(part) {
                    pack.set(part, language);
                }
            }
        });
}

impl SettingsForm {
    pub fn new(project: Project, controls: Controls) -> Self {
        Self {
            project,
            controls,
            problem: None,
            page: Page::Game,
            waiting: None,
            new_action: String::new(),
        }
    }

    pub fn take_input(&mut self, input: &Input) {
        if let Some(source) = input.newly_pressed() {
            self.take_source(source);
        }
    }

    #[cfg(test)]
    pub fn wait_for_button(&mut self, action: &str) {
        self.waiting = Some(Waiting::Button(action.to_owned()));
    }

    #[cfg(test)]
    pub fn wait_for_stick(&mut self, action: &str, index: usize, side: usize) {
        self.waiting = Some(Waiting::Stick(action.to_owned(), index, side));
    }

    pub fn take_source(&mut self, source: ButtonSource) {
        let Some(waiting) = &self.waiting else { return };
        let key = match source {
            ButtonSource::Key(KeyCode::Escape) => {
                self.waiting = None;
                return;
            }
            ButtonSource::Key(KeyCode::F1 | KeyCode::F11) => return,
            ButtonSource::Key(key) => Some(key),
            _ => None,
        };
        match waiting {
            Waiting::Button(action) => {
                let sources = self.controls.buttons.entry(action.clone()).or_default();
                if !sources.contains(&source) {
                    sources.push(source);
                }
            }
            Waiting::Stick(action, index, side) => {
                let Some(key) = key else { return };
                let sources = self.controls.sticks.get_mut(action);
                if let Some(StickSource::Keys {
                    up,
                    left,
                    down,
                    right,
                }) = sources.and_then(|sources| sources.get_mut(*index))
                {
                    *[up, left, down, right][*side] = key;
                }
            }
        }
        self.waiting = None;
    }

    pub fn show(&mut self, context: &egui::Context, files: &Files) -> Option<Answer> {
        let mut answer = None;
        let response = egui::Modal::new(egui::Id::unique("project settings")).show(context, |ui| {
            ui.set_width(610.0);
            ui.heading("Project settings");
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                for (page, name) in [
                    (Page::Game, "Game"),
                    (Page::Sounds, "Sounds"),
                    (Page::Controls, "Controls"),
                ] {
                    if ui.selectable_value(&mut self.page, page, name).clicked() {
                        self.waiting = None;
                    }
                }
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(420.0)
                .auto_shrink([false, true])
                .show(ui, |ui| match self.page {
                    Page::Game => self.game(ui, files),
                    Page::Sounds => self.sounds(ui, files),
                    Page::Controls => self.controls(ui),
                });
            ui.add_space(6.0);
            let problem = self.project.check().err().map(|error| error.to_string());
            if let Some(problem) = problem.as_ref().or(self.problem.as_ref()) {
                ui.colored_label(ERROR, problem);
            }
            ui.horizontal(|ui| {
                let save = egui::Button::new("Save");
                if ui.add_enabled(problem.is_none(), save).clicked() {
                    answer = Some(Answer::Save);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(Answer::Cancel);
                }
            });
        });
        let escaped = response.should_close() && !response.backdrop_response.clicked();
        if escaped && self.waiting.is_none() && answer.is_none() {
            answer = Some(Answer::Cancel);
        }
        answer
    }

    fn game(&mut self, ui: &mut Ui, files: &Files) {
        let project = &mut self.project;
        grid(ui, "game", |ui| {
            row(
                ui,
                "Name",
                "The title of the window and of exported games",
                |ui| {
                    ui.text_edit_singleline(&mut project.name);
                },
            );
            row(ui, "First scene", "Where the game starts", |ui| {
                choose(ui, "scene", &mut project.first_scene, &files.scenes, false);
            });
            let hint = "What new scripts are written in. The others stay as they are";
            ui.label("Languages").on_hover_text(hint);
            let mut pack = project.pack();
            ui.vertical(|ui| choose_languages(ui, &mut pack));
            project.set_pack(&pack);
            ui.end_row();
            row(ui, "Players", "How many can play together", |ui| {
                ui.add(DragValue::new(&mut project.players).range(1..=MOST_PLAYERS));
            });
            row(ui, "Gravity", "9.81 on Earth, 1.62 on the Moon", |ui| {
                number(ui, &mut project.gravity, 0.0..=1000.0, " m/s²");
            });
            row(ui, "Reach", "How far away players can use things", |ui| {
                number(ui, &mut project.reach, 0.0..=1000.0, " m");
            });
            let fall = "Players who fall below this height start again";
            row(ui, "Lowest player", fall, |ui| {
                number(ui, &mut project.lowest_player, -1e6..=1e6, " m");
            });
            let lost = "Physics objects that fall below this height are removed";
            row(ui, "Lowest object", lost, |ui| {
                number(ui, &mut project.lowest_object, -1e6..=1e6, " m");
            });
            let fly = "Players can leave their character and look around, for testing";
            row(ui, "Free camera", fly, |ui| {
                ui.checkbox(&mut project.free_camera, "");
            });
        });
    }

    fn sounds(&mut self, ui: &mut Ui, files: &Files) {
        let sounds = &mut self.project.sounds;
        grid(ui, "sounds", |ui| {
            for (name, hint, file) in [
                ("Step", "While someone walks", &mut sounds.step),
                ("Jump", "When someone jumps", &mut sounds.jump),
                ("Land", "When someone lands", &mut sounds.land),
                ("Impact", "When objects hit each other", &mut sounds.impact),
            ] {
                row(ui, name, hint, |ui| {
                    choose(ui, name, file, &files.sounds, true);
                });
            }
        });
    }

    fn controls(&mut self, ui: &mut Ui) {
        let Self {
            controls,
            waiting,
            new_action,
            ..
        } = self;
        let mut gone = None;
        let pressing = "Press a key…";
        grid(ui, "controls", |ui| {
            for (action, sources) in &mut controls.buttons {
                action_row(ui, action, &mut gone, |ui| {
                    let mut removed = None;
                    for (i, source) in sources.iter().enumerate() {
                        let button = ui.small_button(format!("{} ✖", source.name()));
                        if button.on_hover_text("Remove").clicked() {
                            removed = Some(i);
                        }
                    }
                    if let Some(i) = removed {
                        sources.remove(i);
                    }
                    if *waiting == Some(Waiting::Button(action.clone())) {
                        ui.strong(pressing);
                        return;
                    }
                    ui.menu_button("➕", |ui| {
                        if ui.button("Key or gamepad button").clicked() {
                            *waiting = Some(Waiting::Button(action.clone()));
                            ui.close();
                        }
                        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
                            let source = ButtonSource::Mouse(button);
                            if !sources.contains(&source) && ui.button(source.name()).clicked() {
                                sources.push(source);
                                ui.close();
                            }
                        }
                    });
                });
            }
            for (action, sources) in &mut controls.sticks {
                action_row(ui, action, &mut gone, |ui| {
                    for (i, source) in sources.iter().enumerate() {
                        let StickSource::Keys {
                            up,
                            left,
                            down,
                            right,
                        } = source
                        else {
                            continue;
                        };
                        for (side, (name, key)) in
                            [("up", up), ("left", left), ("down", down), ("right", right)]
                                .into_iter()
                                .enumerate()
                        {
                            let this = Waiting::Stick(action.clone(), i, side);
                            if waiting.as_ref() == Some(&this) {
                                ui.strong(pressing);
                            } else if ui
                                .small_button(key_name(*key))
                                .on_hover_text(format!("Change the key for {name}"))
                                .clicked()
                            {
                                *waiting = Some(this);
                            }
                        }
                    }
                    for (stick, name) in [
                        (StickSource::LeftStick, "Left stick"),
                        (StickSource::RightStick, "Right stick"),
                    ] {
                        let mut on = sources.contains(&stick);
                        if ui.checkbox(&mut on, name).changed() {
                            sources.retain(|source| *source != stick);
                            if on {
                                sources.push(stick);
                            }
                        }
                    }
                });
            }
            row(ui, "Mouse speed", "", |ui| {
                let speed = DragValue::new(&mut controls.mouse_sensitivity);
                ui.add(speed.speed(0.00002).range(0.0001..=0.05).max_decimals(5));
            });
            row(ui, "Stick speed", "", |ui| {
                number(ui, &mut controls.stick_speed, 0.1..=20.0, "");
            });
            row(
                ui,
                "Dead zone",
                "How far a stick moves without effect",
                |ui| {
                    let zone = DragValue::new(&mut controls.dead_zone);
                    ui.add(zone.speed(0.005).range(0.0..=0.9));
                },
            );
            row(ui, "Invert up and down", "", |ui| {
                ui.checkbox(&mut controls.invert_y, "");
            });
        });
        if let Some(action) = gone {
            controls.buttons.remove(&action);
            controls.sticks.remove(&action);
            *waiting = None;
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let edit = egui::TextEdit::singleline(new_action).hint_text("New action");
            ui.add(edit.desired_width(160.0));
            let name = new_action.trim().to_owned();
            let free = !controls.buttons.contains_key(&name)
                && !controls.sticks.contains_key(&name)
                && is_action(&name);
            let hint = "Small letters, digits and _. Scripts use this name";
            let button = egui::Button::new("Add a button");
            let room = controls.buttons.len() < MOST_BUTTONS;
            let added = ui.add_enabled(free && room, button).on_hover_text(hint);
            if added.clicked() {
                controls.buttons.insert(name.clone(), Vec::new());
                new_action.clear();
            }
            let stick = egui::Button::new("Add a direction");
            let room = controls.sticks.len() <= MOST_STICKS;
            let added = ui.add_enabled(free && room, stick).on_hover_text(hint);
            if added.clicked() {
                let keys = StickSource::Keys {
                    up: KeyCode::ArrowUp,
                    left: KeyCode::ArrowLeft,
                    down: KeyCode::ArrowDown,
                    right: KeyCode::ArrowRight,
                };
                controls.sticks.insert(name, vec![keys]);
                new_action.clear();
            }
        });
        ui.add_space(6.0);
        if ui.button("Use the default controls").clicked()
            && let Ok(default) = Controls::parse(DEFAULT_CONTROLS)
        {
            *controls = default;
            *waiting = None;
        }
    }
}

const BUILT_IN: [&str; 8] = ["fly", "down", "jump", "look", "move", "run", "up", "use"];

fn is_action(name: &str) -> bool {
    let fits = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    (1..=40).contains(&name.len()) && name.chars().all(fits)
}

fn action_row(
    ui: &mut Ui,
    action: &str,
    gone: &mut Option<String>,
    contents: impl FnOnce(&mut Ui),
) {
    row(
        ui,
        &words(action),
        &format!("\"{action}\" in scripts"),
        |ui| {
            contents(ui);
            if !BUILT_IN.contains(&action) && ui.small_button("Remove").clicked() {
                *gone = Some(action.to_owned());
            }
        },
    );
}

pub fn grid(ui: &mut Ui, name: &str, contents: impl FnOnce(&mut Ui)) {
    egui::Grid::new(name)
        .num_columns(2)
        .min_col_width(130.0)
        .spacing([12.0, 8.0])
        .show(ui, contents);
}

pub fn row(ui: &mut Ui, name: &str, hint: &str, contents: impl FnOnce(&mut Ui)) {
    let label = ui.label(name);
    if !hint.is_empty() {
        label.on_hover_text(hint);
    }
    ui.horizontal_wrapped(contents);
    ui.end_row();
}

pub fn number(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    unit: &str,
) -> egui::Response {
    ui.add(DragValue::new(value).speed(0.05).range(range).suffix(unit))
}

fn choose(ui: &mut Ui, name: &str, value: &mut String, choices: &[String], optional: bool) {
    let shown = match value.as_str() {
        "" => RichText::new("None").weak(),
        _ if choices.contains(value) => RichText::new(value.as_str()),
        _ => RichText::new(format!("{value} is missing")).color(ERROR),
    };
    ComboBox::from_id_salt(name)
        .selected_text(shown)
        .width(260.0)
        .show_ui(ui, |ui| {
            if optional {
                ui.selectable_value(value, String::new(), "None");
            }
            for choice in choices {
                ui.selectable_value(value, choice.clone(), choice);
            }
        });
}

enum News {
    Line(String),
    Done(Result<Vec<PathBuf>, String>),
}

pub struct ExportForm {
    pub open: bool,
    to: String,
    systems: [bool; 2],
    server: bool,
    picker: Option<FolderPicker>,
    running: Option<Receiver<News>>,
    line: String,
    done: Option<Result<Vec<PathBuf>, String>>,
}

pub enum ExportAnswer {
    Start(Order),
    Show(PathBuf),
}

impl ExportForm {
    pub fn new(to: &Path) -> Self {
        Self {
            open: true,
            to: to.display().to_string(),
            systems: System::ALL.map(|system| system == System::here()),
            server: false,
            picker: None,
            running: None,
            line: String::new(),
            done: None,
        }
    }

    pub fn start(&mut self, order: Order) {
        let (sender, receiver) = channel();
        self.running = Some(receiver);
        self.done = None;
        self.line = "Starting".into();
        thread::spawn(move || {
            let lines = sender.clone();
            let say = move |line: String| {
                let _ = lines.send(News::Line(line));
            };
            let result = export(&order, &say).map_err(|error| format!("{error:#}"));
            let _ = sender.send(News::Done(result));
        });
    }

    pub fn poll(&mut self) -> Option<Result<(), String>> {
        if let Some(folder) = FolderPicker::poll(&mut self.picker) {
            self.to = folder.display().to_string();
        }
        let news: Vec<News> = self.running.as_ref()?.try_iter().collect();
        for news in news {
            match news {
                News::Line(line) => self.line = line,
                News::Done(result) => {
                    self.running = None;
                    let summary = result.as_ref().map(|_| ()).map_err(Clone::clone);
                    self.done = Some(result);
                    return Some(summary);
                }
            }
        }
        None
    }

    pub fn progress(&self) -> Option<&str> {
        self.running.as_ref().map(|_| self.line.as_str())
    }

    pub fn show(
        &mut self,
        context: &egui::Context,
        project: &Path,
        unsaved: bool,
    ) -> Option<ExportAnswer> {
        let mut answer = None;
        let mut close = false;
        let response = egui::Modal::new(egui::Id::unique("export")).show(context, |ui| {
            ui.set_width(610.0);
            ui.heading("Export the game");
            ui.label("Makes a folder that runs on its own, without the editor.");
            ui.add_space(6.0);
            let free = self.running.is_none();
            ui.add_enabled_ui(free, |ui| {
                grid(ui, "export", |ui| {
                    row(ui, "For", "", |ui| {
                        for (on, system) in self.systems.iter_mut().zip(System::ALL) {
                            ui.checkbox(on, system.name());
                        }
                    });
                    let hint = "A program without a window that others can join";
                    row(ui, "Dedicated server", hint, |ui| {
                        ui.checkbox(&mut self.server, "Include it");
                    });
                    row(ui, "Folder", "", |ui| {
                        let edit = egui::TextEdit::singleline(&mut self.to).desired_width(290.0);
                        ui.add(edit);
                        let choose = egui::Button::new("Choose…");
                        if ui.add_enabled(self.picker.is_none(), choose).clicked() {
                            let start = Path::new(&self.to);
                            self.picker = Some(FolderPicker::open("Export to", start));
                        }
                    });
                });
            });
            ui.add_space(6.0);
            if !free {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(&self.line);
                });
            }
            match &self.done {
                Some(Ok(folders)) => {
                    for folder in folders {
                        ui.horizontal(|ui| {
                            ui.label(format!("✔ {}", folder.display()));
                            if ui.small_button("Show").clicked() {
                                answer = Some(ExportAnswer::Show(folder.clone()));
                            }
                        });
                    }
                }
                Some(Err(problem)) => {
                    egui::ScrollArea::vertical()
                        .max_height(200.0)
                        .show(ui, |ui| ui.colored_label(ERROR, problem));
                }
                None => {}
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let ready = free && self.systems.contains(&true) && !self.to.trim().is_empty();
                let name = if unsaved { "Save and export" } else { "Export" };
                if ui.add_enabled(ready, egui::Button::new(name)).clicked() {
                    let chosen = self.systems.iter().zip(System::ALL);
                    answer = Some(ExportAnswer::Start(Order {
                        project: project.to_owned(),
                        to: PathBuf::from(self.to.trim()),
                        systems: chosen.filter(|(on, _)| **on).map(|(_, s)| s).collect(),
                        server: self.server,
                    }));
                }
                let name = if free {
                    "Close"
                } else {
                    "Continue in the background"
                };
                close = ui.button(name).clicked();
            });
        });
        if close || response.should_close() {
            self.open = false;
        }
        answer
    }
}
