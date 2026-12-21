use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use narcoleptic_script::{Language, Mix, Pack};
use serde::{Deserialize, Serialize};

pub const PROJECT_FILE: &str = "project.ron";
pub const GAME_FOLDER: &str = "game";
pub const MOST_PLAYERS: u32 = 32;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Project {
    pub name: String,
    pub first_scene: String,
    pub language: Language,
    #[serde(skip_serializing_if = "Mix::is_empty")]
    pub other_languages: Mix,
    pub players: u32,
    pub gravity: f32,
    pub reach: f32,
    pub lowest_player: f32,
    pub lowest_object: f32,
    pub free_camera: bool,
    pub sounds: Sounds,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sounds {
    pub step: String,
    pub jump: String,
    pub land: String,
    pub impact: String,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            name: "Narcoleptic".into(),
            first_scene: "main.scene.ron".into(),
            language: Language::Luau,
            other_languages: Mix::new(),
            players: 8,
            gravity: 9.81,
            reach: 2.5,
            lowest_player: -20.0,
            lowest_object: -100.0,
            free_camera: false,
            sounds: Sounds::default(),
        }
    }
}

impl Project {
    pub fn parse(text: &str) -> Result<Self> {
        let project: Self = ron::from_str(text)?;
        project.check()?;
        Ok(project)
    }

    pub fn write(&self) -> Result<String> {
        self.check()?;
        let style = ron::ser::PrettyConfig::new().new_line("\n");
        Ok(ron::ser::to_string_pretty(self, style)? + "\n")
    }

    pub fn load(folder: &Path) -> Result<Self> {
        let path = folder.join(PROJECT_FILE);
        fs::read_to_string(&path)
            .map_err(Into::into)
            .and_then(|text| Self::parse(&text))
            .with_context(|| format!("could not open {}", path.display()))
    }

    pub fn save(&self, folder: &Path) -> Result<()> {
        write_whole(&folder.join(PROJECT_FILE), &self.write()?)
    }

    pub fn check(&self) -> Result<()> {
        ensure!(!self.name.trim().is_empty(), "the project needs a name");
        ensure!(
            (1..=MOST_PLAYERS).contains(&self.players),
            "players has to be between 1 and {MOST_PLAYERS}"
        );
        for (name, number, range) in [
            ("gravity", self.gravity, 0.0..=1000.0),
            ("reach", self.reach, 0.0..=1000.0),
            ("lowest_player", self.lowest_player, -1e6..=1e6),
            ("lowest_object", self.lowest_object, -1e6..=1e6),
        ] {
            ensure!(
                range.contains(&number),
                "{name} has to be between {} and {}",
                range.start(),
                range.end()
            );
        }
        Ok(())
    }

    pub fn pack(&self) -> Pack {
        Pack::new(self.language, self.other_languages.clone())
    }

    pub fn set_pack(&mut self, pack: &Pack) {
        self.language = pack.main();
        self.other_languages = pack.mix().clone();
    }

    pub fn stamp(&self) -> u32 {
        crc32fast::hash(format!("{} {}", self.name, self.gravity).as_bytes())
    }
}

pub fn write_whole(path: &Path, text: &str) -> Result<()> {
    let partial = path.with_added_extension(format!("{}.tmp", std::process::id()));
    fs::write(&partial, text)
        .and_then(|()| fs::rename(&partial, path))
        .with_context(|| format!("could not save {}", path.display()))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Opened {
    pub folder: PathBuf,
    pub project: Project,
    pub scene: PathBuf,
}

impl Opened {
    pub fn open(path: &Path) -> Result<Self> {
        if path.is_dir() || path.file_name().is_some_and(|name| name == PROJECT_FILE) {
            let folder = if path.is_dir() {
                path.to_owned()
            } else {
                parent(path)
            };
            let project = Project::load(&folder)?;
            return Ok(Self {
                scene: folder.join(&project.first_scene),
                folder,
                project,
            });
        }
        let folder = parent(path);
        let project = if folder.join(PROJECT_FILE).exists() {
            Project::load(&folder)?
        } else {
            Project {
                free_camera: true,
                ..Default::default()
            }
        };
        Ok(Self {
            folder,
            project,
            scene: path.to_owned(),
        })
    }

    pub fn open_or_default(path: Option<&Path>) -> Result<Self> {
        match path {
            Some(path) => Self::open(path),
            None => Self::open(&default_folder()?),
        }
    }
}

fn parent(path: &Path) -> PathBuf {
    match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder.to_owned(),
        _ => PathBuf::from("."),
    }
}

pub fn exported_game() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    let folder = program.parent()?.join(GAME_FOLDER);
    folder.join(PROJECT_FILE).exists().then_some(folder)
}

pub fn default_folder() -> Result<PathBuf> {
    if let Some(folder) = exported_game() {
        return Ok(folder);
    }
    for folder in [".", "demo"] {
        if Path::new(folder).join(PROJECT_FILE).exists() {
            return Ok(folder.into());
        }
    }
    bail!("there is no project here. Give the folder of one, such as \"demo\"")
}

#[cfg(test)]
mod tests {
    use narcoleptic_script::Part;

    use super::*;

    #[test]
    fn settings_survive_saving() {
        let project = Project {
            name: "Moon \"base\" ü".into(),
            gravity: 1.62,
            language: Language::Cpp,
            other_languages: [(Part::Menus, Language::Python)].into(),
            sounds: Sounds {
                step: "sounds/step.wav".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(Project::parse(&project.write().unwrap()).unwrap(), project);
    }

    #[test]
    fn missing_settings_get_their_default_and_mistakes_are_found() {
        let project = Project::parse("(name: \"Small\", players: 2)").unwrap();
        assert_eq!((project.players, project.gravity), (2, 9.81));
        assert!(!project.write().unwrap().contains("other_languages"));
        let mixed = Project::parse("(language: Luau, other_languages: {Movement: Rust})");
        let pack = mixed.unwrap().pack();
        assert_eq!(pack.language(Part::Movement), Language::Rust);
        assert_eq!(pack.language(Part::Enemies), Language::Luau);
        for wrong in [
            "(name: \" \")",
            "(players: 0)",
            "(players: 33)",
            "(gravity: -1.0)",
            "(gravity: inf)",
            "(reach: NaN)",
            "(grafity: 1.0)",
            "(language: Fortran)",
            "(other_languages: {Weather: Rust})",
        ] {
            assert!(Project::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn projects_scenes_and_lonely_files_can_be_opened() {
        let folder =
            std::env::temp_dir().join(format!("narcoleptic-project-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let alone = Opened::open(&folder.join("a.scene.ron")).unwrap();
        assert!(alone.project.free_camera && alone.folder == folder);
        assert!(Opened::open(&folder).is_err());
        let project = Project {
            name: "Test".into(),
            ..Default::default()
        };
        project.save(&folder).unwrap();
        for path in [folder.clone(), folder.join(PROJECT_FILE)] {
            let opened = Opened::open(&path).unwrap();
            assert_eq!(opened.scene, folder.join("main.scene.ron"));
            assert_eq!(opened.project, project);
        }
        let scene = folder.join("other.scene.ron");
        let opened = Opened::open(&scene).unwrap();
        assert!(opened.scene == scene && opened.project == project);
        assert_eq!(
            Opened::open(Path::new("x.glb")).unwrap().folder,
            Path::new(".")
        );
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn different_rules_have_different_stamps() {
        let project = Project::default();
        let heavy = Project {
            gravity: 20.0,
            ..project.clone()
        };
        assert_ne!(project.stamp(), heavy.stamp());
        let quiet = Project {
            players: 2,
            ..project.clone()
        };
        assert_eq!(project.stamp(), quiet.stamp());
    }
}
