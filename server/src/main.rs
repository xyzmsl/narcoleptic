use std::{
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use narcoleptic_assets::Assets;
use narcoleptic_core::{FixedStep, TICK_RATE};
use narcoleptic_net::{DEFAULT_PORT, Identity, QuicListener};
use narcoleptic_project::Opened;
use server::{GameServer, build_scripts, data_folder, saves_folder};

const USAGE: &str = "\
Usage: server [GAME] [options]

GAME is a project folder, a .scene.ron file, or a .glb or .gltf model (default: the
game next to this program, or the demo).

  --listen ADDRESS:PORT   where to wait for players (default: 0.0.0.0:27600)
  --players N             how many can play at once (default: what the project says)

Ctrl+C stops the server.";

struct Args {
    game: Option<PathBuf>,
    address: SocketAddr,
    players: Option<u32>,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Args> {
    let mut parsed = Args {
        game: None,
        address: (Ipv4Addr::UNSPECIFIED, DEFAULT_PORT).into(),
        players: None,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--listen" => parsed.address = value()?.parse().context("--listen")?,
            "--players" => parsed.players = Some(value()?.parse().context("--players")?),
            _ if arg.starts_with('-') => bail!("unknown option {arg}\n\n{USAGE}"),
            _ => parsed.game = Some(arg.into()),
        }
    }
    Ok(parsed)
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(
        "warn,server=info,narcoleptic_assets=info,narcoleptic_net=info,narcoleptic_script=info",
    ))
    .init();
    if std::env::args().any(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    let args = parse(std::env::args().skip(1))?;
    let Opened {
        folder,
        mut project,
        scene,
    } = Opened::open_or_default(args.game.as_deref())?;
    project.players = args.players.unwrap_or(project.players);
    project.check()?;
    build_scripts(&folder)?;
    let assets = Rc::new(Assets::new(folder));
    let mut game = GameServer::open(&scene, assets.clone(), &project)?;
    game.set_saves(saves_folder(&project));
    let identity = Identity::load_or_create(&data_folder())?;
    let listener = QuicListener::bind(args.address, &identity)?;
    log::info!(
        "{} is open on {}, with fingerprint {}",
        scene.display(),
        listener.address(),
        identity.fingerprint()
    );
    game.listen(listener);

    let stop = Arc::new(AtomicBool::new(false));
    let asked = stop.clone();
    ctrlc::set_handler(move || asked.store(true, Ordering::Relaxed))?;
    let start = Instant::now();
    let mut clock = FixedStep::new(TICK_RATE, 8);
    let mut last = start;
    let mut looked = start;
    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        for _ in 0..clock.advance(now - last) {
            game.tick(start.elapsed());
        }
        last = now;
        if now - looked > Duration::from_secs(1) {
            looked = now;
            assets.refresh();
        }
        std::thread::sleep(clock.until_next());
    }
    game.close("the server stopped");
    log::info!("stopped");
    Ok(())
}
