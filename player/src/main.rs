mod args;
mod benchmark;
mod hud;
mod sandbox;
mod view;

use std::{
    fs,
    fs::File,
    io::BufWriter,
    net::Ipv4Addr,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use args::Args;
use narcoleptic_assets::{Assets, Image};
use narcoleptic_ecs::{Registry, World};
use narcoleptic_net::{
    Client, Conditions, Connection, Identity, KnownServers, QuicConnection, QuicListener,
    Simulated, local_pair,
};
use narcoleptic_render::{Gpu, capture};
use narcoleptic_runtime::{Controls, Game, WindowOptions, run};
use narcoleptic_script::{ScriptRunner, Side};
use sandbox::Sandbox;
use server::{GameServer, data_folder, registry};

const MOST_PLAYERS: usize = 8;

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(
        "warn,player=info,server=info,narcoleptic_assets=info,narcoleptic_net=info,narcoleptic_script=info,\
         narcoleptic_render=info,narcoleptic_runtime=info",
    ))
    .init();
    if std::env::args().any(|arg| arg == "--help" || arg == "-h") {
        println!("{}", args::USAGE);
        return Ok(());
    }
    let args = Args::parse(std::env::args().skip(1))?;
    let folder = args.scene.parent().unwrap_or(Path::new(""));
    let assets = Rc::new(Assets::new(folder));
    if args.cook {
        let count = assets.cook_all()?;
        log::info!("all {count} models in {} are cooked", folder.display());
        return Ok(());
    }
    let controls = load_controls(&assets)?;
    let registry = registry();
    let (client, server) = match &args.connect {
        Some(address) => {
            let known = KnownServers::new(data_folder().join("known_servers"));
            let connection = QuicConnection::connect(address, known);
            (make_client(connection, &args, &registry), None)
        }
        None => {
            let mut server = open(&args, assets.clone())?;
            simulate(&mut server, args.ticks);
            if let Some(path) = &args.save {
                server.save(path)?;
                log::info!("saved {}", path.display());
            }
            if !args.needs_window() && args.screenshot.is_none() && !args.benchmark {
                return Ok(());
            }
            let (here, there) = local_pair();
            server.add(here, Duration::ZERO);
            (make_client(there, &args, &registry), Some(server))
        }
    };
    let mut world = World::new();
    let scripts = ScriptRunner::new(Side::Client, registry, assets.clone());
    let mut game = Sandbox::new(
        assets.clone(),
        client,
        scripts,
        server,
        controls,
        args.camera,
    );
    game.enter(&mut world);

    if args.needs_window() {
        let options = WindowOptions {
            title: "Narcoleptic".into(),
            size: args.size,
            fullscreen: args.fullscreen,
            max_frames: args.frames,
        };
        game.enable_sound();
        return run(game, world, assets, options);
    }
    if let Some(path) = &args.screenshot {
        let frame = game.frame(&world, 1.0);
        let image = capture(&Gpu::headless()?, args.size, &assets, &world, &frame)?;
        save_png(path, &image)?;
    }
    if args.benchmark {
        benchmark::run(&mut game, &mut world, &assets, args.size)?;
    }
    Ok(())
}

fn open(args: &Args, assets: Rc<Assets>) -> Result<GameServer> {
    let started = Instant::now();
    let mut server = GameServer::open(&args.scene, assets, MOST_PLAYERS)?;
    log::info!(
        "loaded {} with {} entities in {:.0} ms",
        args.scene.display(),
        server.world.len(),
        started.elapsed().as_secs_f32() * 1000.0,
    );
    if args.host {
        let identity = Identity::load_or_create(&data_folder())?;
        let address = (Ipv4Addr::UNSPECIFIED, args.port).into();
        let listener = QuicListener::bind(address, &identity)?;
        log::info!(
            "others can join on port {}, with fingerprint {}",
            listener.address().port(),
            identity.fingerprint()
        );
        server.listen(listener);
    }
    Ok(server)
}

fn simulate(server: &mut GameServer, ticks: u32) {
    let started = Instant::now();
    for _ in 0..ticks {
        server.simulate();
    }
    if ticks > 0 {
        let simulated = ticks as f32 / narcoleptic_runtime::TICK_RATE as f32;
        log::info!(
            "simulated {simulated:.1} s in {:.0} ms",
            started.elapsed().as_secs_f32() * 1000.0
        );
    }
}

fn make_client(connection: impl Connection + 'static, args: &Args, registry: &Registry) -> Client {
    let conditions = Conditions {
        one_way_delay: Duration::from_secs_f32(args.lag / 2000.0),
        loss: args.loss / 100.0,
        seed: 1,
        ..Default::default()
    };
    if conditions.is_perfect() {
        Client::new(connection, registry)
    } else {
        Client::new(Simulated::new(connection, conditions), registry)
    }
}

fn load_controls(assets: &Assets) -> Result<Controls> {
    let path = assets.path("controls.ron")?;
    if !path.exists() {
        return Controls::parse(include_str!("../../assets/controls.ron"));
    }
    fs::read_to_string(&path)
        .map_err(Into::into)
        .and_then(|text| Controls::parse(&text))
        .with_context(|| format!("could not load {}", path.display()))
}

fn save_png(path: &Path, image: &Image) -> Result<()> {
    let file = File::create(path).with_context(|| path.display().to_string())?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&image.pixels)?;
    Ok(())
}
