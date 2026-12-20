use std::{
    fs,
    path::PathBuf,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

use glam::{Quat, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::{Entity, Registry, World};
use narcoleptic_physics::{Collider, ColliderShape, Velocity};
use narcoleptic_scene::{Data, Datum, Name, Parent, Scripts, Transform};
use narcoleptic_script::{ScriptRunner, Side, definitions};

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
        assert!(sim.scripts.problem().unwrap().contains(hint), "{code}");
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
    assert_eq!(examples.len(), 5);
    for (i, text) in examples.iter().enumerate() {
        let side = if i == 3 { Side::Client } else { Side::Server };
        let (mut sim, entity) = Sim::with(side, text);
        let player = sim.world.spawn((Transform::default(),));
        sim.tick(2);
        sim.scripts.used(&mut sim.world, entity, player);
        sim.fine();
        if i == 2 {
            assert_eq!(sim.data(player, "coins"), Some(Datum::Number(1.0)));
        }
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
    let code = r#"
        for library, names in {
            world = { "spawn", "find", "each", "players", "player", "time" },
            rotation = { "identity", "around", "towards" },
            sound = { "play" },
            screen = { "show" },
        } do
            local there = if library == "world" then world
                elseif library == "rotation" then rotation
                elseif library == "sound" then sound
                else screen
            local count = 0
            for _ in there do
                count += 1
            end
            assert(count == #names, library)
            for _, name in names do
                assert(there[name] ~= nil, name)
            end
        end
    "#;
    assert_eq!(problem_of(Side::Client, code), "no problem");
    let (left, right) = (text.matches('{').count(), text.matches('}').count());
    assert_eq!(left, right);
}
