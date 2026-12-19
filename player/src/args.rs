use std::path::PathBuf;

use anyhow::{Context, Result, bail, ensure};
use narcoleptic_net::DEFAULT_PORT;

pub const USAGE: &str = "\
Usage: player [SCENE] [options]

SCENE is a .scene.ron file, or a .glb or .gltf model (default: assets/demo.scene.ron).

  --camera X,Y,Z,YAW,PITCH   where to start, with angles in degrees
  --fullscreen               start in full screen (F11 switches)
  --frames N                 close after showing N frames

Playing together:

  --connect ADDRESS[:PORT]   join a server. Uses the models next to SCENE
  --host                     let others join, up to 8 players in all
  --port N                   which port --host uses (default: 27600)
  --lag MS                   pretend that the round trip takes MS longer
  --loss PERCENT             pretend that this many packets get lost

These work without a window. Only --screenshot and --benchmark need a GPU:

  --ticks N                  simulate N ticks (60 are one second), then exit
  --save FILE                save the scene afterwards. Keep it next to its models
  --screenshot FILE          save one PNG afterwards
  --benchmark                measure how long frames take to draw, then exit
  --size WxH                 size for --screenshot and --benchmark (default: 1280x720)
  --cook                     prepare all models in the scene's folder, then exit";

const DEFAULT_SCENE: &str = "assets/demo.scene.ron";

#[derive(Debug, PartialEq)]
pub struct Args {
    pub scene: PathBuf,
    pub camera: Option<[f32; 5]>,
    pub frames: Option<u64>,
    pub fullscreen: bool,
    pub ticks: u32,
    pub save: Option<PathBuf>,
    pub screenshot: Option<PathBuf>,
    pub cook: bool,
    pub benchmark: bool,
    pub size: (u32, u32),
    pub connect: Option<String>,
    pub host: bool,
    pub port: u16,
    pub lag: f32,
    pub loss: f32,
}

impl Args {
    pub fn parse(mut args: impl Iterator<Item = String>) -> Result<Self> {
        let mut scene = None;
        let mut parsed = Self {
            scene: DEFAULT_SCENE.into(),
            camera: None,
            frames: None,
            fullscreen: false,
            ticks: 0,
            save: None,
            screenshot: None,
            cook: false,
            benchmark: false,
            size: (1280, 720),
            connect: None,
            host: false,
            port: DEFAULT_PORT,
            lag: 0.0,
            loss: 0.0,
        };
        while let Some(arg) = args.next() {
            let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
            match arg.as_str() {
                "--frames" => parsed.frames = Some(value()?.parse().context("--frames")?),
                "--ticks" => parsed.ticks = value()?.parse().context("--ticks")?,
                "--save" => parsed.save = Some(value()?.into()),
                "--screenshot" => parsed.screenshot = Some(value()?.into()),
                "--fullscreen" => parsed.fullscreen = true,
                "--cook" => parsed.cook = true,
                "--benchmark" => parsed.benchmark = true,
                "--connect" => parsed.connect = Some(value()?),
                "--host" => parsed.host = true,
                "--port" => parsed.port = value()?.parse().context("--port")?,
                "--lag" => parsed.lag = value()?.parse().context("--lag")?,
                "--loss" => parsed.loss = value()?.parse().context("--loss")?,
                "--size" => {
                    let size = value()?;
                    let (width, height) = size.split_once('x').context("--size needs WxH")?;
                    parsed.size = (
                        width.parse().context("--size")?,
                        height.parse().context("--size")?,
                    );
                    ensure!(parsed.size.0 > 0 && parsed.size.1 > 0, "--size can't be 0");
                }
                "--camera" => {
                    let numbers: Vec<f32> = value()?
                        .split(',')
                        .map(|number| number.trim().parse())
                        .collect::<Result<_, _>>()
                        .context("--camera")?;
                    let numbers = numbers.try_into();
                    parsed.camera = Some(numbers.ok().context("--camera needs five numbers")?);
                }
                _ if arg.starts_with('-') => bail!("unknown option {arg}\n\n{USAGE}"),
                _ => {
                    ensure!(scene.is_none(), "only one scene can be opened");
                    scene = Some(arg.into());
                }
            }
        }
        if let Some(scene) = scene {
            parsed.scene = scene;
        }
        ensure!(
            parsed.needs_window() || parsed.frames.is_none(),
            "--frames needs a window, which the other options turn off"
        );
        ensure!(
            parsed.needs_window() || (parsed.connect.is_none() && !parsed.host),
            "playing together needs a window, which the other options turn off"
        );
        ensure!(
            parsed.connect.is_none() || !parsed.host,
            "--connect and --host can't be used together"
        );
        ensure!(
            (0.0..=10_000.0).contains(&parsed.lag) && (0.0..=90.0).contains(&parsed.loss),
            "--lag goes up to 10000 and --loss up to 90"
        );
        Ok(parsed)
    }

    pub fn needs_window(&self) -> bool {
        self.ticks == 0
            && self.save.is_none()
            && self.screenshot.is_none()
            && !self.cook
            && !self.benchmark
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Args> {
        Args::parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn arguments_are_understood() {
        assert_eq!(parse("").unwrap().scene, PathBuf::from(DEFAULT_SCENE));
        assert!(parse("a.glb --frames 5").unwrap().needs_window());
        let args = parse("--camera 1,2,3,-4,5 a.glb --ticks 60").unwrap();
        assert_eq!(args.scene, PathBuf::from("a.glb"));
        assert_eq!(args.camera, Some([1.0, 2.0, 3.0, -4.0, 5.0]));
        assert!(!args.needs_window());
        for wrong in [
            "--frames",
            "--ticks x",
            "--camera 1,2",
            "--nonsense",
            "--size 5",
            "--size 5x0",
            "a b",
            "--frames 5 --ticks 5",
            "--host --ticks 5",
            "--host --connect a",
            "--loss 200",
            "--lag -1",
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }
}
