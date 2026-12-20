use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use editor::Editor;
use narcoleptic_ecs::World;
use narcoleptic_runtime::{WindowOptions, run};

const USAGE: &str = "\
Usage: editor [SCENE]

SCENE is a .scene.ron file (default: assets/demo.scene.ron). Keep it next to its
models, sounds and scripts. A file that doesn't exist yet starts as a new scene.

  --size WxH    size of the window (default: 1600x900)
  --frames N    close after showing N frames";

struct Args {
    scene: PathBuf,
    size: (u32, u32),
    frames: Option<u64>,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Args> {
    let mut parsed = Args {
        scene: "assets/demo.scene.ron".into(),
        size: (1600, 900),
        frames: None,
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
            _ if arg.starts_with('-') => bail!("unknown option {arg}\n\n{USAGE}"),
            _ => parsed.scene = arg.into(),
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
    let editor = Editor::open(&args.scene)?;
    let assets = editor.assets();
    let options = WindowOptions {
        title: "Narcoleptic editor".into(),
        size: args.size,
        fullscreen: false,
        max_frames: args.frames,
        overlay: false,
    };
    run(editor, World::new(), assets, options)
}
