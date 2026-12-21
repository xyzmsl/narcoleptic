use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
};

use glam::{Quat, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::{Entity, Registry, World};
use narcoleptic_physics::{
    Actions, Body, Collider, ColliderShape, Movement, Physics, PlayerInput, PlayerIntent,
};
use narcoleptic_scene::{Data, Datum, Name, Scripts, Transform};
use narcoleptic_script::{
    Builder, Kind, Language, Message, Note, ScriptRunner, Side, UiChange, UiEvent, View, program_file,
};

const DT: f32 = 1.0 / 60.0;
const FILES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/languages");

fn registry() -> Registry {
    let mut registry = Registry::default();
    narcoleptic_scene::register_components(&mut registry);
    narcoleptic_physics::register_components(&mut registry);
    registry
}

struct Sim {
    folder: PathBuf,
    world: World,
    scripts: ScriptRunner,
}

impl Drop for Sim {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Sim {
    fn empty() -> PathBuf {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("narcoleptic-language-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn new(side: Side) -> Self {
        let folder = Self::empty();
        for file in fs::read_dir(FILES).unwrap().flatten() {
            fs::copy(file.path(), folder.join(file.file_name())).unwrap();
        }
        let mut scripts = ScriptRunner::new(side, registry(), Rc::new(Assets::new(&folder)));
        scripts.set_saves(Some(folder.join("saves")));
        Self {
            folder,
            world: World::new(),
            scripts,
        }
    }

    fn write(&self, file: &str, text: &str) {
        fs::write(self.folder.join(file), text).unwrap();
    }

    fn spawn(&mut self, file: &str) -> Entity {
        let scripts = Scripts(vec![file.into()]);
        self.world.spawn((scripts, Transform::default()))
    }

    fn tick(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.scripts.tick(&mut self.world, DT);
        }
    }

    fn data(&self, entity: Entity, name: &str) -> Option<Datum> {
        self.world.get::<Data>(entity)?.0.get(name).cloned()
    }

    #[track_caller]
    fn fine(&self) {
        assert_eq!(self.scripts.problem(), None);
    }

    fn with_programs(self, programs: &Path) -> Self {
        fs::create_dir_all(self.folder.join(".narcoleptic")).unwrap();
        for language in [Language::Rust, Language::Cpp] {
            let program = program_file(language);
            let _ = fs::copy(programs.join(program), self.folder.join(program));
        }
        self
    }
}

fn build(language: Language, folder: &Path) {
    for file in fs::read_dir(FILES).unwrap().flatten() {
        let name = file.file_name().into_string().unwrap();
        let header = language == Language::Cpp && name.ends_with(".hpp");
        if header || name.ends_with(&format!(".{}", language.ending())) {
            fs::copy(file.path(), folder.join(name)).unwrap();
        }
    }
    let built = Builder::new(folder, &registry()).build();
    assert_eq!(built.map_err(|error| error.text), Ok(()));
}

fn intent(change: impl FnOnce(&mut PlayerInput)) -> PlayerIntent {
    let actions = Actions {
        buttons: vec!["jump".into(), "fire".into()],
        sticks: vec!["move".into()],
    };
    let mut input = PlayerInput::default();
    change(&mut input);
    PlayerIntent::from_player(Rc::new(actions), input)
}

fn server(language: Language, mut sim: Sim) {
    let floor = Collider {
        shape: ColliderShape::Box(Vec3::new(10.0, 1.0, 10.0)),
        ..Default::default()
    };
    let place = Transform {
        translation: Vec3::Y * -20.0,
        ..Default::default()
    };
    let floor = sim.world.spawn((Name("Floor".into()), floor, place));
    let physics = Rc::new(RefCell::new(Physics::default()));
    let assets = Assets::new(Path::new(FILES));
    physics.borrow_mut().step(&mut sim.world, &assets, DT);
    sim.scripts.set_physics(physics);

    let entity = sim.spawn(&language.file("everything", Side::Server));
    sim.tick(1);
    sim.fine();
    let messages = sim.scripts.take_messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].name, "hello");
    let Note::Table(data) = &messages[0].data else {
        panic!("{:?}", messages[0].data);
    };
    assert_eq!(data["who"], Note::Entity(entity.to_bits()));
    let list = vec![Note::Number(1.0), Note::Number(2.0)];
    assert_eq!(data["list"], Note::List(list));

    let mut ask = messages[0].clone();
    ask.name = "ask".into();
    ask.player = Some(floor);
    sim.scripts.message(&mut sim.world, &ask);
    sim.scripts.touched(&mut sim.world, entity, floor, true);
    sim.tick(60);
    sim.fine();
    let place = *sim.world.get::<Transform>(entity).unwrap();
    assert_eq!(place.translation, Vec3::Y * 5.0);
    let turn = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    assert!(place.rotation.abs_diff_eq(turn, 1e-6));
    let collider = sim.world.get::<Collider>(entity).unwrap().clone();
    assert!(collider.shape == ColliderShape::Hull && collider.sensor);
    assert_eq!(sim.data(entity, "count"), Some(Datum::Number(3.0)));
    assert_eq!(sim.data(entity, "ticks"), Some(Datum::Number(61.0)));
    assert_eq!(sim.data(entity, "touched"), Some(Datum::Entity(floor)));
    assert_eq!(sim.data(entity, "answer"), Some(Datum::Entity(floor)));
    assert!(matches!(sim.data(entity, "friend"), Some(Datum::Entity(e)) if e != entity));
    let Some(Datum::Number(time)) = sim.data(entity, "time") else {
        panic!("no time");
    };
    assert!((time - 61.0 / 60.0).abs() < 1e-3, "{time}");

    sim.write(
        "after.luau",
        "return { start = function(self) self.entity.Data.known = game.memory.removed end }",
    );
    sim.world.insert(entity, Scripts(vec!["after.luau".into()]));
    sim.tick(1);
    sim.fine();
    assert_eq!(sim.data(entity, "known"), Some(Datum::Bool(true)));
}

fn client(language: Language, mut sim: Sim) {
    sim.scripts.set_input(intent(|input| input.held = 2));
    sim.spawn(&language.file("everything", Side::Client));
    sim.tick(1);
    sim.fine();
    let press = |change, path: &[usize]| UiEvent {
        panel: "menu".into(),
        path: path.into(),
        change,
    };
    {
        let panels = sim.scripts.panels();
        let menu = &panels["menu"];
        assert!(menu.menu && menu.at == [0.0, 0.0]);
        assert_eq!(menu.element.children.len(), 3);
        assert_eq!(menu.element.children[0].kind, Kind::Text("Hello".into()));
        assert_eq!(menu.element.children[0].style.size, Some(30.0));
        assert_eq!(menu.element.style.gap, Some(4.0));
        assert!(matches!(menu.element.children[2].kind, Kind::Slider(v, _) if v == 0.5));
    }
    let event = press(UiChange::Moved(0.25), &[2]);
    sim.scripts.ui_event(&mut sim.world, &event);
    assert_eq!(sim.scripts.screen(), ["0.25"]);
    sim.scripts
        .ui_event(&mut sim.world, &press(UiChange::Clicked, &[1]));
    sim.fine();
    assert_eq!(sim.scripts.panels()["menu"].element.children.len(), 4);
    assert!(!sim.scripts.wants_to_quit());
    sim.scripts
        .ui_event(&mut sim.world, &press(UiChange::Cancelled, &[]));
    assert!(sim.scripts.wants_to_quit());

    let view = View::default();
    let view = sim.scripts.frame(&mut sim.world, 0.5, 0.0, view).unwrap();
    sim.fine();
    assert_eq!(view.position, Vec3::new(0.0, 2.0, 0.5));
    assert!((view.fov_y - 60.0_f32.to_radians()).abs() < 1e-6);
    assert!((view.rotation * Vec3::NEG_Z).abs_diff_eq(Vec3::NEG_X, 1e-6));
    assert!(sim.scripts.take_aim().is_some());
}

fn movement(language: Language, mut sim: Sim) {
    let player = sim.spawn(&language.file("everything", Side::Movement));
    let mut body = Body {
        feet: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        motion: Default::default(),
        state: Default::default(),
    };
    body.motion.grounded = true;
    let mut intent = intent(|input| {
        input.pressed = 1;
        input.sticks[0] = [127, 0];
    });
    for _ in 0..2 {
        let moved = sim
            .scripts
            .steer(&mut sim.world, player, &mut body, &intent, DT);
        sim.fine();
        assert!(moved);
        intent.input.pressed = 0;
    }
    assert!(!body.motion.grounded);
    let velocity = body.motion.velocity;
    let up = (2.0_f32 * 9.81 * 1.5).sqrt() - 2.0 * 9.81 * DT;
    assert!((velocity.y - up).abs() < 1e-4, "{velocity}");
    assert!((velocity.x - 2.0).abs() < 1e-4, "{velocity}");
    assert_eq!(body.state["air"], Datum::Number(f64::from(DT)));
    assert_eq!(body.state["way"], Datum::Vector(velocity));
    let turned = Quat::IDENTITY.angle_between(body.rotation).to_degrees();
    assert!((turned - 24.0).abs() < 0.01, "{turned}");
}

fn works(language: Language) {
    server(language, Sim::new(Side::Server));
    client(language, Sim::new(Side::Client));
    movement(language, Sim::new(Side::Movement));
}

fn compiled_works(language: Language) {
    let programs = Sim::empty();
    build(language, &programs);
    let sim = |side| Sim::new(side).with_programs(&programs);
    server(language, sim(Side::Server));
    client(language, sim(Side::Client));
    movement(language, sim(Side::Movement));
    fs::remove_dir_all(programs).unwrap();
}

#[test]
fn javascript_can_do_everything() {
    works(Language::JavaScript);
}

#[test]
fn typescript_can_do_everything() {
    works(Language::TypeScript);
}

#[test]
fn python_can_do_everything() {
    works(Language::Python);
}

#[test]
fn rust_can_do_everything() {
    compiled_works(Language::Rust);
}

#[test]
fn cpp_can_do_everything() {
    compiled_works(Language::Cpp);
}
