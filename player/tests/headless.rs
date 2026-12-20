use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../demo");

struct Demo(PathBuf);

impl Demo {
    fn new(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("narcoleptic-{name}-{}", std::process::id()));
        fs::create_dir_all(folder.join("scripts")).unwrap();
        for file in [
            "demo.glb",
            "player.glb",
            "props.glb",
            "demo.scene.ron",
            "scripts/door.luau",
            "scripts/coin.luau",
            "scripts/coin.client.luau",
            "scripts/player.client.luau",
        ] {
            fs::copy(Path::new(ASSETS).join(file), folder.join(file)).unwrap();
        }
        Self(folder)
    }

    fn read(&self, file: &str) -> Vec<u8> {
        fs::read(self.0.join(file)).unwrap()
    }

    fn player(&self, arguments: &str) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_player"));
        command
            .current_dir(&self.0)
            .args(arguments.split_whitespace());
        command
    }

    fn run(&self, arguments: &str) {
        succeed(self.player(arguments));
    }

    fn run_without_gpu(&self, arguments: &str) {
        let mut command = self.player(arguments);
        command
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env("VK_DRIVER_FILES", "/nonexistent")
            .env("WGPU_BACKEND", "vulkan");
        succeed(command);
    }
}

impl Drop for Demo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn succeed(mut command: Command) {
    let output = command.output().unwrap();
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{command:?}\n{log}");
    assert!(!log.contains("ERROR"), "{command:?}\n{log}");
}

#[test]
fn a_scene_continues_exactly_where_it_was_saved() {
    let demo = Demo::new("continue");
    let scene = r#"(version: 1, entities: {
        1: {"Spin": (degrees_per_second: 33.0), "Transform": (translation: (1.0, 2.0, 3.0))},
        2: {"Parent": 1, "Spin": (axis: (1.0, 1.0, 0.0)), "Transform": ()},
    })"#;
    fs::write(demo.0.join("spin.ron"), scene).unwrap();
    demo.run_without_gpu("spin.ron --ticks 600 --save all.ron");
    demo.run_without_gpu("spin.ron --ticks 250 --save first.ron");
    demo.run_without_gpu("first.ron --ticks 350 --save second.ron");
    assert!(demo.read("second.ron") == demo.read("all.ron"));
    assert!(demo.read("first.ron") != demo.read("all.ron"));

    demo.run_without_gpu("all.ron --save again.ron");
    assert!(demo.read("again.ron") == demo.read("all.ron"));
}

#[test]
fn physics_is_repeatable_and_settles() {
    let demo = Demo::new("physics");
    demo.run_without_gpu("demo.scene.ron --ticks 600 --save a.ron");
    demo.run_without_gpu("demo.scene.ron --ticks 600 --save b.ron");
    assert!(demo.read("a.ron") == demo.read("b.ron"));
    demo.run_without_gpu("a.ron --ticks 300 --save later.ron");

    let places = |file: &str| -> Vec<(String, [f32; 3])> {
        let text = String::from_utf8(demo.read(file)).unwrap();
        let mut name = String::new();
        let mut places = Vec::new();
        for line in text.lines().map(str::trim) {
            if let Some(rest) = line.strip_prefix("\"Name\": ") {
                name = rest.to_owned();
            } else if let Some(rest) = line.strip_prefix("\"Transform\": (translation: (") {
                let numbers = rest.split(')').next().unwrap();
                let numbers: Vec<f32> = numbers.split(", ").map(|n| n.parse().unwrap()).collect();
                places.push((name.clone(), numbers.try_into().unwrap()));
            } else if line.starts_with("\"Transform\": (") {
                places.push((name.clone(), [0.0; 3]));
            }
        }
        places
    };
    let (start, settled, later) = (
        places("demo.scene.ron"),
        places("a.ron"),
        places("later.ron"),
    );
    assert!(settled.len() > 50 && settled.len() == later.len());
    for (from, to, limit) in [(&start, &settled, 0.1), (&settled, &later, 0.01)] {
        for (name, at) in from {
            let (_, now) = to.iter().find(|(other, _)| other == name).unwrap();
            for axis in 0..3 {
                assert!(
                    (at[axis] - now[axis]).abs() < limit,
                    "{name}: {at:?} {now:?}"
                );
            }
        }
    }
}

#[test]
fn a_saved_scene_looks_the_same() {
    let demo = Demo::new("looks");
    demo.run("demo.glb --save copy.ron --screenshot before.png");
    demo.run("copy.ron --screenshot after.png");
    assert!(demo.read("before.png") == demo.read("after.png"));

    let camera = "--camera 8.5,4.2,10.5,30,-12";
    demo.run(&format!(
        "demo.scene.ron {camera} --ticks 100 --save later.ron --screenshot before.png"
    ));
    demo.run(&format!("later.ron {camera} --screenshot after.png"));
    assert!(demo.read("before.png") == demo.read("after.png"));
}

#[test]
fn a_released_game_runs_on_cooked_models_alone() {
    let demo = Demo::new("cooked");
    demo.run("demo.scene.ron --screenshot before.png");
    fs::remove_dir_all(demo.0.join(".cooked")).unwrap();
    demo.run_without_gpu("demo.scene.ron --cook");
    fs::remove_file(demo.0.join("demo.glb")).unwrap();
    demo.run("demo.scene.ron --screenshot after.png");
    assert!(demo.read("before.png") == demo.read("after.png"));
}

#[test]
fn problems_are_reported_with_their_place() {
    let demo = Demo::new("problems");
    fs::write(
        demo.0.join("broken.ron"),
        "(\n  version: 1,\n  entities: {\n    1: {\"Spinn\": ()},\n  },\n)",
    )
    .unwrap();
    for (arguments, hints) in [
        ("broken.ron --ticks 1", vec!["broken.ron", "4:", "Spinn"]),
        ("missing.ron --ticks 1", vec!["missing.ron"]),
        ("notes.txt --ticks 1", vec!["notes.txt", ".glb"]),
    ] {
        let output = demo.player(arguments).output().unwrap();
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success());
        assert!(hints.iter().all(|hint| log.contains(hint)), "{log}");
    }
}

#[test]
fn an_exported_game_starts_by_itself() {
    let demo = Demo::new("exported");
    let game = demo.0.join("game");
    fs::create_dir_all(game.join("scripts")).unwrap();
    let project = fs::read_to_string(Path::new(ASSETS).join("project.ron")).unwrap();
    fs::write(game.join("project.ron"), project).unwrap();
    for file in ["demo.glb", "player.glb", "props.glb", "demo.scene.ron"] {
        fs::rename(demo.0.join(file), game.join(file)).unwrap();
    }
    let ending = std::env::consts::EXE_SUFFIX;
    let program = demo.0.join(format!("My game{ending}"));
    fs::copy(env!("CARGO_BIN_EXE_player"), &program).unwrap();
    let elsewhere = std::env::temp_dir();
    let saved = demo.0.join("later.ron");
    let output = Command::new(&program)
        .current_dir(&elsewhere)
        .env("XDG_DATA_HOME", demo.0.join("data"))
        .env("APPDATA", demo.0.join("data"))
        .args(["--ticks", "60", "--save"])
        .arg(&saved)
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(saved.exists());
    let log = fs::read_to_string(demo.0.join("data/narcoleptic/logs/My game.txt")).unwrap();
    assert!(log.contains("simulated 1.0 s"), "{log}");
}
