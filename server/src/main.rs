use std::{
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use anyhow::{Context, Result, bail, ensure};
use narcoleptic_assets::Assets;
use narcoleptic_core::{FixedStep, TICK_RATE};
use narcoleptic_net::{DEFAULT_PORT, Identity, QuicListener};
use server::{GameServer, data_folder};

const USAGE: &str = "\
Usage: server [SCENE] [options]

SCENE is a .scene.ron file, or a .glb or .gltf model (default: assets/demo.scene.ron).

  --listen ADDRESS:PORT   where to wait for players (default: 0.0.0.0:27600)
  --players N             how many can play at once (default: 8)

Ctrl+C stops the server.";

struct Args {
    scene: PathBuf,
    address: SocketAddr,
    players: usize,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Args> {
    let mut parsed = Args {
        scene: "assets/demo.scene.ron".into(),
        address: (Ipv4Addr::UNSPECIFIED, DEFAULT_PORT).into(),
        players: 8,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--listen" => parsed.address = value()?.parse().context("--listen")?,
            "--players" => parsed.players = value()?.parse().context("--players")?,
            _ if arg.starts_with('-') => bail!("unknown option {arg}\n\n{USAGE}"),
            _ => parsed.scene = arg.into(),
        }
    }
    ensure!(parsed.players > 0, "--players can't be 0");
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
    let folder = args.scene.parent().unwrap_or(Path::new(""));
    let assets = Rc::new(Assets::new(folder));
    let mut game = GameServer::open(&args.scene, assets, args.players)?;
    let identity = Identity::load_or_create(&data_folder())?;
    let listener = QuicListener::bind(args.address, &identity)?;
    log::info!(
        "{} is open on {}, with fingerprint {}",
        args.scene.display(),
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
    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        for _ in 0..clock.advance(now - last) {
            game.tick(start.elapsed());
        }
        last = now;
        std::thread::sleep(clock.until_next());
    }
    game.close("the server stopped");
    log::info!("stopped");
    Ok(())
}
