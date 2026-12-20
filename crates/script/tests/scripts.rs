use std::{
    cell::RefCell,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

use glam::{Quat, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::{Entity, Registry, World};
use narcoleptic_physics::{Actions, Body, Movement, Physics, PlayerInput, PlayerIntent};
use narcoleptic_physics::{Collider, ColliderShape, Velocity};
use narcoleptic_scene::{Data, Datum, Name, Parent, Scripts, Transform};
use narcoleptic_script::{
    Kind, Message, Note, ScriptRunner, Side, UiChange, UiEvent, View, definitions,
};

const DT: f32 = 1.0 / 60.0;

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
    fn new(side: Side) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("narcoleptic-script-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        let mut registry = Registry::default();
        narcoleptic_scene::register_components(&mut registry);
        narcoleptic_physics::register_components(&mut registry);
        let assets = Rc::new(Assets::new(&folder));
        Self {
            folder,
            world: World::new(),
            scripts: ScriptRunner::new(side, registry, assets),
        }
    }

    fn write(&self, file: &str, text: &str) {
        fs::write(self.folder.join(file), text).unwrap();
    }

    fn spawn(&mut self, file: &str) -> Entity {
        let scripts = Scripts(vec![file.into()]);
        self.world.spawn((scripts, Transform::default()))
    }

    fn with(side: Side, text: &str) -> (Self, Entity) {
        let file = match side {
            Side::Server => "a.luau",
            Side::Client => "a.client.luau",
            Side::Movement => "a.move.luau",
        };
        let mut sim = Self::new(side);
        sim.write(file, text);
        let entity = sim.spawn(file);
        (sim, entity)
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
}

fn problem_of(side: Side, code: &str) -> String {
    let text = format!("local t = {{}}\nfunction t:start()\n{code}\nend\nreturn t");
    let (mut sim, _) = Sim::with(side, &text);
    sim.tick(2);
    sim.scripts.problem().unwrap_or("no problem").to_owned()
}

#[test]
fn scripts_read_and_change_components() {
    let (mut sim, entity) = Sim::with(
        Side::Server,
        r#"
        local t = {}
        function t:start()
            local e = self.entity
            assert(e.Name == nil and e.Collider == nil and not e.Parent)
            e.Name = "Box"
            e.Collider = { shape = { Box = vector.create(1, 2, 3) }, sensor = true }
            assert(e.Name == "Box" and tostring(e):find("Box"))
            assert(e.Collider.shape.Box == vector.create(1, 2, 3))
            assert(e.Collider.friction > 0.59 and e.Collider.sensor)
            e.Collider.shape = "Hull"
            assert(e.Collider.shape == "Hull")
            e.Transform.translation += vector.create(0, 5, 0)
            e.Transform.rotation = rotation.around(vector.create(0, 1, 0), 90)
            local ahead = e.Transform.rotation:forward()
            assert(vector.magnitude(ahead - vector.create(-1, 0, 0)) < 1e-5)
            local towards = rotation.towards(vector.create(-1, 0, 0))
            assert(vector.magnitude(towards * vector.create(0, 0, -1) - ahead) < 1e-5)
            local none = towards * towards:inverse()
            assert(vector.magnitude(none:forward() - vector.create(0, 0, -1)) < 1e-5)

            local child = world.spawn({
                Name = "Child",
                Parent = e,
                Transform = { translation = vector.create(0, 0, -2) },
            })
            assert(child.Parent == e and world.find("Child") == child)
            assert(vector.magnitude(child:position() - vector.create(-2, 5, 0)) < 1e-5)
            assert(#world.each("Transform") == 2 and world.find("Nobody") == nil)
            child.Name = nil
            assert(child.Name == nil)

            local seen = { [child] = true }
            assert(seen[world.each("Parent")[1]])

            assert(e.Data.missing == nil)
            e.Data.count = 1
            e.Data.count += 2
            e.Data.label = "hi"
            e.Data.open = false
            e.Data.place = vector.create(1, 2, 3)
            e.Data.friend = child
            assert(e.Data.friend == child and e.Data.open == false and e.Data.label == "hi")
            e.Data.label = nil
            assert(e.Data.label == nil)
        end
        function t:tick(dt)
            self.entity.Data.time = world.time()
            self.entity.Data.ticks = (self.entity.Data.ticks or 0) + 1
        end
        return t
        "#,
    );
    sim.tick(61);
    sim.fine();
    let place = *sim.world.get::<Transform>(entity).unwrap();
    assert_eq!(place.translation, Vec3::Y * 5.0);
    let turn = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    assert!(place.rotation.abs_diff_eq(turn, 1e-6));
    let collider = sim.world.get::<Collider>(entity).unwrap().clone();
    assert!(collider.shape == ColliderShape::Hull && collider.sensor);
    assert_eq!(sim.data(entity, "count"), Some(Datum::Number(3.0)));
    assert_eq!(sim.data(entity, "ticks"), Some(Datum::Number(61.0)));
    assert!(matches!(sim.data(entity, "friend"), Some(Datum::Entity(e)) if e != entity));
    let Some(Datum::Number(time)) = sim.data(entity, "time") else {
        panic!("no time");
    };
    assert!((time - 1.0).abs() < 1e-4);
}

#[test]
fn mistakes_are_explained_with_their_line() {
    for (code, hints) in [
        ("self.entity.Transfrom = {}", vec!["a.luau:3:", "Transfrom"]),
        ("self.entity.Transform.x = 1", vec!["x", "translation"]),
        (
            "self.entity.Transform.translation = 1",
            vec!["expected a vector, found number"],
        ),
        (
            "self.entity.Transform.translation = vector.create(0/0, 0, 0)",
            vec!["usable number"],
        ),
        (
            "self.entity.Transform.scale = vector.create(1/0, 0, 0)",
            vec!["usable number"],
        ),
        (
            "self.entity.Collider = { shape = 'Round' }",
            vec!["shape", "Round", "Hull"],
        ),
        (
            "self.entity.Collider = { shape = 'Box' }",
            vec!["Box needs a value"],
        ),
        (
            "self.entity.Collider = { shape = { Sphere = 'big' } }",
            vec!["shape: Sphere: expected a number"],
        ),
        ("world.spawn({ Name = 3 })", vec!["Name", "expected text"]),
        (
            "local e = world.spawn({}) e:destroy() e.Name = 'x'",
            vec!["a.luau:3:", "gone"],
        ),
        ("self.entity.Data.list = {}", vec!["found table"]),
        ("world.player()", vec!["no player of its own"]),
        ("screen.show('a', 'b')", vec!["only client scripts"]),
        (
            "sound.play('../x.wav', vector.zero)",
            vec!["not a file inside"],
        ),
        (
            "local nothing = nil\nprint(nothing.field)",
            vec!["a.luau:4:", "index nil"],
        ),
        ("error('my own words')", vec!["a.luau:3: my own words"]),
        ("rotation.around(vector.zero, 3)", vec!["no direction"]),
    ] {
        let problem = problem_of(Side::Server, code);
        for hint in hints {
            assert!(problem.contains(hint), "{code}\n{problem}");
        }
        assert!(!problem.contains("traceback"), "{problem}");
    }
    let (mut sim, _) = Sim::with(Side::Server, "return 5");
    sim.tick(1);
    assert!(sim.scripts.problem().unwrap().contains("return a table"));
    let (mut sim, _) = Sim::with(Side::Server, "local t = {\nreturn t");
    sim.tick(1);
    assert!(sim.scripts.problem().unwrap().contains("a.luau:2:"));
}

#[test]
fn scripts_cannot_leave_the_sandbox() {
    for code in [
        "assert(io == nil and os.execute == nil and os.remove == nil and package == nil)",
        "assert(loadstring == nil and getfenv == nil and setfenv == nil and newproxy == nil)",
        "assert(not pcall(function() math.huge = 1 end))",
        "assert(not pcall(function() getmetatable('').__index = nil end))",
        "assert(not pcall(function() world.spawn = nil end))",
        "assert(not pcall(require, '../a'))",
        "assert(not pcall(require, '/etc/passwd'))",
        "assert(getmetatable(self.entity) ~= nil and not pcall(function() getmetatable(self.entity).__index = nil end))",
    ] {
        assert_eq!(problem_of(Side::Server, code), "no problem", "{code}");
    }
    let outside = std::env::temp_dir().join("narcoleptic-outside.luau");
    fs::write(&outside, "return {}").unwrap();
    let problem = problem_of(Side::Server, "require('../narcoleptic-outside')");
    fs::remove_file(outside).unwrap();
    assert!(problem.contains("not a file inside"), "{problem}");

    let mut sim = Sim::new(Side::Server);
    sim.write(
        "a.luau",
        "shared = 5 return { start = function() other = 1 end }",
    );
    sim.write("b.luau", "assert(shared == nil and other == nil) return {}");
    let a = sim.spawn("a.luau");
    sim.tick(1);
    sim.spawn("b.luau");
    sim.tick(1);
    sim.fine();
    assert!(sim.world.contains(a));
}

#[test]
fn runaway_scripts_are_stopped_and_others_go_on() {
    for (code, hint) in [
        ("while true do end", "too long"),
        (
            "while true do pcall(function() while true do end end) end",
            "too long",
        ),
        (
            "string.find(string.rep('a', 60000), string.rep('a*', 60) .. 'b')",
            "too long",
        ),
        (
            "coroutine.wrap(function() while true do end end)()",
            "too long",
        ),
        (
            "local t = {} while true do t[#t + 1] = string.rep('x', 100000) .. #t end",
            "not enough memory",
        ),
    ] {
        let mut sim = Sim::new(Side::Server);
        sim.write("bad.luau", &format!("return {{ tick = function(self) self.entity.Data.tries = (self.entity.Data.tries or 0) + 1 {code} end }}"));
        sim.write("good.luau", "return { tick = function(self) self.entity.Data.ticks = (self.entity.Data.ticks or 0) + 1 end }");
        let bad = sim.spawn("bad.luau");
        let good = sim.spawn("good.luau");
        let started = Instant::now();
        sim.tick(10);
        assert!(started.elapsed() < Duration::from_secs(2), "{code}");
        assert_eq!(sim.data(bad, "tries"), Some(Datum::Number(1.0)), "{code}");
        assert_eq!(sim.data(good, "ticks"), Some(Datum::Number(10.0)), "{code}");
        let problem = sim.scripts.problem().unwrap();
        let slow = hint == "not enough memory" && problem.contains("too long");
        assert!(problem.contains(hint) || slow, "{code}: {problem}");
        assert!(
            sim.scripts.memory() < 8 << 20,
            "{code}: {}",
            sim.scripts.memory()
        );
    }
}

#[test]
fn ordinary_mistakes_do_not_stop_a_script() {
    let (mut sim, entity) = Sim::with(
        Side::Server,
        "return { tick = function(self)
            local data = self.entity.Data
            data.ticks = (data.ticks or 0) + 1
            if data.ticks == 2 then error('once') end
        end }",
    );
    sim.tick(5);
    assert!(sim.scripts.problem().unwrap().contains("once"));
    assert_eq!(sim.data(entity, "ticks"), Some(Datum::Number(5.0)));
}

#[test]
fn changed_files_are_reloaded_and_keep_their_state() {
    let mut sim = Sim::new(Side::Server);
    sim.write("amount.luau", "return { by = 1 }");
    let script = "local amount = require('amount')
        local t = {}
        function t:start() self.total = 100 end
        function t:add() self.total += amount.by end
        function t:tick() self:add() self.entity.Data.total = self.total end
        return t";
    sim.write("a.luau", script);
    let entity = sim.spawn("a.luau");
    let total = |sim: &Sim| match sim.data(entity, "total") {
        Some(Datum::Number(total)) => total,
        other => panic!("{other:?}"),
    };
    sim.tick(29);
    assert_eq!(total(&sim), 129.0);

    sim.write("amount.luau", "return { by = 1000 }");
    sim.tick(1);
    assert_eq!(total(&sim), 1129.0);

    sim.write("a.luau", "this is not a script");
    sim.tick(30);
    assert!(sim.scripts.problem().unwrap().contains("a.luau:1:"));
    assert_eq!(total(&sim), 31129.0);

    sim.write("a.luau", &script.replace("+=", "-="));
    sim.tick(30);
    sim.fine();
    assert_eq!(total(&sim), 31129.0 + 29.0 * 1000.0 - 1000.0);

    fs::remove_file(sim.folder.join("amount.luau")).unwrap();
    sim.tick(30);
    assert!(sim.scripts.problem().unwrap().contains("amount.luau"));
    sim.write("amount.luau", "return { by = 0 }");
    sim.tick(30);
    sim.fine();
    assert!(sim.world.contains(entity));
}

#[test]
fn a_script_that_never_loaded_starts_once_it_is_fixed() {
    let (mut sim, entity) = Sim::with(Side::Server, "oops");
    sim.tick(10);
    assert!(sim.scripts.problem().is_some());
    sim.write(
        "a.luau",
        "return { start = function(self) self.entity.Data.started = true end }",
    );
    sim.tick(25);
    sim.fine();
    assert_eq!(sim.data(entity, "started"), Some(Datum::Bool(true)));
}

#[test]
fn scripts_start_and_end_with_their_entity() {
    let mut sim = Sim::new(Side::Server);
    sim.write(
        "a.luau",
        "local t = {}
        function t:start()
            self.log = world.find('Log')
            self.log.Data.started = (self.log.Data.started or 0) + 1
        end
        function t:tick() if self.log.Data.stop then self.entity:destroy() end end
        function t:removed()
            assert(not self.entity:exists())
            self.log.Data.removed = (self.log.Data.removed or 0) + 1
        end
        return t",
    );
    sim.write(
        "maker.luau",
        "return { start = function()
            for i = 1, 3 do world.spawn({ Scripts = { 'a.luau' } }) end
        end }",
    );
    let log = sim.world.spawn((Name::new("Log"), Data::default()));
    let maker = sim.spawn("maker.luau");
    sim.tick(5);
    assert_eq!(sim.data(log, "started"), Some(Datum::Number(3.0)));
    assert_eq!(sim.scripts.len(), 4);
    let mut data = sim.world.get_mut::<Data>(log).unwrap();
    data.0.insert("stop".into(), Datum::Bool(true));
    drop(data);
    sim.tick(2);
    assert_eq!(sim.data(log, "removed"), Some(Datum::Number(3.0)));
    sim.world.despawn(maker);
    sim.tick(1);
    assert!(sim.scripts.is_empty());
    sim.fine();
}

#[test]
fn events_reach_the_nearest_script_that_wants_them() {
    let mut sim = Sim::new(Side::Server);
    sim.write("quiet.luau", "return {}");
    sim.write(
        "a.luau",
        "local t = {}
        function t:touched(other) self.entity.Data.touched = other end
        function t:left(other) self.entity.Data.touched = nil end
        function t:used(player) self.entity.Data.user = player end
        return t",
    );
    let top = sim.spawn("a.luau");
    let middle = sim.spawn("quiet.luau");
    sim.world.insert(middle, Parent(top));
    let bottom = sim.world.spawn((Parent(middle), Transform::default()));
    let other = sim.world.spawn((Transform::default(),));
    sim.tick(1);
    sim.scripts.touched(&mut sim.world, bottom, other, true);
    sim.scripts.used(&mut sim.world, bottom, other);
    assert_eq!(sim.data(top, "touched"), Some(Datum::Entity(other)));
    assert_eq!(sim.data(top, "user"), Some(Datum::Entity(other)));
    sim.scripts.touched(&mut sim.world, bottom, other, false);
    assert_eq!(sim.data(top, "touched"), None);
    sim.scripts.touched(&mut sim.world, other, top, true);
    sim.fine();
}

#[test]
fn client_scripts_only_change_what_they_created() {
    let (mut sim, entity) = Sim::with(
        Side::Client,
        "local t = {}
        function t:start()
            local e = self.entity
            for _, change in {
                function() e.Transform.translation = vector.zero end,
                function() e.Name = 'mine' end,
                function() e.Data.x = 1 end,
                function() e:destroy() end,
            } do
                local ok, message = pcall(change)
                assert(not ok and tostring(message):find('belongs to the server'), message)
            end
            self.light = world.spawn({ Parent = e, Transform = {}, PointLight = {} })
            self.light.PointLight.candela = 5
            assert(world.player() == e)
            screen.show('b', 'two')
            screen.show('a', 'one')
            screen.show('c', 'three')
            screen.show('c', nil)
            sound.play('x.wav', vector.one, 0.5)
        end
        return t",
    );
    sim.scripts.set_players([entity]);
    sim.tick(1);
    sim.fine();
    assert_eq!(sim.world.len(), 2);
    assert_eq!(sim.scripts.screen(), ["one", "two"]);
    let sounds = sim.scripts.take_sounds();
    assert!(sounds.len() == 1 && sounds[0].file == "x.wav" && sounds[0].position == Vec3::ONE);
    assert!(sim.scripts.take_sounds().is_empty());
    sim.world.despawn(entity);
    sim.tick(1);
    assert_eq!(sim.world.len(), 0);
}

#[test]
fn each_side_runs_its_own_scripts() {
    for (side, expected) in [(Side::Server, "server"), (Side::Client, "client")] {
        let mut sim = Sim::new(side);
        for name in ["server", "client"] {
            let file = if name == "client" {
                "a.client.luau"
            } else {
                "a.luau"
            };
            sim.write(file, &format!("print('loaded') return {{ tick = function() sound.play('{name}', vector.zero) end }}"));
        }
        let both = Scripts(vec!["a.luau".into(), "a.client.luau".into()]);
        sim.world.spawn((both,));
        sim.tick(1);
        sim.fine();
        let sounds = sim.scripts.take_sounds();
        assert!(sounds.len() == 1 && sounds[0].file == expected);
    }
}

#[test]
fn chance_is_the_same_every_time() {
    let run = || {
        let (mut sim, entity) = Sim::with(
            Side::Server,
            "return { tick = function(self) self.entity.Velocity = { linear = vector.create(math.random(), math.random(), 0) } end }",
        );
        sim.tick(10);
        sim.fine();
        sim.world.get::<Velocity>(entity).unwrap().linear
    };
    let first = run();
    assert!(first.x != first.y && first == run());
}

#[test]
fn the_examples_in_the_guide_work() {
    let guide = include_str!("../../../docs/scripting.md");
    let examples: Vec<&str> = guide
        .split("```lua\n")
        .skip(1)
        .map(|rest| rest.split("```").next().unwrap())
        .collect();
    assert_eq!(examples.len(), 11);
    for text in examples {
        let client = ["PointLight = { candela = 200 }", "camera.", "ui."];
        let side = if text.contains("Mover") {
            Side::Movement
        } else if client.iter().any(|part| text.contains(part)) {
            Side::Client
        } else {
            Side::Server
        };
        let (mut sim, entity) = Sim::with(side, text);
        sim.scripts.set_saves(Some(sim.folder.join("saves")));
        let player = sim.world.spawn((Transform::default(), Data::default()));
        let health = [("health".to_owned(), Datum::Number(5.0))];
        let target = sim.world.spawn((
            Transform::from_translation(Vec3::NEG_Z * 9.0),
            Collider::default(),
            Data(health.into()),
        ));
        let jump = intent(|input| (input.held, input.pressed) = (3, 3));
        if side == Side::Movement {
            let mut body = Body::default();
            body.motion.grounded = true;
            assert!(
                sim.scripts
                    .steer(&mut sim.world, entity, &mut body, &jump, DT)
            );
            assert!(body.motion.velocity.y > 5.0 && body.state["jumps"] == Datum::Number(1.0));
            continue;
        }
        if side == Side::Client {
            let data = [("health".to_owned(), Datum::Number(50.0))];
            sim.world.insert(entity, Data(data.into()));
            sim.scripts.set_players([entity]);
            sim.scripts.set_input(jump);
        } else {
            sim.scripts.set_inputs([(entity, jump)]);
            narcoleptic_scene::update_transforms(&mut sim.world);
            let physics = Rc::new(RefCell::new(Physics::follower()));
            physics
                .borrow_mut()
                .follow(&mut sim.world, &Assets::new(&sim.folder));
            sim.scripts.set_physics(physics);
        }
        sim.tick(2);
        let view = sim.scripts.frame(&mut sim.world, DT, 1.0, View::default());
        assert_eq!(view.is_some(), text.contains("camera."), "{text}");
        assert_eq!(
            sim.scripts.panels().len(),
            2 * usize::from(text.contains("ui."))
        );
        sim.scripts.used(&mut sim.world, entity, player);
        if text.contains("blaster") {
            assert_eq!(sim.data(target, "health"), Some(Datum::Number(3.0)));
        }
        if text.contains("shop") {
            assert_eq!(sim.data(player, "coins"), Some(Datum::Number(1.0)));
        }
        if text.contains("merchant") {
            let data = [("coins".to_owned(), Datum::Number(7.0))];
            sim.world.insert(player, Data(data.into()));
            let message = Message {
                entity,
                name: "buy".into(),
                data: Note::Nil,
                player: Some(player),
            };
            sim.scripts.message(&mut sim.world, &message);
            assert_eq!(sim.data(player, "coins"), Some(Datum::Number(2.0)));
            assert_eq!(sim.scripts.take_messages().len(), 1);
        }
        if text.contains("save.") {
            assert!(sim.folder.join("saves/game/slot1.save").is_file());
        }
        sim.fine();
    }
}

#[test]
fn definitions_describe_everything_scripts_can_use() {
    let mut registry = Registry::default();
    narcoleptic_scene::register_components(&mut registry);
    narcoleptic_physics::register_components(&mut registry);
    let text = definitions(&registry);
    for info in registry.iter() {
        let line = format!("\n    {}: ", info.name);
        assert_eq!(text.matches(&line).count(), 2, "{}\n{text}", info.name);
    }
    for wanted in [
        "export type PointLight = {\n    color: vector?,\n    candela: number?,",
        "export type BodyKind = \"Dynamic\" | \"Kinematic\"",
        "{ Box: vector } | { Sphere: number }",
        "    Data: { [string]: Datum }?\n",
        "export type Datum = boolean | number | string | vector | Entity\n",
        "    Parent: Entity?\n",
        "    Scripts: { string }?\n",
        "    rotation: Rotation?,",
    ] {
        assert!(text.contains(wanted), "{wanted}\n{text}");
    }
    let mut code = String::new();
    for block in text.split("\ndeclare ").skip(1) {
        let Some((library, rest)) = block.split_once(": {\n") else {
            continue;
        };
        let names: Vec<&str> = rest
            .lines()
            .take_while(|line| *line != "}")
            .filter_map(|line| line.trim().split_once(':'))
            .map(|(name, _)| name)
            .collect();
        for name in &names {
            code += &format!("assert({library}.{name} ~= nil, '{library}.{name}')\n");
        }
        let count = names.len();
        code += &format!("do local n = 0 for _ in {library} do n += 1 end ");
        code += &format!("assert(n == {count}, '{library}') end\n");
    }
    assert!(code.contains("save.write") && code.contains("world.cast"));
    assert_eq!(problem_of(Side::Client, &code), "no problem");
    let (left, right) = (text.matches('{').count(), text.matches('}').count());
    assert_eq!(left, right);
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

#[test]
fn movement_scripts_change_only_their_body() {
    let (mut sim, entity) = Sim::with(
        Side::Movement,
        r#"
        local m = {}
        local SPEED = 4
        function m.speed(self)
            return SPEED * (self.state.boost or 1)
        end
        function m:move(input, dt)
            assert(self.entity.Name == "Hero" and self.position.y == 1)
            assert(math.random == nil and not pcall(world.time) and not pcall(world.players))
            assert(not pcall(sound.play, "a.wav", self.position))
            assert(not pcall(world.spawn, { Name = "x" }))
            assert(not pcall(function() self.entity.Name = "Other" end))
            assert(not pcall(function() self.entity:send("hello") end))
            assert(world.gravity() == 9.81 or world.gravity() > 9.8)
            if input:pressed("fire") then
                self.state.boost = 2
                self.state.way = input:aim()
                self.state.who = self.entity
            end
            self:walk(input:direction() * self:speed(), 1e6)
            self:fall()
            if input:held("jump") then
                self:jump(2)
            end
            self:turn(vector.create(-1, 0, 0))
        end
        return m
        "#,
    );
    sim.world.insert(entity, Name::new("Hero"));
    let mut body = Body {
        feet: Vec3::Y,
        ..Default::default()
    };
    let walk = intent(|input| {
        input.set_stick(0, glam::Vec2::Y);
        input.pressed = 2;
    });
    let steered = sim
        .scripts
        .steer(&mut sim.world, entity, &mut body, &walk, DT);
    sim.fine();
    assert!(steered);
    let expected = Vec3::new(0.0, -9.81 * DT, -8.0);
    assert!(body.motion.velocity.distance(expected) < 1e-4, "{body:?}");
    assert_eq!(body.state["boost"], Datum::Number(2.0));
    assert_eq!(body.state["way"], Datum::Vector(Vec3::NEG_Z));
    assert_eq!(body.state["who"], Datum::Entity(entity));
    assert!((body.rotation * Vec3::NEG_Z).distance(Vec3::NEG_X) < 1e-4);

    let jump = intent(|input| input.held = 1);
    sim.scripts
        .steer(&mut sim.world, entity, &mut body, &jump, DT);
    let up = body.motion.velocity.y;
    assert!((up * up / (2.0 * 9.81) - 2.0).abs() < 1e-3, "{up}");
    assert!(!body.motion.grounded);
}

#[test]
fn broken_movement_scripts_leave_the_body_alone() {
    for (code, wanted) in [
        ("self.velocity = nil", "vector"),
        ("self.velocity = vector.create(0 / 0, 0, 0)", "not usable"),
        ("self.state.deep = { 1 }", "state.deep"),
        ("input:held('dance')", "jump, fire"),
        ("while true do end", "too long"),
    ] {
        let text = format!("local m = {{}}\nfunction m:move(input)\n{code}\nend\nreturn m");
        let (mut sim, entity) = Sim::with(Side::Movement, &text);
        let mut body = Body::default();
        let before = body.clone();
        let walk = intent(|_| {});
        let steered = sim
            .scripts
            .steer(&mut sim.world, entity, &mut body, &walk, DT);
        assert!(!steered && body == before, "{code}");
        let problem = sim.scripts.problem().unwrap_or_default();
        assert!(problem.contains(wanted), "{code}: {problem}");
    }
}

#[test]
fn casts_and_searches_find_whole_things() {
    let (mut sim, entity) = Sim::with(
        Side::Client,
        r#"
        local t = {}
        function t:start()
            local down = vector.create(0, -1, 0)
            local hit = world.cast(vector.create(0, 5, 0), down, 100)
            assert(hit.entity.Name == "Box" and math.abs(hit.position.y - 1) < 1e-3)
            assert(hit.normal.y > 0.99 and math.abs(hit.distance - 4) < 1e-3)
            local box = hit.entity
            assert(world.cast(vector.create(0, 5, 0), down, 3) == nil)
            assert(world.cast(vector.create(0, 5, 0), down, 100, { ignore = box }) == nil)
            assert(world.cast(vector.create(0.7, 5, 0), down, 100) == nil)
            assert(world.cast(vector.create(0.7, 5, 0), down, 100, { radius = 0.4 }).entity == box)
            assert(world.near(vector.create(0, 2, 0), 1.5)[1] == box)
            assert(#world.near(vector.create(0, 9, 0), 1.5) == 0)
            assert(not pcall(world.cast, vector.zero, down, 1, { ignores = box }))
            self.done = true
            screen.show("done", "yes")
        end
        return t
        "#,
    );
    let parent = sim.world.spawn((
        Name::new("Box"),
        Transform::from_translation(Vec3::Y * 0.5),
        Scripts(vec![]),
    ));
    sim.world.spawn((
        Name::new("Part"),
        Transform::default(),
        Parent(parent),
        Collider::default(),
    ));
    let _ = entity;
    narcoleptic_scene::update_transforms(&mut sim.world);
    sim.tick(1);
    sim.fine();
    assert_eq!(sim.scripts.screen(), ["yes"]);
}

#[test]
fn messages_arrive_with_their_contents() {
    let (mut sim, entity) = Sim::with(
        Side::Client,
        r#"
        local t = {}
        function t:start()
            self.entity:send("hello", { list = { 1, 2 }, who = self.entity })
            assert(not pcall(function() self.entity:send("", 1) end))
            assert(not pcall(function() self.entity:send("x", print) end))
            assert(not pcall(function() self.entity:send("x", string.rep("a", 20000)) end))
            assert(not pcall(function() world.spawn({ Name = "own" }):send("x") end))
            local loop = {}
            loop.loop = loop
            assert(not pcall(function() self.entity:send("x", loop) end))
        end
        function t:message(name, data, player)
            assert(name == "answer" and data[2] == nil and data[1].who == self.entity and not player)
            screen.show("got", "got it")
        end
        return t
        "#,
    );
    sim.tick(1);
    sim.fine();
    let sent = sim.scripts.take_messages();
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0].entity, sent[0].name.as_str()), (entity, "hello"));
    let inner = [("who".to_owned(), Note::Entity(entity.to_bits()))];
    let message = Message {
        entity,
        name: "answer".into(),
        data: Note::List(vec![Note::Table(inner.into())]),
        player: None,
    };
    sim.scripts.message(&mut sim.world, &message);
    sim.fine();
    assert_eq!(sim.scripts.screen(), ["got it"]);
}

#[test]
fn saves_survive_and_old_ones_are_readable() {
    let code = r#"
        assert(save.read("one") == nil and #save.list() == 0)
        save.write("one", 1, { level = "a", place = vector.create(1, 2, 3), list = { true } })
        save.write("one", 2, { level = "b" })
        save.write("two", 1, 5)
        local data, version = save.read("one")
        assert(data.level == "b" and version == 2)
        assert(table.concat(save.list(), ",") == "one,two")
        assert(not pcall(save.write, "../up", 1, 1) and not pcall(save.read, ""))
        assert(not pcall(save.write, "entity", 1, self.entity))
        save.delete("two")
        save.delete("never")
        assert(#save.list() == 1)
    "#;
    let text = format!("local t = {{}}\nfunction t:start()\n{code}\nend\nreturn t");
    let (mut sim, _) = Sim::with(Side::Server, &text);
    sim.scripts.set_saves(Some(sim.folder.join("saves")));
    sim.tick(1);
    sim.fine();
    let file = sim.folder.join("saves/game/one.save");
    assert!(file.is_file());
    fs::write(&file, "(version: 2, da").unwrap();
    let code = "local data, version = save.read('one') assert(data.level == 'a' and version == 1)
        assert(data.place == vector.create(1, 2, 3) and data.list[1] == true)";
    let text = format!("local t = {{}}\nfunction t:start()\n{code}\nend\nreturn t");
    let (mut again, _) = Sim::with(Side::Server, &text);
    again.scripts.set_saves(Some(sim.folder.join("saves")));
    again.tick(1);
    again.fine();
    assert!(problem_of(Side::Server, "save.write('a', 1, 1)").contains("isn't possible here"));
}

#[test]
fn menus_are_described_and_answer() {
    let (mut sim, entity) = Sim::with(
        Side::Client,
        r##"
        local t = {}
        function t:start()
            self.count = 0
            self:show()
            assert(not pcall(ui.show, "bad", ui.text("a", { colour = "red" })))
            assert(not pcall(ui.show, "bad", ui.text("a", { color = "red" })))
            assert(not pcall(ui.show, "bad", ui.text("a"), { at = "middle" }))
            assert(not pcall(ui.show, "bad", { "a" }))
            assert(not pcall(ui.show, "bad", ui.button("a")))
        end
        function t:show()
            ui.show("menu", ui.column({
                background = "#10203080",
                ui.text(`Count {self.count}`, { size = 30 }),
                false,
                if self.count > 5 then ui.text("Many") else nil,
                ui.button("More", function() self.count += 1 self:show() end),
                ui.slider(0.5, function(value) self.count = value * 100 self:show() end),
            }), { menu = true, cancelled = function() ui.hide("menu") end })
        end
        return t
        "##,
    );
    sim.tick(1);
    sim.fine();
    let text = |sim: &Sim| {
        let panels = sim.scripts.panels();
        match &panels["menu"].element.children[0].kind {
            Kind::Text(text) => text.clone(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(text(&sim), "Count 0");
    let mut act = |path: &[usize], change| {
        let event = UiEvent {
            panel: "menu".into(),
            path: path.to_vec(),
            change,
        };
        sim.scripts.ui_event(&mut sim.world, &event);
        assert_eq!(sim.scripts.problem(), None);
        let there = sim.scripts.panels().contains_key("menu");
        there.then(|| text(&sim))
    };
    assert_eq!(act(&[1], UiChange::Clicked).unwrap(), "Count 1");
    assert_eq!(act(&[0], UiChange::Clicked).unwrap(), "Count 1");
    assert_eq!(act(&[9, 9], UiChange::Clicked).unwrap(), "Count 1");
    assert_eq!(act(&[2], UiChange::Moved(0.25)).unwrap(), "Count 25");
    assert_eq!(act(&[], UiChange::Cancelled), None);

    let (mut sim, _) = Sim::with(
        Side::Client,
        "local t = {} function t:start() ui.show('a', ui.text('b')) end return t",
    );
    let _ = entity;
    sim.tick(1);
    assert_eq!(sim.scripts.panels().len(), 1);
    let all: Vec<Entity> = sim.world.entities().collect();
    all.into_iter().for_each(|entity| {
        sim.world.despawn(entity);
    });
    sim.tick(1);
    assert_eq!(
        sim.scripts.panels().len(),
        0,
        "they leave with their script"
    );
}

#[test]
fn client_scripts_can_move_the_camera_and_the_aim() {
    let (mut sim, _) = Sim::with(
        Side::Client,
        r#"
        local t = {}
        function t:frame(dt)
            assert(camera.position() == vector.create(1, 2, 3))
            if input:held("fire") then
                local way = vector.create(1, 0, 0)
                camera.set(self.entity:position() + vector.create(0, 9, 0), rotation.towards(way), 90)
                input:set_aim(way)
            end
        end
        return t
        "#,
    );
    let view = View {
        position: Vec3::new(1.0, 2.0, 3.0),
        ..Default::default()
    };
    sim.tick(1);
    sim.scripts.set_input(intent(|_| {}));
    assert_eq!(sim.scripts.frame(&mut sim.world, DT, 0.5, view), None);
    sim.scripts.set_input(intent(|input| input.held = 2));
    let changed = sim.scripts.frame(&mut sim.world, DT, 0.5, view).unwrap();
    sim.fine();
    assert_eq!(changed.position, Vec3::Y * 9.0);
    assert!((changed.rotation * Vec3::NEG_Z).distance(Vec3::X) < 1e-5);
    assert!((changed.fov_y.to_degrees() - 90.0).abs() < 1e-3);
    let (yaw, pitch) = sim.scripts.take_aim().unwrap();
    assert!((yaw.to_degrees() + 90.0).abs() < 1e-3 && pitch.abs() < 1e-5);
    for code in ["camera.position()", "input:held('x')", "ui.hide('a')"] {
        assert_ne!(problem_of(Side::Server, code), "no problem", "{code}");
    }
}
