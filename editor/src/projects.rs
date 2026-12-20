use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use glam::{Quat, Vec3};
use narcoleptic_assets::SHAPES;
use narcoleptic_physics::{BodyKind, Collider, ColliderShape, RigidBody};
use narcoleptic_project::{PROJECT_FILE, Project, Sounds};
use narcoleptic_scene::{
    Data, Datum, MeshRenderer, SavedEntity, SavedScene, Scripts, Transform, write_scene,
};
use narcoleptic_script::definitions;
use player::DEFAULT_CONTROLS;
use server::{Spin, registry};

use crate::templates::{Parts, Template, new_scene};

pub const TYPES_FILE: &str = ".narcoleptic/types.d.luau";
pub const NEW_SCRIPT: &str = include_str!("../starts/common/script.luau");

const SOUNDS: [(&str, &[u8]); 4] = [
    (
        "sounds/step.wav",
        include_bytes!("../../demo/sounds/step.wav"),
    ),
    (
        "sounds/jump.wav",
        include_bytes!("../../demo/sounds/jump.wav"),
    ),
    (
        "sounds/land.wav",
        include_bytes!("../../demo/sounds/land.wav"),
    ),
    (
        "sounds/impact.wav",
        include_bytes!("../../demo/sounds/impact.wav"),
    ),
];

const COIN_FILES: [(&str, &[u8]); 4] = [
    (
        "sounds/coin.wav",
        include_bytes!("../../demo/sounds/coin.wav"),
    ),
    (
        "scripts/coin.luau",
        include_bytes!("../starts/coins/coin.luau"),
    ),
    (
        "scripts/platform.luau",
        include_bytes!("../starts/coins/platform.luau"),
    ),
    (
        "scripts/score.client.luau",
        include_bytes!("../starts/coins/score.client.luau"),
    ),
];

const EDITOR_FILES: [(&str, &str); 3] = [
    (".gitignore", ".cooked/\n.narcoleptic/\n"),
    (".luaurc", "{\n    \"languageMode\": \"nocheck\"\n}\n"),
    (
        ".vscode/settings.json",
        include_str!("../../demo/.vscode/settings.json"),
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    FirstPerson,
    Coins,
    Empty,
}

impl Start {
    pub const ALL: [(Self, &str, &str); 3] = [
        (
            Self::FirstPerson,
            "First person",
            "A floor, a sun, a sky and a player to walk around with",
        ),
        (
            Self::Coins,
            "Small game",
            "Coins to collect, moving platforms and the scripts for them",
        ),
        (
            Self::Empty,
            "Empty",
            "Only a sun and a sky. You fly through it, until you add a player start",
        ),
    ];

    fn scene(self) -> SavedScene {
        match self {
            Self::FirstPerson => new_scene(),
            Self::Coins => coins(),
            Self::Empty => numbered([
                Template::Sky.build(Vec3::ZERO),
                Template::Sun.build(Vec3::ZERO),
            ]),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Choices {
    pub folder: PathBuf,
    pub name: String,
    pub start: Start,
    pub players: u32,
    pub gravity: f32,
}

pub fn create(choices: &Choices) -> Result<()> {
    let folder = &choices.folder;
    let project = Project {
        name: choices.name.trim().to_owned(),
        players: choices.players,
        gravity: choices.gravity,
        sounds: Sounds {
            step: SOUNDS[0].0.into(),
            jump: SOUNDS[1].0.into(),
            land: SOUNDS[2].0.into(),
            impact: SOUNDS[3].0.into(),
        },
        ..Default::default()
    };
    project.check()?;
    ensure!(folder.is_absolute(), "choose a folder for the project");
    if let Ok(mut entries) = fs::read_dir(folder)
        && entries.next().is_some()
    {
        bail!("{} isn't empty. Choose another name", folder.display());
    }
    let scene = write_scene(&choices.start.scene(), &registry())?;
    let mut files: Vec<(&str, &[u8])> = vec![
        (&project.first_scene, scene.as_bytes()),
        ("controls.ron", DEFAULT_CONTROLS.as_bytes()),
    ];
    files.extend(SOUNDS);
    files.extend(EDITOR_FILES.map(|(file, text)| (file, text.as_bytes())));
    if choices.start == Start::Coins {
        files.extend(COIN_FILES);
    }
    fs::create_dir_all(folder.join("scripts"))
        .with_context(|| format!("could not create {}", folder.display()))?;
    for (file, contents) in files {
        write(&folder.join(file), contents)?;
    }
    project.save(folder)
}

fn write(path: &Path, contents: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, contents).with_context(|| format!("could not save {}", path.display()))
}

pub fn refresh_types(folder: &Path) {
    if !folder.join(PROJECT_FILE).exists() {
        return;
    }
    let path = folder.join(TYPES_FILE);
    let text = definitions(&registry());
    if fs::read_to_string(&path).is_ok_and(|old| old == text) {
        return;
    }
    if let Err(error) = write(&path, text.as_bytes()) {
        log::warn!("{error:#}");
    }
}

fn numbered(entities: impl IntoIterator<Item = SavedEntity>) -> SavedScene {
    (1..).zip(entities).collect()
}

fn block(name: &str, place: Vec3, size: Vec3) -> Parts {
    Parts::named(name)
        .with(
            "Transform",
            Transform {
                translation: place,
                scale: size,
                ..Default::default()
            },
        )
        .with(
            "MeshRenderer",
            MeshRenderer {
                file: SHAPES.into(),
                mesh: "Box".into(),
            },
        )
        .with("Collider", Collider::default())
}

fn platform(place: Vec3, by: Vec3, seconds: f64) -> SavedEntity {
    let data = [
        ("by".to_owned(), Datum::Vector(by)),
        ("seconds".to_owned(), Datum::Number(seconds)),
    ];
    block("Platform", place, Vec3::new(3.0, 0.4, 3.0))
        .with(
            "RigidBody",
            RigidBody {
                kind: BodyKind::Kinematic,
                ..Default::default()
            },
        )
        .with("Scripts", Scripts(vec!["scripts/platform.luau".into()]))
        .with("Data", Data(data.into()))
        .build()
}

fn coin(place: Vec3) -> SavedEntity {
    Parts::named("Coin")
        .at(place)
        .with(
            "MeshRenderer",
            MeshRenderer {
                file: SHAPES.into(),
                mesh: "Coin".into(),
            },
        )
        .with(
            "Collider",
            Collider {
                shape: ColliderShape::Sphere(0.5),
                sensor: true,
                ..Default::default()
            },
        )
        .with(
            "Spin",
            Spin {
                degrees_per_second: 120.0,
                ..Default::default()
            },
        )
        .with("Scripts", Scripts(vec!["scripts/coin.luau".into()]))
        .build()
}

fn coins() -> SavedScene {
    let mut entities: Vec<SavedEntity> = new_scene().into_values().collect();
    for entity in &mut entities {
        if entity.contains_key("Character") {
            let place = Transform::from_translation(Vec3::new(0.0, 0.0, 14.0));
            let scripts = Scripts(vec!["scripts/score.client.luau".into()]);
            *entity = Parts::from(std::mem::take(entity))
                .with("Transform", place)
                .with("Scripts", scripts)
                .build();
        }
    }
    let ramp = Parts::from(Template::Shape("Ramp").build(Vec3::ZERO)).with(
        "Transform",
        Transform {
            translation: Vec3::new(0.0, 1.0, 5.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(3.0, 2.0, 4.0),
        },
    );
    entities.extend([
        ramp.build(),
        block("Hill", Vec3::new(0.0, 1.0, 0.0), Vec3::new(6.0, 2.0, 6.0)).build(),
        block(
            "Tower",
            Vec3::new(0.0, 2.5, -14.0),
            Vec3::new(5.0, 5.0, 5.0),
        )
        .build(),
        platform(Vec3::new(0.0, 1.8, -5.0), Vec3::new(0.0, 3.0, -4.5), 4.0),
        platform(Vec3::new(9.0, 0.2, 0.0), Vec3::new(0.0, 4.0, 0.0), 3.0),
    ]);
    entities.extend(
        [
            Vec3::new(-4.0, 0.8, 9.0),
            Vec3::new(4.0, 0.8, 9.0),
            Vec3::new(-10.0, 0.8, -2.0),
            Vec3::new(-1.8, 2.8, 1.5),
            Vec3::new(1.8, 2.8, -1.5),
            Vec3::new(9.0, 5.6, 0.0),
            Vec3::new(-1.2, 5.8, -14.0),
            Vec3::new(1.2, 5.8, -14.0),
        ]
        .map(coin),
    );
    numbered(entities)
}
