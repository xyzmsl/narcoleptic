#![cfg_attr(all(windows, feature = "export"), windows_subsystem = "windows")]

mod args;
mod benchmark;

use std::{
    fs::File,
    io::{BufWriter, IsTerminal},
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
use narcoleptic_project::{Opened, Project, exported_game};
use narcoleptic_render::{Gpu, capture};
use narcoleptic_runtime::{Game, WindowOptions, run};
use narcoleptic_script::{ScriptRunner, Side};
use player::{Sandbox, load_controls};
use server::{GameServer, data_folder, registry, rules};

fn main() -> Result<()> {
    start_log();
    let result = start();
    if let Err(error) = &result {
        log::error!("{error:#}");
        #[cfg(windows)]
        if exported_game().is_some() {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("The game could not run")
                .set_description(format!("{error:#}"))
                .show();
        }
    }
    result
}

fn start_log() {
    let filter = env_logger::Env::default().default_filter_or(
        "warn,player=info,server=info,narcoleptic_assets=info,narcoleptic_net=info,narcoleptic_script=info,\
         narcoleptic_render=info,narcoleptic_runtime=info",
    );
    let mut log = env_logger::Builder::from_env(filter);
    if exported_game().is_some() && !std::io::stderr().is_terminal() {
        let folder = data_folder().join("logs");
        let program = std::env::current_exe().unwrap_or_default();
        let name = program.file_stem().unwrap_or_default().to_string_lossy();
        let file = std::fs::create_dir_all(&folder)
            .and_then(|()| File::create(folder.join(format!("{name}.txt"))));
        if let Ok(file) = file {
            log.target(env_logger::Target::Pipe(Box::new(file)));
            std::panic::set_hook(Box::new(|panic| log::error!("{panic}")));
        }
    }
    log.init();
}

fn start() -> Result<()> {
    if std::env::args().any(|arg| arg == "--help" || arg == "-h") {
        println!("{}", args::USAGE);
        return Ok(());
    }
    let args = Args::parse(std::env::args().skip(1))?;
    let opened = Opened::open_or_default(args.game.as_deref())?;
    let project = &opened.project;
    let assets = Rc::new(Assets::new(&opened.folder));
    if args.cook {
        let count = assets.cook_all()?;
        log::info!(
            "all {count} models in {} are cooked",
            opened.folder.display()
        );
        return Ok(());
    }
    let controls = load_controls(&assets)?;
    let registry = registry();
    let (client, server) = match &args.connect {
        Some(address) => {
            let known = KnownServers::new(data_folder().join("known_servers"));
            let connection = QuicConnection::connect(address, known);
            (make_client(connection, &args, &registry, project), None)
        }
        None => {
            let mut server = open(&args, &opened, assets.clone())?;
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
            (make_client(there, &args, &registry, project), Some(server))
        }
    };
    let mut world = World::new();
    let scripts = ScriptRunner::new(Side::Client, registry, assets.clone());
    let mut game = Sandbox::new(
        assets.clone(),
        project,
        client,
        scripts,
        server,
        controls,
        args.camera,
    );
    game.enter(&mut world);

    if args.needs_window() {
        let options = WindowOptions {
            title: project.name.clone(),
            size: args.size,
            fullscreen: args.fullscreen,
            max_frames: args.frames,
            overlay: exported_game().is_none(),
        };
        game.enable_sound();
        return run(game, world, options);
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

fn open(args: &Args, opened: &Opened, assets: Rc<Assets>) -> Result<GameServer> {
    let started = Instant::now();
    let mut server = GameServer::open(&opened.scene, assets, &opened.project)?;
    log::info!(
        "loaded {} with {} entities in {:.0} ms",
        opened.scene.display(),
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

fn make_client(
    connection: impl Connection + 'static,
    args: &Args,
    registry: &Registry,
    project: &Project,
) -> Client {
    let conditions = Conditions {
        one_way_delay: Duration::from_secs_f32(args.lag / 2000.0),
        loss: args.loss / 100.0,
        seed: 1,
        ..Default::default()
    };
    if conditions.is_perfect() {
        Client::with_rules(connection, registry, rules(project))
    } else {
        Client::with_rules(
            Simulated::new(connection, conditions),
            registry,
            rules(project),
        )
    }
}

fn save_png(path: &Path, image: &Image) -> Result<()> {
    let file = File::create(path).with_context(|| path.display().to_string())?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&image.pixels)?;
    Ok(())
}
