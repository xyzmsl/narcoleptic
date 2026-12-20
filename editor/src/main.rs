use std::{net::SocketAddr, path::PathBuf};

use anyhow::{Context, Result, bail, ensure};
use editor::{
    Shell,
    export::{Order, System, export},
    guests::{Guest, join},
};
use narcoleptic_ecs::World;
use narcoleptic_project::Opened;
use narcoleptic_runtime::{WindowOptions, run};
use server::data_folder;

const USAGE: &str = "\
Usage: editor [PROJECT] [options]

PROJECT is a project folder, or a .scene.ron file in it. Without it, you can create or
choose a project.

  --size WxH         size of the window (default: 1600x900)
  --frames N         close after showing N frames

Exporting works without a window:

  --export FOLDER    put a game that runs on its own into FOLDER, then exit
  --for SYSTEMS      linux, windows or linux,windows (default: this system)
  --server           include the dedicated server

The editor uses these itself to test with several players:

  --join ADDRESS     only play, in a game that runs on this computer
  --guest N          which player this is (default: 2)
  --lag MS           pretend that the round trip takes MS longer";

#[derive(Debug, PartialEq)]
struct Args {
    project: Option<PathBuf>,
    size: (u32, u32),
    frames: Option<u64>,
    export: Option<PathBuf>,
    systems: Vec<System>,
    server: bool,
    join: Option<SocketAddr>,
    guest: u32,
    lag: f32,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Args> {
    let mut parsed = Args {
        project: None,
        size: (1600, 900),
        frames: None,
        export: None,
        systems: vec![System::here()],
        server: false,
        join: None,
        guest: 2,
        lag: 0.0,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--frames" => parsed.frames = Some(value()?.parse().context("--frames")?),
            "--size" => {
                let size = value()?;
                let (width, height) = size.split_once('x').context("--size needs WxH")?;
                let number = |text: &str| text.parse().context("--size");
                parsed.size = (number(width)?, number(height)?);
            }
            "--export" => parsed.export = Some(value()?.into()),
            "--for" => {
                let systems = value()?;
                let find = |wanted: &str| {
                    let mut all = System::ALL.into_iter();
                    all.find(|system| system.name().eq_ignore_ascii_case(wanted))
                };
                let found: Option<Vec<System>> = systems.split(',').map(find).collect();
                parsed.systems = found.context("--for needs linux, windows or linux,windows")?;
            }
            "--server" => parsed.server = true,
            "--join" => parsed.join = Some(value()?.parse().context("--join")?),
            "--guest" => parsed.guest = value()?.parse().context("--guest")?,
            "--lag" => parsed.lag = value()?.parse().context("--lag")?,
            _ if arg.starts_with('-') => bail!("unknown option {arg}\n\n{USAGE}"),
            _ => {
                ensure!(parsed.project.is_none(), "only one project can be opened");
                parsed.project = Some(arg.into());
            }
        }
    }
    Ok(parsed)
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(
        "warn,editor=info,player=info,server=info,narcoleptic_assets=info,narcoleptic_script=info,\
         narcoleptic_render=info,narcoleptic_runtime=info",
    ))
    .init();
    if std::env::args().any(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    let args = parse(std::env::args().skip(1))?;
    if let Some(address) = args.join {
        return join(Guest {
            game: args.project,
            address,
            number: args.guest,
            lag: args.lag,
            frames: args.frames,
        });
    }
    if let Some(to) = args.export {
        let order = Order {
            project: Opened::open_or_default(args.project.as_deref())?.folder,
            to,
            systems: args.systems,
            server: args.server,
        };
        for folder in export(&order, &|line| log::info!("{line}"))? {
            log::info!("exported {}", folder.display());
        }
        return Ok(());
    }
    let projects = std::env::home_dir().unwrap_or_default().join("Narcoleptic");
    let mut shell = Shell::new(data_folder().join("editor.ron"), projects);
    if let Some(project) = &args.project {
        shell.open(project)?;
    }
    let options = WindowOptions {
        title: "Narcoleptic editor".into(),
        size: args.size,
        fullscreen: false,
        max_frames: args.frames,
        overlay: false,
    };
    run(shell, World::new(), options)
}
