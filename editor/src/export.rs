use std::{
    collections::VecDeque,
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use narcoleptic_assets::Assets;
use narcoleptic_project::{GAME_FOLDER, PROJECT_FILE, Project};
use narcoleptic_script::{Builder, Language, is_script, program_file};

const PROGRAMS_FOLDER: &str = "programs";
const COOKED: &str = ".cooked";
const COPIED: [&str; 6] = [".ron", ".wav", ".ogg", ".png", ".jpg", ".jpeg"];
const LICENSES: &str = include_str!("../licenses.txt");
const KEPT_LINES: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Linux,
    Windows,
}

impl System {
    pub const ALL: [Self; 2] = [Self::Linux, Self::Windows];

    pub fn here() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Linux => "Linux",
            Self::Windows => "Windows",
        }
    }

    fn target(self) -> &'static str {
        match self {
            Self::Linux => "x86_64-unknown-linux-gnu",
            Self::Windows => "x86_64-pc-windows-gnu",
        }
    }

    fn program(self, name: &str) -> String {
        match self {
            Self::Linux => name.to_owned(),
            Self::Windows => format!("{name}.exe"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Order {
    pub project: PathBuf,
    pub to: PathBuf,
    pub systems: Vec<System>,
    pub server: bool,
}

pub fn export(order: &Order, say: &dyn Fn(String)) -> Result<Vec<PathBuf>> {
    let project = Project::load(&order.project)?;
    ensure!(!order.systems.is_empty(), "choose Linux, Windows or both");
    ensure!(
        order.project.join(&project.first_scene).is_file(),
        "the first scene, {}, doesn't exist",
        project.first_scene
    );
    fs::create_dir_all(&order.to)
        .with_context(|| format!("could not create {}", order.to.display()))?;
    ensure!(
        !order
            .to
            .canonicalize()?
            .starts_with(order.project.canonicalize()?),
        "choose a folder outside the project"
    );
    say("Preparing the models".into());
    let count = Assets::new(&order.project).cook_all()?;
    log::info!("{count} models are ready");
    let builder = Builder::new(&order.project, &server::registry());
    if !builder.is_ready() {
        say("Building the scripts".into());
        builder.build().map_err(|error| anyhow!("{error}"))?;
    }
    let name = file_name(&project.name);
    let mut folders = Vec::new();
    for &system in &order.systems {
        let programs = programs(system, say)?;
        say(format!("Copying the game for {}", system.name()));
        let folder = order.to.join(format!("{name} for {}", system.name()));
        let game = folder.join(GAME_FOLDER);
        if folder.exists() && fs::read_dir(&folder)?.next().is_some() {
            ensure!(
                game.join(PROJECT_FILE).exists(),
                "{} already exists, and it isn't an exported game",
                folder.display()
            );
            fs::remove_dir_all(&game)
                .with_context(|| format!("could not replace {}", game.display()))?;
        }
        copy_game(&order.project, &game)?;
        let copy = |program: &str, to: &str| {
            let from = programs.join(system.program(program));
            let to = folder.join(system.program(to));
            fs::copy(&from, &to)
                .with_context(|| format!("could not copy {} to {}", from.display(), to.display()))
        };
        copy("player", &name)?;
        if order.server {
            copy("server", &format!("{name} server"))?;
        }
        fs::write(folder.join("licenses.txt"), LICENSES)?;
        folders.push(folder);
    }
    Ok(folders)
}

pub fn file_name(name: &str) -> String {
    let allowed = |c: char| c.is_alphanumeric() || " -_".contains(c);
    let name: String = name
        .chars()
        .map(|c| if allowed(c) { c } else { '_' })
        .collect();
    let name = name.trim();
    let reserved = ["con", "prn", "aux", "nul"].contains(&name.to_lowercase().as_str());
    match name {
        "" => "Game".into(),
        _ if reserved => format!("{name}_"),
        _ => name.into(),
    }
}

fn is_needed(file: &str) -> bool {
    let interpreted = Language::of(file).is_some_and(|language| !language.is_compiled());
    interpreted && is_script(file) || COPIED.iter().any(|ending| file.ends_with(ending))
}

fn copy_game(project: &Path, game: &Path) -> Result<()> {
    let files = Assets::new(project).files()?.into_iter();
    let mut files: Vec<String> = files.filter(|file| is_needed(file)).collect();
    files.extend(
        Language::ALL
            .into_iter()
            .filter(|language| language.is_compiled())
            .map(|language| program_file(language).to_owned())
            .filter(|file| project.join(file).is_file()),
    );
    let cooked = project.join(COOKED);
    if cooked.is_dir() {
        let models = Assets::new(project).files()?;
        files.extend(
            models
                .iter()
                .map(|model| format!("{COOKED}/{model}.cooked"))
                .filter(|file| project.join(file).is_file()),
        );
    }
    for file in files {
        let to = game.join(&file);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(project.join(&file), &to)
            .with_context(|| format!("could not copy {file} to {}", to.display()))?;
    }
    Ok(())
}

fn programs(system: System, say: &dyn Fn(String)) -> Result<PathBuf> {
    if let Some(folder) = std::env::current_exe()?.parent() {
        let ready = folder.join(PROGRAMS_FOLDER).join(system.name());
        if ready.join(system.program("player")).is_file() {
            return Ok(ready);
        }
    }
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    ensure!(
        source.join("Cargo.toml").is_file(),
        "the programs for {} are missing from this editor",
        system.name()
    );
    say(format!(
        "Building the programs for {}. The first time can take ten minutes",
        system.name()
    ));
    if let Err(error) = build(&source, system, say) {
        if !format!("{error:#}").contains("SIGSEGV") {
            return Err(error);
        }
        log::warn!("the compiler crashed, trying again");
        build(&source, system, say)?;
    }
    Ok(source
        .join("target/export")
        .join(system.target())
        .join("export"))
}

fn build(source: &Path, system: System, say: &dyn Fn(String)) -> Result<()> {
    let threads = std::thread::available_parallelism().map_or(1, |count| count.get() / 2);
    let home = std::env::home_dir().unwrap_or_default();
    let home = home.display();
    let mut command = Command::new("cargo");
    command
        .current_dir(source)
        .args([
            "build",
            "--profile",
            "export",
            "-p",
            "player",
            "-p",
            "server",
        ])
        .args([
            "--features",
            "player/export",
            "--target-dir",
            "target/export",
        ])
        .args(["--target", system.target()])
        .args(["--jobs", &threads.max(1).to_string()])
        .stdin(Stdio::null())
        .stderr(Stdio::piped());
    if !home.to_string().is_empty() {
        let map = format!("{home}=home");
        command
            .env(
                "CARGO_ENCODED_RUSTFLAGS",
                format!("--remap-path-prefix={map}"),
            )
            .env("CFLAGS", format!("-ffile-prefix-map={map}"))
            .env("CXXFLAGS", format!("-ffile-prefix-map={map}"));
    }
    let mut child = command
        .spawn()
        .context("building a game from the engine's source needs cargo")?;
    let mut last = VecDeque::new();
    if let Some(output) = child.stderr.take() {
        for line in BufReader::new(output).lines() {
            let line = line?;
            let text = line.trim();
            if text.starts_with("Compiling") {
                say(format!("{}: {text}", system.name()));
            }
            if last.len() == KEPT_LINES {
                last.pop_front();
            }
            last.push_back(line);
        }
    }
    if child.wait()?.success() {
        return Ok(());
    }
    let last: Vec<String> = last.into();
    bail!(
        "the programs for {} could not be built:\n{}",
        system.name(),
        last.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_usable_files() {
        for (name, file) in [
            ("My game", "My game"),
            ("A/B: \"C\"?", "A_B_ _C__"),
            (" ../x ", "___x"),
            ("Übung 2", "Übung 2"),
            ("con", "con_"),
            ("  ", "Game"),
        ] {
            assert_eq!(file_name(name), file);
        }
    }
    #[test]
    fn exported_games_contain_what_they_need_and_nothing_else() {
        let temporary = |name: &str| {
            let name = format!("narcoleptic-export-{name}-{}", std::process::id());
            std::env::temp_dir().join(name)
        };
        let (project, game) = (temporary("from"), temporary("to"));
        let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../demo");
        for file in ["project.ron", "props.glb", "scripts/coin.luau"] {
            let to = project.join(file);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::copy(demo.join(file), to).unwrap();
        }
        for file in ["notes.txt", "old.blend", ".luaurc", "main.scene.ron"] {
            fs::write(project.join(file), "").unwrap();
        }
        assert_eq!(Assets::new(&project).cook_all().unwrap(), 1);
        copy_game(&project, &game).unwrap();
        let files = Assets::new(&game).files().unwrap();
        assert_eq!(
            files,
            ["main.scene.ron", "project.ron", "scripts/coin.luau"]
        );
        let model = Assets::new(&game).model("props.glb").unwrap();
        assert!(model.meshes.iter().any(|mesh| mesh.name == "Coin"));
        let inside = Order {
            project: project.clone(),
            to: project.join("out"),
            systems: vec![System::Linux],
            server: false,
        };
        assert!(export(&inside, &|_| {}).is_err());
        let _ = fs::remove_dir_all(&project);
        let _ = fs::remove_dir_all(&game);
    }
}
