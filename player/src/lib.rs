mod hud;
mod sandbox;
mod ui;
mod view;

use std::{fs, path::PathBuf, rc::Rc, time::Duration};

use anyhow::{Context, Result};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::Registry;
use narcoleptic_net::{Client, Conditions, Connection, Simulated, local_pair};
use narcoleptic_project::Project;
use narcoleptic_runtime::Controls;
use server::{GameServer, rules};

pub use sandbox::{Sandbox, Setup};
pub use view::{Aim, starting_camera};

pub const DEFAULT_CONTROLS: &str = include_str!("../../demo/controls.ron");

pub fn load_controls(assets: &Assets) -> Result<Controls> {
    let path = assets.path("controls.ron")?;
    if !path.exists() {
        return Controls::parse(DEFAULT_CONTROLS);
    }
    fs::read_to_string(&path)
        .map_err(Into::into)
        .and_then(|text| Controls::parse(&text))
        .with_context(|| format!("could not load {}", path.display()))
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Line {
    pub lag: f32,
    pub loss: f32,
}

pub fn connect(
    connection: impl Connection + 'static,
    registry: &Registry,
    project: &Project,
    line: Line,
) -> Client {
    let conditions = Conditions {
        one_way_delay: Duration::from_secs_f32(line.lag.max(0.0) / 2000.0),
        loss: line.loss / 100.0,
        seed: 1,
        ..Default::default()
    };
    if conditions.is_perfect() {
        Client::with_rules(connection, registry, rules(project))
    } else {
        let connection = Simulated::new(connection, conditions);
        Client::with_rules(connection, registry, rules(project))
    }
}

pub struct Solo {
    pub assets: Rc<Assets>,
    pub project: Project,
    pub registry: Registry,
    pub controls: Controls,
    pub camera: Option<[f32; 5]>,
    pub saves: Option<PathBuf>,
    pub line: Line,
}

pub fn play_alone(mut server: GameServer, solo: Solo) -> Sandbox {
    let (here, there) = local_pair();
    server.add(here, Duration::ZERO);
    let client = connect(there, &solo.registry, &solo.project, solo.line);
    Sandbox::new(Setup {
        assets: solo.assets,
        project: solo.project,
        registry: solo.registry,
        client,
        server: Some(server),
        controls: solo.controls,
        camera: solo.camera,
        flies: false,
        saves: solo.saves,
    })
}
