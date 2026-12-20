use std::{
    fs,
    path::PathBuf,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

use glam::{Vec2, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_core::TICK_RATE;
use narcoleptic_ecs::{Entity, World};
use narcoleptic_net::*;
use narcoleptic_physics::{Character, Collider, ColliderShape};
use narcoleptic_project::Project;
use narcoleptic_scene::{
    CameraView, Data, Datum, Name, PlayerCamera, Scripts, Transform, save_scene_file,
};
use narcoleptic_script::{Note, ScriptRunner, SharedMovement, Side};
use server::{GameEvent, GameServer, ToGame, registry, rules};

const DT: f32 = 1.0 / TICK_RATE as f32;

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("narcoleptic-scripting-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn write(&self, file: &str, text: &str) {
        fs::write(self.0.join(file), text).unwrap();
    }

    fn scene(&self, file: &str, world: &World) {
        save_scene_file(&self.0.join(file), world, &registry()).unwrap();
    }

    fn assets(&self) -> Assets {
        Assets::new(&self.0)
    }

    fn open(&self, file: &str) -> GameServer {
        let assets = Rc::new(self.assets());
        let mut server = GameServer::open(&self.0.join(file), assets, &Project::default()).unwrap();
        server.set_saves(self.0.join("saves"));
        server
    }
}

fn level(scripts: &[&str]) -> World {
    let mut world = World::new();
    world.spawn((
        Name::new("Ground"),
        Transform::from_translation(Vec3::Y * -0.5),
        Collider {
            shape: ColliderShape::Box(Vec3::new(200.0, 1.0, 200.0)),
            ..Default::default()
        },
    ));
    for x in [0.0, 5.0] {
        world.spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::X * x),
            Character::default(),
            Scripts(scripts.iter().map(|&file| file.to_owned()).collect()),
        ));
    }
    world
}

struct Person {
    client: Client,
    world: World,
    assets: Assets,
    worst: f32,
}

impl Person {
    fn join(server: &mut GameServer, folder: &Folder, now: Duration, lag: u64) -> Self {
        let (here, there) = local_pair();
        server.add(here, now);
        let conditions = Conditions {
            one_way_delay: Duration::from_millis(lag / 2),
            jitter: Duration::from_millis(if lag > 0 { 4 } else { 0 }),
            loss: if lag > 0 { 0.01 } else { 0.0 },
            seed: lag + 3,
        };
        let connection = Simulated::new(there, conditions);
        let project = Project::default();
        let mut client = Client::with_rules(connection, &registry(), rules(&project));
        let actions = Actions {
            buttons: vec!["jump".into(), "dash".into(), "fire".into()],
            sticks: vec!["move".into()],
        };
        client.set_actions(Rc::new(actions));
        let assets = Rc::new(folder.assets());
        let mut movement = ScriptRunner::new(Side::Movement, registry(), assets);
        movement.set_physics(client.physics());
        movement.set_gravity(project.gravity);
        let movement = SharedMovement(Rc::new(movement.into()));
        client.set_movement(Box::new(movement));
        Self {
            client,
            world: World::new(),
            assets: folder.assets(),
            worst: 0.0,
        }
    }

    fn own(&self) -> Option<Vec3> {
        let place = self.world.get::<Transform>(self.client.player()?)?;
        Some(place.translation)
    }

    fn others(&self) -> Vec<Vec3> {
        let mut found = Vec::new();
        self.world
            .each::<(&Character, &Transform)>(|entity, (_, place)| {
                if Some(entity) != self.client.player() {
                    found.push(place.translation);
                }
            });
        found
    }
}

fn run(
    server: &mut GameServer,
    people: &mut [Person],
    tick: &mut u32,
    ticks: u32,
    mut input: impl FnMut(usize, u32, &Person) -> PlayerInput,
) {
    for i in 0..ticks {
        *tick += 1;
        let now = Duration::from_secs_f64(f64::from(*tick) / f64::from(TICK_RATE));
        for (who, person) in people.iter_mut().enumerate() {
            let input = input(who, i, person);
            person.client.send(now, input);
        }
        server.tick(now);
        for person in people.iter_mut() {
            person.client.receive(&mut person.world, &person.assets, DT);
            person.worst = person.worst.max(person.client.stats().correction);
        }
    }
}

fn still(_: usize, _: u32, _: &Person) -> PlayerInput {
    PlayerInput::default()
}

const MOVE: &str = "
local mover = {}

function mover:move(input, dt)
    local state = self.state
    state.dash = math.max((state.dash or 0) - dt, 0)
    state.jumps = if self.grounded then 0 else state.jumps or 0
    if input:pressed('jump') and state.jumps < 2 then
        state.jumps += 1
        self:jump(1.5)
    end
    if input:pressed('dash') and state.dash == 0 then
        state.dash = 0.6
        state.way = input:direction()
    end
    local speed = if state.dash > 0.4 then 18 else 5
    local way = if state.dash > 0.4 then state.way else input:direction()
    self:walk(way * speed, 90)
    self:fall(if self.velocity.y < 0 then 1.6 else 1)
    self:turn(way, 720)
end

return mover
";

#[test]
fn scripted_movement_is_predicted_exactly_with_lag() {
    let folder = Folder::new();
    folder.write("hero.move.luau", MOVE);
    folder.scene("a.scene.ron", &level(&["hero.move.luau"]));
    let mut server = folder.open("a.scene.ron");
    let mut tick = 0;
    let mut people = vec![
        Person::join(&mut server, &folder, Duration::ZERO, 100),
        Person::join(&mut server, &folder, Duration::ZERO, 100),
    ];
    run(&mut server, &mut people, &mut tick, 120, still);
    for person in &mut people {
        assert_eq!(person.client.status(), Status::Connected);
        person.worst = 0.0;
    }
    let mut highest = 0.0_f32;
    let mut fastest = 0.0_f32;
    let mut last = people[0].own().unwrap();
    run(
        &mut server,
        &mut people,
        &mut tick,
        900,
        |who, i, person| {
            if who == 0 {
                let place = person.own().unwrap();
                highest = highest.max(place.y);
                fastest = fastest.max((place - last).with_y(0.0).length() / DT);
                last = place;
            }
            let mut input = PlayerInput {
                heading: i as f32 * 0.05,
                pressed: u32::from(i % 80 == 10 || i % 80 == 25) | u32::from(i % 130 == 60) << 1,
                ..Default::default()
            };
            input.set_stick(0, Vec2::Y);
            input
        },
    );
    assert_eq!(server.script_problem(), None);
    for person in &people {
        assert_eq!(person.worst, 0.0, "the prediction is exact");
        assert!(person.client.stats().ping > Duration::from_millis(90));
    }
    assert!(highest > 1.9, "two jumps reach {highest}");
    assert!(fastest > 17.0, "dashes are fast: {fastest}");

    run(&mut server, &mut people, &mut tick, 90, still);
    let real: Vec<Vec3> = server
        .players()
        .map(|player| server.world.get::<Transform>(player).unwrap().translation)
        .collect();
    for (person, real) in people.iter().zip(real) {
        assert!(person.own().unwrap().distance(real) < 1e-3);
    }
}

#[test]
fn broken_movement_falls_back_to_walking_on_both_sides() {
    let folder = Folder::new();
    folder.write(
        "hero.move.luau",
        "local m = {}\nfunction m:move()\nself.entity.Name = 'x'\nend\nreturn m",
    );
    folder.scene("a.scene.ron", &level(&["hero.move.luau"]));
    let mut server = folder.open("a.scene.ron");
    let mut tick = 0;
    let mut people = vec![Person::join(&mut server, &folder, Duration::ZERO, 60)];
    run(&mut server, &mut people, &mut tick, 60, still);
    let start = people[0].own().unwrap();
    people[0].worst = 0.0;
    run(&mut server, &mut people, &mut tick, 60, |_, _, _| {
        let mut input = PlayerInput::default();
        input.set_stick(0, Vec2::Y);
        input
    });
    assert!(people[0].own().unwrap().z < start.z - 3.0);
    assert_eq!(people[0].worst, 0.0);
    let problem = server.script_problem().unwrap();
    assert!(problem.contains("can't change the world"), "{problem}");
}

const GUN: &str = "
local gun = {}

function gun:tick()
    local input = self.entity:input()
    if not input or not input:pressed('fire') then
        return
    end
    for _, way in { 'fair', 'unfair' } do
        local hit = world.cast(self.entity:eyes(), input:aim(), 100, {
            ignore = self.entity,
            seen_by = if way == 'fair' then self.entity else nil,
        })
        local name = way .. (if hit and hit.entity.Character then ' hits' else ' misses')
        self.entity.Data[name] = (self.entity.Data[name] or 0) + 1
    end
end

return gun
";

#[test]
fn shots_hit_what_the_player_saw() {
    let folder = Folder::new();
    folder.write("gun.luau", GUN);
    folder.scene("a.scene.ron", &level(&["gun.luau"]));
    let mut server = folder.open("a.scene.ron");
    let mut tick = 0;
    let mut people = vec![
        Person::join(&mut server, &folder, Duration::ZERO, 100),
        Person::join(&mut server, &folder, Duration::ZERO, 0),
    ];
    run(&mut server, &mut people, &mut tick, 90, still);
    run(&mut server, &mut people, &mut tick, 60, |who, _, _| {
        let mut input = PlayerInput::default();
        input.set_stick(0, if who == 1 { Vec2::Y } else { Vec2::ZERO });
        input
    });
    run(
        &mut server,
        &mut people,
        &mut tick,
        600,
        |who, i, person| {
            let mut input = PlayerInput::default();
            if who == 1 {
                input.heading =
                    -std::f32::consts::FRAC_PI_2 * if i % 200 < 100 { 1.0 } else { -1.0 };
                input.held = 2;
                input.set_stick(0, Vec2::Y);
            } else if i % 10 == 5 {
                let target = person.others()[0] + Vec3::Y * 0.9;
                let eyes = person.own().unwrap() + Vec3::Y * 1.68;
                (input.yaw, input.pitch) = narcoleptic_physics::angles(target - eyes).unwrap();
                input.pressed = 4;
            }
            input
        },
    );
    run(&mut server, &mut people, &mut tick, 30, still);
    assert_eq!(server.script_problem(), None);
    let shooter = server.players().last().unwrap();
    let data = server.world.get::<Data>(shooter).unwrap().0.clone();
    let count = |name: &str| match data.get(name) {
        Some(Datum::Number(count)) => *count,
        _ => 0.0,
    };
    assert_eq!(count("fair hits") + count("fair misses"), 60.0, "{data:?}");
    assert!(count("fair hits") >= 59.0, "{data:?}");
    assert!(count("unfair misses") >= 30.0, "{data:?}");
}

#[test]
fn messages_go_both_ways() {
    let folder = Folder::new();
    folder.write(
        "talk.luau",
        "
        local talk = {}
        function talk:joined(player)
            self.entity:send('welcome', { who = player, words = { 'a', 'b' } }, player)
        end
        function talk:message(name, data, player)
            assert(name == 'shout' and data.to == self.entity and player)
            self.entity:send('heard', vector.create(1, 2, data.size))
        end
        return talk
        ",
    );
    folder.scene("a.scene.ron", &level(&[]));
    let mut world = level(&[]);
    let board = world.spawn((
        Name::new("Board"),
        Transform::default(),
        Scripts(vec!["talk.luau".into()]),
    ));
    let _ = board;
    folder.scene("a.scene.ron", &world);
    let mut server = folder.open("a.scene.ron");
    let mut tick = 0;
    let mut people = vec![Person::join(&mut server, &folder, Duration::ZERO, 50)];
    run(&mut server, &mut people, &mut tick, 5, still);
    people.push(Person::join(&mut server, &folder, Duration::ZERO, 50));
    run(&mut server, &mut people, &mut tick, 60, still);
    let heard = |person: &mut Person| {
        let mut heard = Vec::new();
        while let Some(event) = person.client.next_event::<GameEvent>() {
            if let GameEvent::Message { entity, name, data } = event {
                let entity = person.client.local(Entity::from_bits(entity)).unwrap();
                assert_eq!(person.world.get::<Name>(entity).unwrap().0, "Board");
                heard.push((entity, name, Note::decode(&data).unwrap()));
            }
        }
        heard
    };
    for person in &mut people {
        let heard = heard(person);
        assert_eq!(heard.len(), 1, "{heard:?}");
        assert_eq!(heard[0].1, "welcome");
        let Note::Table(mut data) = heard[0].2.clone() else {
            panic!("{heard:?}")
        };
        let Some(Note::Entity(who)) = data.remove("who") else {
            panic!("{heard:?}")
        };
        let who = person.client.local(Entity::from_bits(who));
        assert_eq!(who, person.client.player());

        let board = person.client.remote(heard[0].0).unwrap();
        let data = [
            ("to".to_owned(), Note::Entity(board.to_bits())),
            ("size".to_owned(), Note::Number(3.0)),
        ];
        let message = ToGame {
            entity: board.to_bits(),
            name: "shout".into(),
            data: Note::Table(data.into()).encode(),
        };
        person.client.send_message(&message).unwrap();
    }
    let bad = ToGame {
        entity: 12345,
        name: "x".into(),
        data: vec![77],
    };
    people[0].client.send_message(&bad).unwrap();
    run(&mut server, &mut people, &mut tick, 60, still);
    for person in &mut people {
        let heard = heard(person);
        assert_eq!(heard.len(), 2, "{heard:?}");
        assert_eq!(heard[0].2, Note::Vector(Vec3::new(1.0, 2.0, 3.0)));
    }
    assert_eq!(server.script_problem(), None);
}

#[test]
fn levels_change_and_keep_what_was_chosen() {
    let folder = Folder::new();
    folder.write(
        "rules.luau",
        "
        local rules = {}
        function rules:start()
            game.memory.levels = (game.memory.levels or 0) + 1
            self.entity.Data.levels = game.memory.levels
            self.entity.Data.scene = game.scene()
            save.write('progress', 2, { levels = game.memory.levels })
        end
        function rules:tick()
            local count = #world.players()
            if game.scene() == 'a.scene.ron' and count == 2 and world.time() > 1 then
                for i, player in world.players() do
                    player.Data.coins = i * 10
                end
                game.load('b.scene.ron')
            end
        end
        return rules
        ",
    );
    folder.write("hero.move.luau", MOVE);
    let rules = |name: &str, world: &mut World| {
        world.spawn((
            Name::new(name),
            Transform::default(),
            Scripts(vec!["rules.luau".into()]),
        ));
    };
    let mut first = level(&["hero.move.luau"]);
    rules("First rules", &mut first);
    folder.scene("a.scene.ron", &first);
    let mut second = level(&["hero.move.luau"]);
    rules("Second rules", &mut second);
    let mut places: Vec<Entity> = Vec::new();
    second.each::<(&Character,)>(|entity, _| places.push(entity));
    for entity in places {
        let mut place = second.get_mut::<Transform>(entity).unwrap();
        place.translation.z = 40.0;
        drop(place);
        second.insert(
            entity,
            PlayerCamera {
                view: CameraView::Side,
                ..Default::default()
            },
        );
    }
    folder.scene("b.scene.ron", &second);

    let mut server = folder.open("a.scene.ron");
    let mut tick = 0;
    let mut people = vec![
        Person::join(&mut server, &folder, Duration::ZERO, 100),
        Person::join(&mut server, &folder, Duration::ZERO, 0),
    ];
    run(&mut server, &mut people, &mut tick, 150, still);
    assert_eq!(server.script_problem(), None);
    for (i, person) in people.iter_mut().enumerate() {
        assert_eq!(person.client.status(), Status::Connected);
        let own = person.own().unwrap();
        assert!((own.z - 40.0).abs() < 0.1, "{own}");
        let player = person.client.player().unwrap();
        let coins = person.world.get::<Data>(player).unwrap().0["coins"].clone();
        assert_eq!(coins, Datum::Number(20.0 - i as f64 * 10.0));
        let mut names = Vec::new();
        person
            .world
            .each::<(&Name,)>(|_, (name,)| names.push(name.0.clone()));
        names.sort();
        assert_eq!(names, ["Ground", "Player", "Player", "Second rules"]);
        let mut scenes = Vec::new();
        while let Some(event) = person.client.next_event::<GameEvent>() {
            if let GameEvent::Level { scene } = event {
                scenes.push(scene);
            }
        }
        assert_eq!(scenes, ["a.scene.ron", "b.scene.ron"]);
        person.worst = 0.0;
    }
    let mut found = None;
    server.world.each::<(&Name, &Data)>(|_, (name, data)| {
        if name.0 == "Second rules" {
            found = Some(data.0.clone());
        }
    });
    let found = found.unwrap();
    assert_eq!(found["levels"], Datum::Number(2.0));
    assert_eq!(found["scene"], Datum::Text("b.scene.ron".into()));
    assert!(folder.0.join("saves/game/progress.save").is_file());

    let before = people[0].own().unwrap();
    run(&mut server, &mut people, &mut tick, 60, |_, _, _| {
        let mut input = PlayerInput::default();
        input.set_stick(0, Vec2::new(0.6, 0.6));
        input
    });
    let moved = people[0].own().unwrap() - before;
    assert!(
        moved.x > 1.0 && moved.z.abs() < 1e-3,
        "only sideways: {moved}"
    );
    assert_eq!(people[0].worst, 0.0);
}
