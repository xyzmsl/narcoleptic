mod hud;
mod sandbox;
mod view;

use std::{fs, rc::Rc, time::Duration};

use anyhow::{Context, Result};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::Registry;
use narcoleptic_net::{Client, local_pair};
use narcoleptic_project::Project;
use narcoleptic_runtime::Controls;
use narcoleptic_script::{ScriptRunner, Side};
use server::{GameServer, rules};

pub use sandbox::Sandbox;
pub use view::starting_camera;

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

pub fn play_alone(
    mut server: GameServer,
    assets: Rc<Assets>,
    project: &Project,
    registry: Registry,
    controls: Controls,
    camera: Option<[f32; 5]>,
) -> Sandbox {
    let (here, there) = local_pair();
    server.add(here, Duration::ZERO);
    let client = Client::with_rules(there, &registry, rules(project));
    let scripts = ScriptRunner::new(Side::Client, registry, assets.clone());
    Sandbox::new(
        assets,
        project,
        client,
        scripts,
        Some(server),
        controls,
        camera,
    )
}
