mod game;

use std::path::PathBuf;

pub use game::{GameEvent, GameServer, Spin, ToGame, rules};

use narcoleptic_ecs::Registry;
use narcoleptic_project::Project;

pub fn registry() -> Registry {
    let mut registry = Registry::default();
    narcoleptic_scene::register_components(&mut registry);
    narcoleptic_physics::register_components(&mut registry);
    registry.register::<Spin>();
    registry
}

pub fn data_folder() -> PathBuf {
    let variable = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let base = if cfg!(windows) {
        variable("APPDATA")
    } else {
        variable("XDG_DATA_HOME").or_else(|| Some(variable("HOME")?.join(".local/share")))
    };
    base.unwrap_or_default().join("narcoleptic")
}

pub fn saves_folder(project: &Project) -> PathBuf {
    let name: String = project
        .name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "-_ ".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    data_folder().join("saves").join(name.trim())
}
