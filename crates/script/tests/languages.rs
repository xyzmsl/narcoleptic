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
    Builder, Kind, Language, Note, ScriptRunner, Side, TYPES_FILE, UiChange, UiEvent, View,
    program_file, write_editor_files,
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
    let size = fs::metadata(folder.join(program_file(language))).unwrap();
    println!("{} takes {} KB", language.name(), size.len() / 1024);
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

fn wrapped(language: Language, code: &str) -> String {
    match language {
        Language::Luau => format!("local t = {{}}\nfunction t:tick(dt)\n{code}\nend\nreturn t\n"),
        Language::Python => {
            format!("from narcoleptic import *\nclass A(Script):\n  def tick(self, dt):\n{code}\n")
        }
        Language::JavaScript | Language::TypeScript => {
            format!("\n\nexport default class A extends Script {{ tick(dt) {{\n{code}\n}} }}\n")
        }
        Language::Rust => format!(
            "use narcoleptic::*;\n#[derive(Default)] pub struct A {{ n: f32 }} impl Script for A \
             {{\nfn tick(&mut self, me: Entity, dt: f32) {{\n{code}\n}} }}\n"
        ),
        Language::Cpp => format!(
            "#include <narcoleptic.hpp>\nstruct A : Script {{ float n = 0; void tick(float dt) \
             override {{\n\n{code}\n}} }};\nSCRIPT(A)\n"
        ),
    }
}

fn compile(sim: &Sim) -> Result<(), String> {
    let built = Builder::new(&sim.folder, &registry()).build();
    built.map_err(|error| error.text)
}

struct Codes {
    language: Language,
    unknown_component: &'static str,
    wrong_value: (&'static str, &'static str),
    gone: &'static str,
    own_mistake: (&'static str, &'static str),
    endless: &'static str,
    greedy: &'static str,
    deep: &'static str,
    count: &'static str,
}

const CODES: [Codes; 5] = [
    Codes {
        language: Language::Python,
        unknown_component: "    self.entity.Transfrom = {}",
        wrong_value: (
            "    self.entity.Transform.translation = 1",
            "expected a vector, found number",
        ),
        gone: "    e = world.spawn(); e.destroy(); e.Name = 'x'",
        own_mistake: ("    self.nothing.field", "AttributeError"),
        endless: "    while True: pass",
        greedy: "",
        deep: "    (lambda f: f(f))(lambda f: f(f) + 1)",
        count: "    self.entity.Data.n = (self.entity.Data.n or 0) + 1",
    },
    Codes {
        language: Language::JavaScript,
        unknown_component: "this.entity.Transfrom = {}",
        wrong_value: (
            "this.entity.Transform.translation = 1",
            "expected a vector, found number",
        ),
        gone: "const e = world.spawn({}); e.destroy(); e.Name = 'x'",
        own_mistake: ("this.nothing.field", "undefined"),
        endless: "while (true) {}",
        greedy: "const a = []; while (true) a.push('x'.repeat(100000) + a.length)",
        deep: "const f = () => f() + 1; f()",
        count: "this.entity.Data.n = (this.entity.Data.n ?? 0) + 1",
    },
    Codes {
        language: Language::TypeScript,
        unknown_component: "(this.entity as any).Transfrom = {}",
        wrong_value: (
            "(this.entity.Transform as any).translation = 1",
            "expected a vector, found number",
        ),
        gone: "const e: Entity = world.spawn({}); e.destroy(); e.Name = 'x'",
        own_mistake: ("(this as any).nothing.field", "undefined"),
        endless: "while (true) {}",
        greedy: "const a: string[] = []; while (true) a.push('x'.repeat(100000) + a.length)",
        deep: "const f = (): number => f() + 1; f()",
        count: "this.entity.Data.n = (this.entity.Data.n ?? 0) + 1",
    },
    Codes {
        language: Language::Rust,
        unknown_component: "world::spawn((Bad,)); let _ = me; } } #[derive(Debug, Clone)] struct \
                            Bad; impl Convert for Bad { fn to_value(&self) -> Value { \
                            Value::Bool(true) } fn from_value(_: &Value) -> Option<Self> { None } } \
                            impl Part for Bad { const NAME: &'static str = \"Transfrom\"; } mod x \
                            { fn y() {",
        wrong_value: ("me.set_data(\"x\", f32::NAN)", "is not a usable number"),
        gone: "let e = world::spawn(()); e.destroy(); e.set(Name::from(\"x\"))",
        own_mistake: (
            "let a: Vec<i32> = Vec::new(); print(a[me.to_string().len()])",
            "index out of bounds",
        ),
        endless: "loop { if self.n > dt + 5.0 { break } std::hint::black_box(me); }",
        greedy: "let mut a = Vec::new(); loop { a.push(vec![1_u8; 100_000]); \
                 std::hint::black_box(&a); }",
        deep: "fn f(n: u32) -> u32 { std::hint::black_box(f(n + 1)) + 1 } print(f(me.exists() as \
               u32))",
        count: "me.set_data(\"n\", me.data(\"n\").number() + 1.0)",
    },
    Codes {
        language: Language::Cpp,
        unknown_component: "call(op::ENTITY_SET, {entity, \"Transfrom\", 1});",
        wrong_value: (
            "entity.set_data(\"x\", Value::list({1}));",
            "expected true, false",
        ),
        gone: "Entity e = world::spawn(); e.destroy(); e.set(Name{\"x\"});",
        own_mistake: ("List<int> a; print(a[2]);", "no item 2"),
        endless: "volatile bool on = true; while (on) {}",
        greedy: "while (true) new Transform[10000];",
        deep: "struct F { static int f(volatile int n) { return f(n + 1) + n; } }; print(F::f(1));",
        count: "entity.set_data(\"n\", entity.data(\"n\").number() + 1);",
    },
];

fn problem_of(language: Language, code: &str, programs: &Path) -> String {
    let mut sim = Sim::new(Side::Server);
    let file = language.file("a", Side::Server);
    clear_scripts(&sim);
    sim.write(&file, &wrapped(language, code));
    sim.write(
        "b.luau",
        "return { tick = function(self) self.entity.Data.n = world.time() end }",
    );
    if language.is_compiled() {
        fs::copy(sim.folder.join(&file), programs.join(&file)).unwrap();
        let built = Builder::new(programs, &registry()).build();
        built.unwrap();
        sim = sim.with_programs(programs);
    }
    sim.spawn(&file);
    let other = sim.spawn("b.luau");
    sim.tick(3);
    assert!(sim.data(other, "n").is_some(), "the others run on");
    sim.scripts.problem().unwrap_or("no problem").to_owned()
}

fn clear_scripts(sim: &Sim) {
    for file in fs::read_dir(&sim.folder).unwrap().flatten() {
        if file.path().is_file() {
            fs::remove_file(file.path()).unwrap();
        }
    }
}

fn mistakes(codes: &Codes) {
    let language = codes.language;
    let place = format!("a.{}:4: ", language.ending());
    let programs = Sim::empty();
    for (code, hint) in [
        (codes.unknown_component, "no component called Transfrom"),
        codes.wrong_value,
        (codes.gone, "this entity is gone"),
        codes.own_mistake,
        (codes.endless, "this took too long"),
        (codes.greedy, "memory"),
        (codes.deep, ""),
    ] {
        if code.is_empty() {
            continue;
        }
        let problem = problem_of(language, code, &programs);
        let slow = hint == "memory" && problem.contains("too long");
        assert!(problem.contains(hint) || slow, "{code}\n{problem}");
        let interrupted = code == codes.endless && problem.starts_with(&place.replace('4', "3"));
        assert!(
            problem.starts_with(&place) || interrupted,
            "{code}\n{problem}"
        );
        assert!(problem.lines().count() == 1, "{code}\n{problem}");
    }
    fs::remove_dir_all(programs).unwrap();
}

fn changes(codes: &Codes) {
    let language = codes.language;
    let mut sim = Sim::new(Side::Server);
    clear_scripts(&sim);
    let file = language.file("a", Side::Server);
    sim.write(&file, &wrapped(language, codes.count));
    if language.is_compiled() {
        compile(&sim).unwrap();
    }
    let entity = sim.spawn(&file);
    sim.tick(30);
    sim.fine();
    assert_eq!(sim.data(entity, "n"), Some(Datum::Number(30.0)));
    std::thread::sleep(std::time::Duration::from_millis(20));

    sim.write(&file, &wrapped(language, "    this is not ( a script"));
    if language.is_compiled() {
        let problem = compile(&sim).unwrap_err();
        assert!(
            problem.contains(&format!("a.{}:4:", language.ending())),
            "{problem}"
        );
        sim.tick(60);
        sim.fine();
    } else {
        sim.tick(60);
        let problem = sim.scripts.problem().unwrap().to_owned();
        let place = format!("a.{}:4: ", language.ending());
        assert!(problem.starts_with(&place), "{problem}");
    }
    assert_eq!(sim.data(entity, "n"), Some(Datum::Number(90.0)));

    sim.write(
        &file,
        &wrapped(language, &codes.count.replacen("1", "100", 1)),
    );
    if language.is_compiled() {
        compile(&sim).unwrap();
    }
    sim.tick(60);
    sim.fine();
    let Some(Datum::Number(count)) = sim.data(entity, "n") else {
        panic!("no count");
    };
    assert!(count > 1000.0, "{count}");
}

#[test]
fn python_explains_mistakes() {
    mistakes(&CODES[0]);
    changes(&CODES[0]);
}

#[test]
fn javascript_explains_mistakes() {
    mistakes(&CODES[1]);
    changes(&CODES[1]);
}

#[test]
fn typescript_explains_mistakes() {
    mistakes(&CODES[2]);
    changes(&CODES[2]);
}

#[test]
fn rust_explains_mistakes() {
    mistakes(&CODES[3]);
    changes(&CODES[3]);
}

#[test]
fn cpp_explains_mistakes() {
    mistakes(&CODES[4]);
    changes(&CODES[4]);
}

#[test]
#[ignore = "only measures"]
fn speed() {
    const COUNT: usize = 200;
    const TICKS: u32 = 120;
    let luau = Codes {
        language: Language::Luau,
        count: "self.entity.Data.n = (self.entity.Data.n or 0) + 1",
        ..CODES[0]
    };
    let work = [
        "local n = 0 for i = 1, 1000 do n = n + i % 7 end",
        "    n = 0\n    for i in range(1000): n = n + i % 7",
        "let n = 0; for (let i = 0; i < 1000; i++) n = n + i % 7;",
        "let n: number = 0; for (let i = 0; i < 1000; i++) n = n + i % 7;",
        "let mut n = 0.0; for i in 0..1000 { n += std::hint::black_box(i as f32) % 7.0 } self.n = n",
        "volatile float s = 0; for (int i = 0; i < 1000; i++) s = s + i % 7;",
    ];
    for (codes, work) in std::iter::once(&luau).chain(&CODES).zip(work) {
        let language = codes.language;
        let mut times = Vec::new();
        for code in [codes.count, work] {
            let mut sim = Sim::new(Side::Server);
            clear_scripts(&sim);
            let file = language.file("a", Side::Server);
            sim.write(&file, &wrapped(language, code));
            if language.is_compiled() {
                compile(&sim).unwrap();
            }
            for _ in 0..COUNT {
                sim.spawn(&file);
            }
            let start = std::time::Instant::now();
            sim.tick(1);
            let first = start.elapsed();
            let start = std::time::Instant::now();
            sim.tick(TICKS);
            sim.fine();
            let each = start.elapsed().as_secs_f64() * 1e6 / f64::from(TICKS) / COUNT as f64;
            times.push(format!(
                "{each:.2} us (first tick {:.0} ms)",
                first.as_secs_f64() * 1e3
            ));
        }
        println!("{}: {}", language.name(), times.join(", loop of 1000: "));
    }
}

#[test]
fn code_editors_get_help_for_every_language() {
    let folder = Sim::empty();
    let all = Language::ALL.into_iter().collect();
    write_editor_files(&folder, &registry(), &all).unwrap();
    for file in [
        TYPES_FILE,
        ".luaurc",
        "tsconfig.json",
        ".narcoleptic/narcoleptic.d.ts",
        ".narcoleptic/python/narcoleptic.pyi",
        ".narcoleptic/rust/Cargo.toml",
        ".narcoleptic/cpp/narcoleptic.hpp",
        "compile_flags.txt",
    ] {
        assert!(folder.join(file).is_file(), "{file}");
    }
    if let Some(copy) = std::env::var_os("KEEP_EDITOR_FILES") {
        fs::rename(&folder, copy).unwrap();
    } else {
        fs::remove_dir_all(folder).unwrap();
    }
}

#[test]
fn cpp_classes_need_their_own_names() {
    let folder = Sim::empty();
    let code = wrapped(Language::Cpp, "");
    for file in ["a.cpp", "b.cpp"] {
        fs::write(folder.join(file), &code).unwrap();
    }
    let built = Builder::new(&folder, &registry()).build().unwrap_err();
    assert_eq!(
        built.text,
        "two C++ scripts have a class called A. Rename one of them"
    );
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn scripts_cannot_reach_files_or_other_programs() {
    for (language, code, hint) in [
        (Language::Python, "    import os", "there is no module os"),
        (
            Language::Python,
            "    import socket",
            "there is no module socket",
        ),
        (Language::Python, "    open('b.luau')", "open"),
        (Language::Python, "    eval('1')", "eval"),
        (Language::JavaScript, "require('fs')", "require"),
        (Language::JavaScript, "eval('1')", "eval"),
        (Language::JavaScript, "process.exit()", "process"),
        (
            Language::Rust,
            "std::fs::read(\"b.luau\").unwrap(); let _ = (me, dt);",
            "not supported",
        ),
    ] {
        let programs = Sim::empty();
        let problem = problem_of(language, code, &programs);
        fs::remove_dir_all(programs).unwrap();
        assert!(
            problem != "no problem" && problem.contains(hint),
            "{code}: {problem}"
        );
    }
}

#[test]
fn examples_in_the_guide_work() {
    let guide = include_str!("../../../docs/languages.md");
    let programs = Sim::empty();
    let mut count = 0;
    for (fence, language) in [
        ("```python\n", Language::Python),
        ("```ts\n", Language::TypeScript),
        ("```rust\n", Language::Rust),
        ("```cpp\n", Language::Cpp),
    ] {
        for rest in guide.split(fence).skip(1) {
            count += 1;
            let text = rest.split("```").next().unwrap();
            let file = language.file("lamp", Side::Server);
            let mut sim = Sim::new(Side::Server);
            clear_scripts(&sim);
            sim.write(&file, text);
            if language.is_compiled() {
                fs::write(programs.join(&file), text).unwrap();
                Builder::new(&programs, &registry()).build().unwrap();
                sim = sim.with_programs(&programs);
            }
            let lamp = sim.spawn(&file);
            let player = sim.world.spawn((Transform::default(), Data::default()));
            sim.world
                .insert(lamp, narcoleptic_scene::PointLight::default());
            sim.tick(1);
            for lit in [false, true] {
                sim.scripts.used(&mut sim.world, lamp, player);
                sim.fine();
                let light = sim.world.get::<narcoleptic_scene::PointLight>(lamp);
                assert_eq!(light.is_some(), lit, "{}", language.name());
            }
            assert_eq!(sim.data(player, "coins"), Some(Datum::Number(2.0)));
            let place = sim.world.get::<Transform>(lamp).unwrap().translation;
            assert!((place.y - 0.2).abs() < 1e-5);
        }
    }
    assert_eq!(count, 4);
    fs::remove_dir_all(programs).unwrap();
}
