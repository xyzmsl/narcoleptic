use std::{
    collections::VecDeque,
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    path::Path,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use glam::{Quat, Vec2, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_core::{FixedStep, TICK_RATE};
use narcoleptic_ecs::{Entity, World};
use narcoleptic_net::*;
use narcoleptic_physics::Character;
use narcoleptic_project::Project;
use narcoleptic_scene::{Data, Datum, LooksAt, Name, Transform, Usable};
use server::{GameEvent, GameServer, registry, rules};

const DT: f32 = 1.0 / TICK_RATE as f32;
const LANDING: f32 = 0.2;
const SCENE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../demo/demo.scene.ron");

fn demo() -> GameServer {
    let scene = Path::new(SCENE);
    let assets = Rc::new(Assets::new(scene.parent().unwrap()));
    GameServer::open(scene, assets, &Project::default()).unwrap()
}

struct Person {
    client: Client,
    world: World,
    assets: Assets,
    clock: FixedStep,
    speed: f32,
    ticks: u32,
    own_path: Vec<Vec3>,
    other_path: Vec<Vec3>,
    last_turn: Option<Quat>,
    spinning: Vec<f32>,
    corrections: Vec<f32>,
    scales: Vec<f32>,
}

impl Person {
    fn new(connection: impl Connection + 'static, speed: f32) -> Self {
        Self {
            client: Client::with_rules(connection, &registry(), rules(&Project::default())),
            world: World::new(),
            assets: Assets::new(Path::new(SCENE).parent().unwrap()),
            clock: FixedStep::new(TICK_RATE, 8),
            speed,
            ticks: 0,
            own_path: Vec::new(),
            other_path: Vec::new(),
            last_turn: None,
            spinning: Vec::new(),
            corrections: Vec::new(),
            scales: Vec::new(),
        }
    }

    fn advance(
        &mut self,
        elapsed: Duration,
        now: Duration,
        mut input: impl FnMut(u32) -> PlayerInput,
    ) {
        let scale = self.client.time_scale();
        for _ in 0..self.clock.advance(elapsed.mul_f32(self.speed * scale)) {
            self.client.send(now, input(self.ticks));
            self.client.receive(&mut self.world, &self.assets, DT);
            if self.client.player().is_none() {
                continue;
            }
            self.ticks += 1;
            self.scales.push(scale);
            self.own_path.push(self.own());
            self.other_path.extend(self.other());
            let turn = self.named("Suzanne").map(|place| place.rotation);
            if let (Some(last), Some(turn)) = (self.last_turn, turn) {
                self.spinning.push(last.angle_between(turn).to_degrees());
            }
            self.last_turn = turn;
            self.corrections.push(self.client.stats().correction);
        }
    }

    fn forget(&mut self) {
        self.own_path.clear();
        self.other_path.clear();
        self.spinning.clear();
        self.corrections.clear();
        self.scales.clear();
    }

    fn own(&self) -> Vec3 {
        let player = self.client.player().unwrap();
        self.world.get::<Transform>(player).unwrap().translation
    }

    fn other(&self) -> Option<Vec3> {
        let mut found = None;
        self.world
            .each::<(&Character, &Transform)>(|entity, (_, place)| {
                if Some(entity) != self.client.player() {
                    found = Some(place.translation);
                }
            });
        found
    }

    fn named(&self, wanted: &str) -> Option<Transform> {
        find(&self.world, wanted)
    }
}

fn find(world: &World, wanted: &str) -> Option<Transform> {
    let mut found = None;
    world.each::<(&Name, &Transform)>(|_, (name, place)| {
        if name.0 == wanted {
            found = Some(*place);
        }
    });
    found
}

fn steps(path: &[Vec3]) -> Vec<f32> {
    path.windows(2)
        .map(|pair| pair[0].distance(pair[1]))
        .collect()
}

fn range(values: &[f32]) -> (f32, f32) {
    values.iter().fold((f32::MAX, f32::MIN), |(low, high), &v| {
        (low.min(v), high.max(v))
    })
}

const JUMP: u32 = 1;
const RUN: u32 = 2;
const USE: u32 = 4;

fn walk(direction: Vec3) -> PlayerInput {
    let mut input = PlayerInput {
        heading: (-direction.x).atan2(-direction.z),
        ..Default::default()
    };
    input.set_stick(0, Vec2::Y * direction.length());
    input
}

fn bad(seed: u64) -> Conditions {
    Conditions {
        one_way_delay: Duration::from_millis(50),
        jitter: Duration::from_millis(5),
        loss: 0.02,
        seed,
    }
}

fn run(
    server: &mut GameServer,
    people: &mut [Person],
    now: &mut Duration,
    seconds: f32,
    input: impl Fn(usize, u32) -> PlayerInput,
) {
    let slice = Duration::from_secs(1) / 480;
    let mut clock = FixedStep::new(TICK_RATE, 8);
    let first: Vec<u32> = people.iter().map(|person| person.ticks).collect();
    for _ in 0..(seconds * 480.0) as u32 {
        *now += slice;
        for _ in 0..clock.advance(slice) {
            server.tick(*now);
        }
        for (i, person) in people.iter_mut().enumerate() {
            person.advance(slice, *now, |tick| input(i, tick - first[i]));
        }
    }
}

fn two_people(server: &mut GameServer, now: &mut Duration) -> Vec<Person> {
    let mut people = Vec::new();
    for (seed, speed) in [(1, 1.0005), (2, 0.9995)] {
        let (here, there) = local_pair();
        server.add(here, *now);
        people.push(Person::new(Simulated::new(there, bad(seed)), speed));
    }
    run(server, &mut people, now, 2.0, |_, _| walk(Vec3::ZERO));
    run(server, &mut people, now, 0.6, |i, _| {
        walk(if i == 1 { Vec3::Z } else { Vec3::ZERO })
    });
    run(server, &mut people, now, 4.0, |_, _| walk(Vec3::ZERO));
    for person in &mut people {
        assert_eq!(person.client.status(), Status::Connected);
        person.forget();
    }
    people
}

fn circle(tick: u32) -> PlayerInput {
    let angle = tick as f32 * std::f32::consts::TAU / 180.0;
    PlayerInput {
        pressed: if tick % 100 == 50 { JUMP } else { 0 },
        yaw: angle,
        ..walk(Quat::from_rotation_y(angle) * Vec3::X)
    }
}

#[track_caller]
fn assert_steady(path: &[Vec3], tolerance: f32, most_hitches: usize) {
    let expected = 4.0 * DT;
    let steps: Vec<f32> = path
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).with_y(0.0).length())
        .collect();
    let hitches: Vec<f32> = steps
        .iter()
        .map(|step| step / expected)
        .filter(|step| (step - 1.0).abs() > tolerance)
        .collect();
    assert!(
        hitches.len() <= most_hitches,
        "{} of {} steps: {hitches:?}",
        hitches.len(),
        steps.len()
    );
}

fn stalls(path: &[Vec3]) -> usize {
    let moves = |step: f32| step > 0.04;
    steps(path)
        .windows(3)
        .filter(|three| three[1] < 0.02 && moves(three[0]) && moves(three[2]))
        .count()
}

#[test]
fn two_clients_play_smoothly_with_lag_and_packet_loss() {
    let mut server = demo();
    let mut now = Duration::ZERO;
    let mut people = two_people(&mut server, &mut now);
    run(&mut server, &mut people, &mut now, 1.0, |_, tick| {
        circle(tick)
    });
    people.iter_mut().for_each(Person::forget);
    run(&mut server, &mut people, &mut now, 30.0, |_, tick| {
        circle(tick + 60)
    });
    for person in &people {
        assert_steady(&person.own_path, LANDING, 0);
        assert_steady(&person.other_path, 0.35, 18);
        let (_, worst) = range(&person.corrections);
        assert_eq!(worst, 0.0, "the own character is predicted exactly");
        assert!(range(&person.spinning).1 < 1.0);
        let still = person.spinning.iter().filter(|turn| **turn < 0.05).count();
        assert!(still <= 6, "{still} hitches");
        let (slowest, fastest) = range(&person.scales);
        assert!(slowest > 0.94 && fastest < 1.03);
        let stats = person.client.stats();
        assert!(stats.shown_delay <= Duration::from_millis(85), "{stats:?}");
        assert!(stats.ping < Duration::from_millis(170), "{stats:?}");
        assert!(stats.bytes_per_second < 10_000.0, "{stats:?}");
    }

    run(&mut server, &mut people, &mut now, 3.0, |_, _| {
        walk(Vec3::ZERO)
    });
    let real: Vec<Vec3> = server
        .players()
        .map(|player| server.world.get::<Transform>(player).unwrap().translation)
        .collect();
    for (i, person) in people.iter().enumerate() {
        assert!(person.own().distance(real[i]) < 1e-3);
        assert!(person.other().unwrap().distance(real[1 - i]) < 1e-3);
    }
}

#[test]
fn crates_can_be_pushed_by_one_and_seen_by_all() {
    let mut server = demo();
    let mut now = Duration::ZERO;
    let mut people = two_people(&mut server, &mut now);
    let before = find(&server.world, "Pyramid 2").unwrap();
    let way = (Vec3::new(-11.0, 0.0, 7.2) - people[0].own()).with_y(0.0);
    run(&mut server, &mut people, &mut now, 4.0, |i, _| {
        walk(if i == 0 { way.normalize() } else { Vec3::ZERO })
    });
    for path in [&people[0].own_path, &people[1].other_path] {
        let (_, longest) = range(&steps(path));
        assert!(longest < 4.0 * DT * 1.3, "a step of {longest} m");
    }
    assert_eq!(stalls(&people[0].own_path), 0);
    assert!(stalls(&people[1].other_path) <= 2);
    let (_, worst) = range(&people[0].corrections);
    assert!(worst < 0.15, "{worst} m");
    assert!(people[0].own().x < -5.0);

    run(&mut server, &mut people, &mut now, 4.0, |_, _| {
        walk(Vec3::ZERO)
    });
    let mut moved = 0;
    for i in 1..=10 {
        let name = format!("Pyramid {i}");
        let real = find(&server.world, &name).unwrap();
        moved += usize::from(real.translation.distance(before.translation) > 1.0);
        for person in &people {
            let seen = person.named(&name).unwrap();
            assert!(seen.translation.distance(real.translation) < 0.01, "{name}");
            assert!(seen.rotation.angle_between(real.rotation) < 0.02, "{name}");
        }
    }
    assert!(moved > 2);
}

#[test]
fn people_come_and_go() {
    let mut server = demo();
    let mut now = Duration::ZERO;
    let mut people = two_people(&mut server, &mut now);
    let start = people[0].own();
    run(&mut server, &mut people, &mut now, 6.0, |i, _| {
        PlayerInput {
            held: RUN,
            ..walk(if i == 0 { Vec3::X } else { Vec3::ZERO })
        }
    });
    let lowest = people[0].own_path.iter().map(|at| at.y).fold(0.0, f32::min);
    assert!(lowest < -15.0, "fell to {lowest}");
    let highest = people[0].own_path.last().unwrap().y;
    assert!(highest > -15.0 && people[0].own().x < start.x + 25.0);

    let mut leaver = people.remove(0);
    leaver.client.close("bye");
    run(&mut server, &mut people, &mut now, 1.0, |_, _| {
        walk(Vec3::ZERO)
    });
    assert_eq!(server.players().count(), 1);
    assert_eq!(people[0].other(), None);

    let (here, there) = local_pair();
    server.add(here, now);
    people.push(Person::new(Simulated::new(there, bad(3)), 1.0));
    run(&mut server, &mut people, &mut now, 2.0, |_, _| {
        walk(Vec3::ZERO)
    });
    assert_eq!(people[1].client.status(), Status::Connected);
    assert!(people[0].other().unwrap().distance(people[1].own()) < 0.01);

    server.close("the end");
    run(&mut server, &mut people, &mut now, 1.0, |_, _| {
        walk(Vec3::ZERO)
    });
    for person in &people {
        assert_eq!(person.client.status(), Status::Closed("the end".into()));
    }
}

#[test]
fn single_player_has_no_delay() {
    let mut server = demo();
    let (here, there) = local_pair();
    server.add(here, Duration::ZERO);
    let mut person = Person::new(there, 1.0);
    for tick in 0..600 {
        let now = Duration::from_secs_f32(tick as f32 * DT);
        let input = circle(tick);
        person.client.send(now, input);
        server.tick(now);
        person.client.receive(&mut person.world, &person.assets, DT);
        if tick < 2 {
            continue;
        }
        let player = server.players().next().unwrap();
        let real = server.world.get::<Transform>(player).unwrap().translation;
        assert_eq!(person.own(), real);
        for name in ["Suzanne", "Ball 00", "Pyramid 5"] {
            assert_eq!(person.named(name), find(&server.world, name));
        }
        assert_eq!(person.client.stats().unanswered_inputs, 0);
    }
}

struct Relay {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<(u32, u32)>>,
}

impl Relay {
    fn new(server: SocketAddr, delay: Duration, loss: u32) -> Self {
        let outside = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let inside = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        for socket in [&outside, &inside] {
            socket.set_nonblocking(true).unwrap();
        }
        let address = outside.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = std::thread::spawn(move || {
            let mut client = None;
            let mut waiting = VecDeque::new();
            let mut buffer = [0; 2048];
            let mut random = 12345u32;
            let (mut passed, mut lost) = (0, 0);
            while !stopping.load(Ordering::Relaxed) {
                let mut take = |socket: &UdpSocket, inward: bool| {
                    while let Ok((length, from)) = socket.recv_from(&mut buffer) {
                        if inward {
                            client = Some(from);
                        }
                        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        if (random >> 16) % 100 < loss {
                            lost += 1;
                            continue;
                        }
                        passed += 1;
                        let bytes = buffer[..length].to_vec();
                        waiting.push_back((Instant::now() + delay, inward, bytes));
                    }
                };
                take(&outside, true);
                take(&inside, false);
                while waiting
                    .front()
                    .is_some_and(|(due, ..)| *due <= Instant::now())
                {
                    let Some((_, inward, bytes)) = waiting.pop_front() else {
                        break;
                    };
                    if inward {
                        let _ = inside.send_to(&bytes, server);
                    } else if let Some(client) = client {
                        let _ = outside.send_to(&bytes, client);
                    }
                }
                std::thread::sleep(Duration::from_micros(500));
            }
            (passed, lost)
        });
        Self {
            address,
            stop,
            thread: Some(thread),
        }
    }

    fn finish(mut self) -> (u32, u32) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.take().unwrap().join().unwrap()
    }
}

#[test]
fn two_clients_play_over_a_real_network_connection() {
    let folder = std::env::temp_dir().join(format!("narcoleptic-play-{}", std::process::id()));
    let mut server = demo();
    let identity = Identity::generate().unwrap();
    let any = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
    let listener = QuicListener::bind(any, &identity).unwrap();
    let address = listener.address();
    server.listen(listener);
    let relays = [(); 2].map(|()| Relay::new(address, Duration::from_millis(50), 2));
    let mut people: Vec<Person> = relays
        .iter()
        .enumerate()
        .map(|(i, relay)| {
            let known = KnownServers::new(folder.join(format!("known{i}")));
            let connection = QuicConnection::connect(&relay.address.to_string(), known);
            Person::new(connection, 1.0)
        })
        .collect();

    let start = Instant::now();
    let mut last = start;
    let mut clock = FixedStep::new(TICK_RATE, 8);
    let mut settled = false;
    while start.elapsed() < Duration::from_secs(13) {
        let instant = Instant::now();
        let (elapsed, now) = (instant - last, instant - start);
        last = instant;
        for _ in 0..clock.advance(elapsed) {
            server.tick(now);
        }
        for (i, person) in people.iter_mut().enumerate() {
            person.advance(elapsed, now, |tick| match tick {
                120..156 if i == 1 => walk(Vec3::Z),
                300.. => circle(tick - 300),
                _ => walk(Vec3::ZERO),
            });
        }
        if !settled && now > Duration::from_secs(7) {
            settled = true;
            people.iter_mut().for_each(Person::forget);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    for person in &people {
        let stats = person.client.stats();
        assert_eq!(person.client.status(), Status::Connected);
        assert!(person.own_path.len() > 300, "{}", person.own_path.len());
        assert_eq!(range(&person.corrections).1, 0.0, "{stats:?}");
        assert_steady(&person.own_path, LANDING, 0);
        assert_steady(&person.other_path, 0.5, 20);
        assert!(stats.ping > Duration::from_millis(100), "{stats:?}");
    }
    server.close("done");
    drop((people, server));
    for relay in relays {
        let (passed, lost) = relay.finish();
        assert!(lost > 5 && passed > 500, "{lost} of {passed} lost");
    }
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn doors_and_coins_work_for_everyone() {
    let mut server = demo();
    let mut now = Duration::ZERO;
    let mut people = two_people(&mut server, &mut now);
    let door = entity(&server.world, "House door");
    let player = server.players().next().unwrap();
    let other = server.players().nth(1).unwrap();

    let place = |server: &mut GameServer, player, at: Vec3| {
        server
            .world
            .get_mut::<Transform>(player)
            .unwrap()
            .translation = at;
    };
    place(&mut server, other, Vec3::new(-7.8, 0.0, -2.0));
    place(&mut server, player, Vec3::new(-6.5, 0.0, 0.0));
    let face = |interact| PlayerInput {
        pressed: if interact { USE } else { 0 },
        ..Default::default()
    };
    run(&mut server, &mut people, &mut now, 0.5, |_, _| face(false));
    let angle = |world: &World| {
        let turn = find(world, "House door").unwrap().rotation;
        turn.to_euler(glam::EulerRot::YXZ).0.to_degrees()
    };
    run(&mut server, &mut people, &mut now, 0.5, |_, tick| {
        face(tick == 0)
    });
    assert_eq!(angle(&server.world), 0.0, "the door is out of reach");
    assert_eq!(
        people[0]
            .world
            .get::<LooksAt>(people[0].client.player().unwrap())
            .unwrap()
            .0,
        Entity::NONE
    );

    run(&mut server, &mut people, &mut now, 0.6, |i, _| {
        walk(if i == 0 { Vec3::NEG_Z } else { Vec3::ZERO })
    });
    run(&mut server, &mut people, &mut now, 0.5, |_, _| face(false));
    for (i, person) in people.iter().enumerate() {
        let own = person.client.player().unwrap();
        let seen = person.world.get::<LooksAt>(own).unwrap().0;
        assert_eq!(
            person
                .world
                .get::<Name>(seen)
                .is_some_and(|name| name.0 == "House door"),
            i == 0
        );
    }
    assert_eq!(coins(&server.world, player), 1.0, "one coin is on the way");
    assert!(find(&server.world, "Coin 4").is_none());
    assert_eq!(server.world.get::<Usable>(door).unwrap().0, "Open");

    let mut sounds = Vec::new();
    people
        .iter_mut()
        .for_each(|person| while person.client.next_event::<GameEvent>().is_some() {});
    run(&mut server, &mut people, &mut now, 1.2, |i, tick| {
        face(i == 0 && tick == 0)
    });
    assert!(
        (angle(&server.world) - 95.0).abs() < 0.1,
        "{}",
        angle(&server.world)
    );
    assert_eq!(server.world.get::<Usable>(door).unwrap().0, "Close");
    for person in &mut people {
        assert!((angle(&person.world) - 95.0).abs() < 0.1);
        assert!(find(&person.world, "Coin 4").is_none());
        while let Some(event) = person.client.next_event::<GameEvent>() {
            if let GameEvent::Sound { file, .. } = event {
                sounds.push(file);
            }
        }
        let mut richest: f64 = 0.0;
        person.world.each::<(&Character, &Data)>(|_, (_, data)| {
            if let Some(Datum::Number(coins)) = data.0.get("coins") {
                richest = richest.max(*coins);
            }
        });
        assert_eq!(richest, 1.0);
    }
    assert_eq!(sounds, ["sounds/door.wav"; 2]);

    run(&mut server, &mut people, &mut now, 1.6, |i, _| {
        walk(if i == 0 { Vec3::NEG_Z } else { Vec3::ZERO })
    });
    let inside = server.world.get::<Transform>(player).unwrap().translation;
    assert!(inside.z < -6.0, "walked through the open door: {inside}");
    assert_eq!(server.script_problem(), None);
}

fn entity(world: &World, wanted: &str) -> Entity {
    let mut found = Entity::NONE;
    world.each::<(&Name,)>(|entity, (name,)| {
        if name.0 == wanted {
            found = entity;
        }
    });
    assert_ne!(found, Entity::NONE, "{wanted}");
    found
}

fn coins(world: &World, player: Entity) -> f64 {
    match world
        .get::<Data>(player)
        .and_then(|data| data.0.get("coins").cloned())
    {
        Some(Datum::Number(coins)) => coins,
        _ => 0.0,
    }
}
