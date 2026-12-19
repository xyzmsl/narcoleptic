mod args;
mod benchmark;
mod sandbox;

use std::{fs, fs::File, io::BufWriter, path::Path, rc::Rc, time::Instant};

use anyhow::{Context, Result, bail};
use args::Args;
use glam::Vec3;
use narcoleptic_assets::{Assets, Image};
use narcoleptic_ecs::{Registry, World};
use narcoleptic_render::{Gpu, capture};
use narcoleptic_runtime::{Controls, FlyCamera, Game, WindowOptions, run, run_ticks};
use narcoleptic_scene::{
    Camera, Environment, GlobalTransform, MeshRenderer, Name, load_scene_file, save_scene_file,
    spawn_model, update_transforms,
};
use sandbox::{Sandbox, Spin};

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(
        "warn,player=info,narcoleptic_assets=info,narcoleptic_render=info,narcoleptic_runtime=info",
    ))
    .init();
    if std::env::args().any(|arg| arg == "--help" || arg == "-h") {
        println!("{}", args::USAGE);
        return Ok(());
    }
    let args = Args::parse(std::env::args().skip(1))?;

    let mut registry = Registry::default();
    narcoleptic_scene::register_components(&mut registry);
    narcoleptic_physics::register_components(&mut registry);
    narcoleptic_audio::register_components(&mut registry);
    registry.register::<Spin>();

    let folder = args.scene.parent().unwrap_or(Path::new(""));
    let assets = Rc::new(Assets::new(folder));
    if args.cook {
        let count = assets.cook_all()?;
        log::info!("all {count} models in {} are cooked", folder.display());
        return Ok(());
    }
    let started = Instant::now();
    let mut world = World::new();
    open(&args.scene, &mut world, &assets, &registry)?;
    update_transforms(&mut world);
    log::info!(
        "loaded {} with {} entities in {:.0} ms",
        args.scene.display(),
        world.len(),
        started.elapsed().as_secs_f32() * 1000.0,
    );

    let mut camera = starting_camera(&world, &assets);
    if let Some([x, y, z, yaw, pitch]) = args.camera {
        camera.position = Vec3::new(x, y, z);
        camera.yaw = yaw.to_radians();
        camera.pitch = pitch.to_radians();
    }
    let controls = load_controls(&assets)?;
    let mut game = Sandbox::new(&world, assets.clone(), controls, camera);
    if args.camera.is_some() {
        game.fly();
    }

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
    let started = Instant::now();
    run_ticks(&mut game, &mut world, args.ticks);
    if args.ticks > 0 {
        let simulated = args.ticks as f32 / narcoleptic_runtime::TICK_RATE as f32;
        log::info!(
            "simulated {simulated:.1} s in {:.0} ms",
            started.elapsed().as_secs_f32() * 1000.0
        );
    }
    if let Some(path) = &args.save {
        save_scene_file(path, &world, &registry)?;
        log::info!("saved {}", path.display());
    }
    if let Some(path) = &args.screenshot {
        let image = capture(
            &Gpu::headless()?,
            args.size,
            &assets,
            &world,
            &game.frame(&world, 1.0),
        )?;
        save_png(path, &image)?;
    }
    if args.benchmark {
        benchmark::run(&mut game, &mut world, &assets, args.size)?;
    }
    Ok(())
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

fn open(path: &Path, world: &mut World, assets: &Assets, registry: &Registry) -> Result<()> {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("ron") => {
            load_scene_file(path, world, registry)?;
        }
        Some("glb" | "gltf") => {
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            let model = assets
                .model(&file)
                .with_context(|| format!("could not open {}", path.display()))?;
            spawn_model(world, &file, &model);
            world.spawn((Name::new("Environment"), Environment::default()));
        }
        _ => bail!("{} is not a .ron, .glb or .gltf file", path.display()),
    }
    Ok(())
}

fn starting_camera(world: &World, assets: &Assets) -> FlyCamera {
    let mut start = None;
    world.each::<(&Camera, &GlobalTransform)>(|_, (camera, transform)| {
        let direction = transform.current.transform_vector3(Vec3::NEG_Z);
        start.get_or_insert_with(|| {
            let position = transform.current.translation.into();
            FlyCamera::new(position, direction.normalize_or(Vec3::NEG_Z), camera.fov_y)
        });
    });
    start.unwrap_or_else(|| {
        let (min, max) = bounds(world, assets).unwrap_or((Vec3::NEG_ONE, Vec3::ONE));
        let away = Vec3::new(0.6, 0.45, 0.8).normalize();
        let distance = (max - min).length().max(0.1);
        let position = (min + max) * 0.5 + away * distance;
        FlyCamera::new(position, -away, Camera::default().fov_y)
    })
}

fn bounds(world: &World, assets: &Assets) -> Option<(Vec3, Vec3)> {
    let mut bounds: Option<(Vec3, Vec3)> = None;
    world.each::<(&MeshRenderer, &GlobalTransform)>(|_, (renderer, transform)| {
        let model = assets.model(&renderer.file);
        let parts = model
            .iter()
            .flat_map(|model| &model.meshes)
            .filter(|mesh| mesh.name == renderer.mesh)
            .flat_map(|mesh| &mesh.parts);
        for vertex in parts.flat_map(|part| &part.vertices) {
            let point = transform.current.transform_point3(vertex.position);
            let (min, max) = bounds.unwrap_or((point, point));
            bounds = Some((min.min(point), max.max(point)));
        }
    });
    bounds
}

fn save_png(path: &Path, image: &Image) -> Result<()> {
    let file = File::create(path).with_context(|| path.display().to_string())?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&image.pixels)?;
    Ok(())
}
