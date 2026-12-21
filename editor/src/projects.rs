use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use glam::{Quat, Vec3};
use narcoleptic_assets::SHAPES;
use narcoleptic_physics::{BodyKind, Character, Collider, ColliderShape, Facing, RigidBody};
use narcoleptic_project::{PROJECT_FILE, Project, Sounds};
use narcoleptic_scene::{
    Camera, CameraView, Data, Datum, Environment, MeshRenderer, PlayerCamera, SavedEntity,
    SavedScene, Scripts, Sun, Transform, Usable, write_scene,
};
use narcoleptic_script::{Language, Pack, write_editor_files};
use player::DEFAULT_CONTROLS;
use server::{Spin, registry};

use crate::{
    starts::{ADVENTURE, COINS, StartScript},
    templates::{Parts, Template, new_scene},
};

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

const COIN_FILES: [(&str, &[u8]); 1] = [(
    "sounds/coin.wav",
    include_bytes!("../../demo/sounds/coin.wav"),
)];

const ADVENTURE_FILES: [(&str, &[u8]); 2] = [
    (
        "sounds/coin.wav",
        include_bytes!("../../demo/sounds/coin.wav"),
    ),
    (
        "sounds/shot.wav",
        include_bytes!("../starts/adventure/shot.wav"),
    ),
];

const ADVENTURE_CONTROLS: &str = include_str!("../starts/adventure/controls.ron");

const EDITOR_FILES: [(&str, &str); 2] = [
    (".gitignore", ".cooked/\n.narcoleptic/\n"),
    (
        ".vscode/settings.json",
        include_str!("../../demo/.vscode/settings.json"),
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    Basic,
    Coins,
    Adventure,
    Empty,
}

impl Start {
    pub const ALL: [(Self, &str, &str); 4] = [
        (
            Self::Basic,
            "Basic",
            "A floor, a sun, a sky and a player to walk around with",
        ),
        (
            Self::Coins,
            "Small game",
            "Coins to collect, moving platforms and the scripts for them",
        ),
        (
            Self::Adventure,
            "Adventure",
            "Third person, with its own movement, menus, enemies, two levels and saved games",
        ),
        (
            Self::Empty,
            "Empty",
            "Only a sun and a sky. You fly through it, until you add a player start",
        ),
    ];

    pub fn has_a_choice_of_view(self) -> bool {
        matches!(self, Self::Basic | Self::Coins)
    }

    fn scripts(self) -> &'static [StartScript] {
        match self {
            Self::Coins => &COINS,
            Self::Adventure => &ADVENTURE,
            Self::Basic | Self::Empty => &[],
        }
    }

    fn rename_scripts(self, text: &str, written_in: Language, pack: &Pack) -> String {
        let mut text = text.to_owned();
        for script in self.scripts() {
            let now = script.file(script.language(pack));
            let before = script.file(written_in);
            text = text.replace(&format!("\"{before}\""), &format!("\"{now}\""));
        }
        text
    }

    fn scenes(self, first: &str, view: CameraView) -> Vec<(String, SavedScene)> {
        let one = |scene| vec![(first.to_owned(), scene)];
        match self {
            Self::Basic => one(seen_from(new_scene(), view)),
            Self::Coins => one(seen_from(coins(), view)),
            Self::Adventure => vec![
                (first.to_owned(), title()),
                ("island.scene.ron".to_owned(), island()),
                ("temple.scene.ron".to_owned(), temple()),
            ],
            Self::Empty => one(numbered([
                Template::Sky.build(Vec3::ZERO),
                Template::Sun.build(Vec3::ZERO),
            ])),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Choices {
    pub folder: PathBuf,
    pub name: String,
    pub start: Start,
    pub pack: Pack,
    pub view: CameraView,
    pub players: u32,
    pub gravity: f32,
}

pub fn create(choices: &Choices) -> Result<()> {
    let folder = &choices.folder;
    let mut project = Project {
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
    project.set_pack(&choices.pack);
    project.check()?;
    ensure!(folder.is_absolute(), "choose a folder for the project");
    if let Ok(mut entries) = fs::read_dir(folder)
        && entries.next().is_some()
    {
        bail!("{} isn't empty. Choose another name", folder.display());
    }
    let mut scenes = Vec::new();
    for (file, scene) in choices.start.scenes(&project.first_scene, choices.view) {
        let text = write_scene(&scene, &registry())?;
        let text = choices
            .start
            .rename_scripts(&text, Language::Luau, &choices.pack);
        scenes.push((file, text));
    }
    let controls = match choices.start {
        Start::Adventure => ADVENTURE_CONTROLS,
        _ => DEFAULT_CONTROLS,
    };
    let mut files: Vec<(&str, &[u8])> = vec![("controls.ron", controls.as_bytes())];
    files.extend(
        scenes
            .iter()
            .map(|(file, scene)| (file.as_str(), scene.as_bytes())),
    );
    files.extend(SOUNDS);
    files.extend(EDITOR_FILES.map(|(file, text)| (file, text.as_bytes())));
    if choices.start == Start::Coins {
        files.extend(COIN_FILES);
    }
    if choices.start == Start::Adventure {
        files.extend(ADVENTURE_FILES);
    }
    let scripts: Vec<(String, String)> = choices
        .start
        .scripts()
        .iter()
        .map(|script| {
            let language = script.language(&choices.pack);
            let text = script.text(language);
            let text = choices.start.rename_scripts(text, language, &choices.pack);
            (script.file(language), text)
        })
        .collect();
    files.extend(
        scripts
            .iter()
            .map(|(file, text)| (file.as_str(), text.as_bytes())),
    );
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

pub fn refresh_types(folder: &Path, pack: &Pack, scripts: &[String]) {
    if !folder.join(PROJECT_FILE).exists() {
        return;
    }
    let mut languages: BTreeSet<Language> = scripts
        .iter()
        .filter_map(|file| Language::of(file))
        .collect();
    languages.extend(pack.languages());
    if let Err(error) = write_editor_files(folder, &registry(), &languages) {
        log::warn!("{error}");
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

fn seen_from(mut scene: SavedScene, view: CameraView) -> SavedScene {
    let camera = match view {
        CameraView::FirstPerson => return scene,
        CameraView::ThirdPerson => PlayerCamera::default(),
        CameraView::TopDown => PlayerCamera {
            view,
            distance: 14.0,
            offset: Vec3::ZERO,
            ..Default::default()
        },
        CameraView::Side => PlayerCamera {
            view,
            distance: 12.0,
            offset: Vec3::Y,
            ..Default::default()
        },
    };
    for entity in scene.values_mut() {
        if entity.contains_key("Character") {
            let character = Character {
                faces: if view == CameraView::ThirdPerson {
                    Facing::Movement
                } else {
                    Facing::Aim
                },
                ..Default::default()
            };
            *entity = Parts::from(std::mem::take(entity))
                .with("Character", character)
                .with("PlayerCamera", camera)
                .build();
        }
    }
    scene
}

fn scripts(files: &[&str]) -> Scripts {
    Scripts(files.iter().map(|file| format!("scripts/{file}")).collect())
}

fn marker(name: &str, place: Vec3) -> SavedEntity {
    Parts::named(name).at(place).build()
}

fn pickup(item: &str, place: Vec3) -> SavedEntity {
    let data = [("item".to_owned(), Datum::Text(item.to_owned()))];
    let mesh = if item == "coins" { "Coin" } else { "Sphere" };
    let size = if item == "coins" { 1.0 } else { 0.45 };
    Parts::from(coin(place))
        .with(
            "MeshRenderer",
            MeshRenderer {
                file: SHAPES.into(),
                mesh: mesh.into(),
            },
        )
        .with(
            "Transform",
            Transform {
                translation: place,
                scale: Vec3::splat(size),
                ..Default::default()
            },
        )
        .with("Scripts", scripts(&["pickup.luau"]))
        .with("Data", Data(data.into()))
        .build()
}

fn hero(place: Vec3, turn: f32) -> SavedEntity {
    Parts::from(Template::PlayerStart.build(place))
        .with("Name", narcoleptic_scene::Name::new("Hero"))
        .with(
            "Transform",
            Transform {
                translation: place,
                rotation: Quat::from_rotation_y(turn.to_radians()),
                scale: Vec3::ONE,
            },
        )
        .with("PlayerCamera", PlayerCamera::default())
        .with(
            "Scripts",
            scripts(&["hero.luau", "hero.client.luau", "hero.move.luau"]),
        )
        .build()
}

fn gate(place: Vec3, next: &str) -> [SavedEntity; 4] {
    let data = [("next".to_owned(), Datum::Text(next.to_owned()))];
    [
        block("Gate", place + Vec3::Y * 1.5, Vec3::new(2.4, 3.0, 0.15))
            .with("Usable", Usable("Closed".into()))
            .with("Scripts", scripts(&["gate.luau"]))
            .with("Data", Data(data.into()))
            .build(),
        block(
            "Left post",
            place + Vec3::new(-1.5, 1.75, 0.0),
            Vec3::new(0.6, 3.5, 0.6),
        )
        .build(),
        block(
            "Right post",
            place + Vec3::new(1.5, 1.75, 0.0),
            Vec3::new(0.6, 3.5, 0.6),
        )
        .build(),
        block(
            "Lintel",
            place + Vec3::new(0.0, 3.8, 0.0),
            Vec3::new(4.2, 0.6, 0.9),
        )
        .build(),
    ]
}

fn level_rules() -> SavedEntity {
    Parts::named("Level")
        .at(Vec3::ZERO)
        .with("Scripts", scripts(&["level.luau", "level.client.luau"]))
        .build()
}

fn title() -> SavedScene {
    let camera = Parts::from(Template::Camera.build(Vec3::ZERO))
        .at(Vec3::new(0.0, 7.0, 20.0))
        .with("Camera", Camera::default())
        .with("Scripts", scripts(&["title.luau", "title.client.luau"]));
    let mut entities = vec![
        Template::Sky.build(Vec3::ZERO),
        Template::Sun.build(Vec3::ZERO),
        camera.build(),
        block("Island", Vec3::Y * -0.5, Vec3::new(16.0, 1.0, 16.0)).build(),
    ];
    entities.extend(
        gate(Vec3::ZERO, "island.scene.ron")
            .into_iter()
            .map(|part| {
                let mut part = part;
                part.remove("Scripts");
                part.remove("Usable");
                part
            }),
    );
    for (x, z, height) in [(-5.0, -3.0, 2.0), (5.5, 1.0, 1.2), (-4.0, 4.5, 0.8)] {
        let size = Vec3::new(1.6, height, 1.6);
        entities.push(block("Rock", Vec3::new(x, height * 0.5, z), size).build());
    }
    numbered(entities)
}

fn island() -> SavedScene {
    let ground = |name: &str, place: Vec3, size: Vec3| {
        block(name, place - Vec3::Y * size.y * 0.5, size).build()
    };
    let mut entities = vec![
        Template::Sky.build(Vec3::ZERO),
        Template::Sun.build(Vec3::ZERO),
        level_rules(),
        hero(Vec3::new(0.0, 0.1, 12.0), 0.0),
        ground(
            "Beach",
            Vec3::new(0.0, 0.0, 8.0),
            Vec3::new(18.0, 2.0, 14.0),
        ),
        ground("Step", Vec3::new(-4.0, 1.4, -2.5), Vec3::new(4.0, 3.0, 4.0)),
        ground(
            "Plateau",
            Vec3::new(0.0, 2.8, -13.0),
            Vec3::new(22.0, 5.0, 14.0),
        ),
        ground(
            "Far rock",
            Vec3::new(17.0, 3.6, -12.0),
            Vec3::new(5.0, 6.0, 5.0),
        ),
        ground(
            "Cover",
            Vec3::new(-5.0, 4.2, -10.0),
            Vec3::new(3.0, 1.4, 1.0),
        ),
        ground(
            "Cover",
            Vec3::new(4.0, 4.2, -13.0),
            Vec3::new(1.0, 1.4, 3.0),
        ),
        marker("Enemy", Vec3::new(6.5, 0.1, 3.0)),
        marker("Enemy", Vec3::new(-6.0, 2.9, -14.0)),
        marker("Enemy", Vec3::new(7.0, 2.9, -10.0)),
        pickup("coins", Vec3::new(-6.0, 0.8, 6.0)),
        pickup("coins", Vec3::new(-4.0, 2.2, -2.5)),
        pickup("coins", Vec3::new(0.0, 3.6, -9.0)),
        pickup("coins", Vec3::new(17.0, 4.4, -12.0)),
        pickup("potions", Vec3::new(7.0, 0.8, 11.0)),
        pickup("potions", Vec3::new(-9.0, 3.6, -17.0)),
    ];
    entities.extend(gate(Vec3::new(0.0, 2.8, -18.0), "temple.scene.ron"));
    numbered(entities)
}

fn temple() -> SavedScene {
    let dusk = Environment {
        zenith: Vec3::new(30.0, 40.0, 110.0),
        horizon: Vec3::new(320.0, 170.0, 110.0),
        ground: Vec3::new(50.0, 40.0, 45.0),
    };
    let sun = Parts::from(Template::Sun.build(Vec3::ZERO)).with(
        "Sun",
        Sun {
            color: Vec3::new(1.0, 0.62, 0.4),
            lux: 1600.0,
        },
    );
    let wall =
        |place: Vec3, size: Vec3| block("Wall", place + Vec3::Y * size.y * 0.5, size).build();
    let mut entities = vec![
        Parts::named("Sky").with("Environment", dusk).build(),
        sun.build(),
        level_rules(),
        hero(Vec3::new(0.0, 0.1, 18.0), 0.0),
        block("Floor", Vec3::Y * -0.5, Vec3::new(30.0, 1.0, 44.0)).build(),
        wall(Vec3::new(-15.0, 0.0, 0.0), Vec3::new(1.0, 4.0, 44.0)),
        wall(Vec3::new(15.0, 0.0, 0.0), Vec3::new(1.0, 4.0, 44.0)),
        wall(Vec3::new(-9.0, 0.0, 6.0), Vec3::new(12.0, 3.5, 1.0)),
        wall(Vec3::new(9.0, 0.0, 6.0), Vec3::new(12.0, 3.5, 1.0)),
        wall(Vec3::new(0.0, 0.0, -6.0), Vec3::new(18.0, 2.4, 1.0)),
        platform(Vec3::new(-12.0, 0.3, -2.0), Vec3::new(0.0, 3.4, 0.0), 3.0),
        block(
            "Ledge",
            Vec3::new(-12.0, 1.9, -9.0),
            Vec3::new(5.0, 3.8, 5.0),
        )
        .build(),
        marker("Enemy", Vec3::new(-7.0, 0.1, 0.0)),
        marker("Enemy", Vec3::new(7.0, 0.1, 1.0)),
        marker("Enemy", Vec3::new(0.0, 0.1, -10.0)),
        marker("Enemy", Vec3::new(8.0, 0.1, -14.0)),
        marker("Enemy", Vec3::new(-6.0, 0.1, -16.0)),
        pickup("coins", Vec3::new(-11.0, 0.8, 12.0)),
        pickup("coins", Vec3::new(11.0, 0.8, 12.0)),
        pickup("coins", Vec3::new(-12.0, 4.6, -9.0)),
        pickup("potions", Vec3::new(12.0, 0.8, -3.0)),
        pickup("potions", Vec3::new(-12.0, 4.6, -10.5)),
    ];
    for (x, z) in [(-5.0, 12.0), (5.0, 12.0), (-5.0, -14.0), (5.0, -14.0)] {
        let pillar = Parts::from(wall(Vec3::new(x, 0.0, z), Vec3::new(1.2, 5.0, 1.2)));
        entities.push(
            pillar
                .with("Name", narcoleptic_scene::Name::new("Pillar"))
                .build(),
        );
        let light = Template::PointLight.build(Vec3::new(x, 1.0, z + 1.6));
        entities.push(light);
    }
    entities.extend(gate(Vec3::new(0.0, 0.0, -20.0), "main.scene.ron"));
    numbered(entities)
}
