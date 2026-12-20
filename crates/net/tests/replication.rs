use std::{
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    time::{Duration, Instant},
};

use glam::{Quat, Vec3};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::{Entity, Registry, World};
use narcoleptic_net::*;
use narcoleptic_scene::{MeshRenderer, Name, Parent, PointLight, Transform};

const TICK: Duration = Duration::from_nanos(16_666_667);
const DT: f32 = 1.0 / 60.0;

fn registry() -> Registry {
    let mut registry = Registry::default();
    narcoleptic_scene::register_components(&mut registry);
    narcoleptic_physics::register_components(&mut registry);
    registry
}

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % limit
    }

    fn vector(&mut self) -> Vec3 {
        Vec3::from_array([0; 3].map(|_| self.below(1000) as f32 * 0.01))
    }
}

fn change_something(world: &mut World, random: &mut Random) {
    let all: Vec<Entity> = world.entities().collect();
    let any = |random: &mut Random| all[random.below(all.len())];
    match random.below(if all.len() < 30 { 12 } else { 11 }) {
        0 if all.len() > 10 => {
            world.despawn(any(random));
            if random.below(2) == 0 {
                let place = Transform::from_translation(random.vector());
                world.spawn((place, PointLight::default()));
            }
        }
        1 => {
            let parent = any(random);
            world.insert(any(random), Parent(parent));
        }
        2 => {
            world.remove::<Parent>(any(random));
        }
        3 => {
            world.insert(any(random), PointLight::default());
        }
        4 => {
            world.remove::<PointLight>(any(random));
        }
        5 => {
            let long = "a long name ".repeat(random.below(200));
            world.insert(any(random), Name::new(long));
        }
        6 => {
            let entity = any(random);
            if let Some(mut light) = world.get_mut::<PointLight>(entity) {
                light.range = random.below(100) as f32;
            }
        }
        7..11 => {
            let entity = any(random);
            if let Some(mut transform) = world.get_mut::<Transform>(entity) {
                transform.translation = random.vector();
                if random.below(2) == 0 {
                    transform.rotation = Quat::from_rotation_y(random.below(100) as f32);
                }
            }
        }
        _ => {
            let place = Transform::from_translation(random.vector());
            world.spawn((place, MeshRenderer::default()));
        }
    }
}

type Described = Vec<String>;

fn describe(world: &World, registry: &Registry) -> Described {
    let name = |entity: Entity| {
        let place = world.get::<Transform>(entity).map(|place| *place);
        format!("{place:?}")
    };
    let mut lines: Vec<String> = world
        .entities()
        .map(|entity| {
            let mut line = String::new();
            for info in registry.iter().filter(|info| info.is_replicated()) {
                if info.name == "Parent" {
                    let parent = world.get::<Parent>(entity).map(|parent| parent.0);
                    let parent = parent.filter(|&parent| world.contains(parent));
                    if let Some(parent) = parent {
                        line += &format!("below {}; ", name(parent));
                    }
                } else if let Some(value) = info.get(world, entity) {
                    line += &format!("{}: {value:?}; ", info.name);
                }
            }
            line
        })
        .filter(|line| !line.is_empty())
        .collect();
    lines.sort();
    lines
}

#[test]
fn everything_arrives_despite_terrible_connections() {
    let registry = registry();
    for seed in 1..=20 {
        let mut random = Random(seed * 7919);
        let mut world = World::new();
        for _ in 0..10 {
            change_something_first(&mut world, &mut random);
        }
        let mut server = Server::new(&registry, 8);
        let assets = Assets::new("");
        let mut clients: Vec<(Client, World)> = Vec::new();
        let mut now = Duration::ZERO;
        for tick in 0..900 {
            now += TICK;
            if [0, 200].contains(&tick) {
                let (here, there) = local_pair();
                server.add(here, now);
                let conditions = Conditions {
                    one_way_delay: Duration::from_millis(40),
                    jitter: Duration::from_millis(60),
                    loss: 0.3,
                    seed: seed + tick,
                };
                let connection = Simulated::new(there, conditions);
                clients.push((Client::new(connection, &registry), World::new()));
            }
            if tick < 600 {
                change_something(&mut world, &mut random);
            }
            server.receive(now);
            server.send(&mut world);
            for (client, shown) in &mut clients {
                client.send(now, PlayerInput::default());
                client.receive(shown, &assets, DT);
                assert!(!matches!(client.status(), Status::Closed(_)));
            }
        }
        let expected = describe(&world, &registry);
        for (client, shown) in &clients {
            assert_eq!(client.status(), Status::Connected);
            for found in [client.latest(), shown] {
                let found = describe(found, &registry);
                for (found, expected) in found.iter().zip(&expected) {
                    assert_eq!(found, expected);
                }
                assert_eq!(found.len(), expected.len());
            }
        }
    }
}

fn change_something_first(world: &mut World, random: &mut Random) {
    let place = Transform::from_translation(random.vector());
    world.spawn((place, Name::new("first")));
}

#[test]
fn unchanged_worlds_cost_almost_nothing() {
    let registry = registry();
    let mut world = World::new();
    for i in 0..500 {
        let place = Transform::from_translation(Vec3::X * i as f32);
        world.spawn((place, Name::new(format!("thing {i}"))));
    }
    let moving = world.entities().next().unwrap();
    let mut server = Server::new(&registry, 1);
    let (here, there) = local_pair();
    server.add(here, Duration::ZERO);
    let mut client = Client::new(there, &registry);
    let mut shown = World::new();
    let assets = Assets::new("");
    let mut run = |world: &mut World, moves: bool| {
        let mut now = Duration::ZERO;
        for tick in 0..120 {
            now += TICK;
            if moves {
                let mut place = world.get_mut::<Transform>(moving).unwrap();
                place.translation.y = tick as f32;
            }
            client.send(now, PlayerInput::default());
            server.receive(now);
            server.send(world);
            client.receive(&mut shown, &assets, DT);
        }
        client.stats().bytes_per_second / 60.0
    };
    run(&mut world, false);
    let still = run(&mut world, false);
    assert!(still < 16.0, "{still} bytes per tick");
    let moves = run(&mut world, true);
    assert!(moves < still + 20.0, "{moves} bytes per tick");
}

#[test]
fn strangers_are_turned_away_politely() {
    let registry = registry();
    let mut server = Server::new(&registry, 1);
    let mut world = World::new();
    let assets = Assets::new("");
    let mut other = registry.clone();
    #[derive(Debug, Default, narcoleptic_ecs::Component)]
    struct New(f32);
    other.register::<New>();

    let mut try_to_join = |registry: &Registry| {
        let (here, there) = local_pair();
        server.add(here, Duration::ZERO);
        let mut client = Client::new(there, registry);
        for _ in 0..3 {
            client.send(Duration::ZERO, PlayerInput::default());
            server.receive(Duration::ZERO);
            server.send(&mut world);
            client.receive(&mut World::new(), &assets, DT);
        }
        (client.status(), client)
    };
    let closed = |reason: &str| Status::Closed(reason.into());
    let different = closed("this server runs a different version of the engine");
    assert_eq!(try_to_join(&other).0, different);
    let (status, _stays) = try_to_join(&registry);
    assert_eq!(status, Status::Connected);
    assert_eq!(try_to_join(&registry).0, closed("the server is full"));

    let mut server = Server::new(&registry, 8);
    server.set_rules(Rules {
        game: 1,
        ..Default::default()
    });
    for (game, welcome) in [(1, true), (2, false)] {
        let (here, there) = local_pair();
        server.add(here, Duration::ZERO);
        let rules = Rules {
            game,
            ..Default::default()
        };
        let mut client = Client::with_rules(there, &registry, rules);
        client.send(Duration::ZERO, PlayerInput::default());
        server.receive(Duration::ZERO);
        server.send(&mut World::new());
        client.receive(&mut World::new(), &assets, DT);
        let expected = if welcome {
            Status::Connected
        } else {
            closed("this server runs a different game")
        };
        assert_eq!(client.status(), expected);
    }
}

#[test]
fn garbage_only_hurts_whoever_sent_it() {
    let registry = registry();
    let mut random = Random(99);
    for round in 0..300 {
        let mut server = Server::new(&registry, 4);
        let mut world = World::new();
        world.spawn((Transform::default(),));
        let (here, mut attacker) = local_pair();
        let (good, there) = local_pair();
        server.add(here, Duration::ZERO);
        server.add(good, Duration::ZERO);
        let mut client = Client::new(there, &registry);
        let mut shown = World::new();
        for step in 0..6 {
            if step == 1 && round % 2 == 0 {
                let (a, b) = local_pair();
                let mut copy = Client::new(a, &registry);
                copy.send(Duration::ZERO, PlayerInput::default());
                let mut b = b;
                attacker.send(b.receive().unwrap());
            }
            let length = random.below(40);
            let mut bytes: Vec<u8> = (0..length).map(|_| random.below(256) as u8).collect();
            if random.below(3) == 0 {
                bytes.fill(255);
            }
            attacker.send(if random.below(4) == 0 {
                Packet::Reliable(bytes)
            } else {
                Packet::Unreliable(bytes)
            });
            client.send(Duration::ZERO, PlayerInput::default());
            server.receive(Duration::ZERO);
            for peer in server.peers().collect::<Vec<_>>() {
                server.next_input(peer);
            }
            server.send(&mut world);
            client.receive(&mut shown, &Assets::new(""), DT);
        }
        assert_eq!(client.status(), Status::Connected);
    }
}

fn wait(limit: f32, mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed().as_secs_f32() < limit {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

#[test]
fn quic_connections_carry_both_kinds_of_packets() {
    let folder = std::env::temp_dir().join(format!("narcoleptic-quic-{}", std::process::id()));
    let known = || KnownServers::new(folder.join("known_servers"));
    let identity = Identity::load_or_create(&folder).unwrap();
    let again = Identity::load_or_create(&folder).unwrap();
    assert_eq!(identity.fingerprint(), again.fingerprint());

    let any = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
    let mut listener = QuicListener::bind(any, &identity).unwrap();
    let address = listener.address();
    let mut client = QuicConnection::connect(&address.to_string(), known());
    let mut server = None;
    assert!(wait(5.0, || {
        client.update(Duration::ZERO);
        server = server.take().or_else(|| listener.accept());
        server.is_some() && client.status() == Status::Connected
    }));
    let mut server = server.unwrap();
    assert_eq!(
        known().fingerprint(&address.to_string()),
        Some(identity.fingerprint())
    );

    let big = Packet::Reliable((0..300_000).map(|i| i as u8).collect());
    let small = Packet::Unreliable(vec![7; 1100]);
    for packet in [&big, &small] {
        server.send(packet.clone());
    }
    let mut got = Vec::new();
    assert!(wait(5.0, || {
        got.extend(client.receive());
        got.len() == 2
    }));
    assert!(got.contains(&big) && got.contains(&small));
    client.send(Packet::Reliable(vec![1, 2, 3]));
    let mut reply = None;
    assert!(wait(5.0, || {
        reply = reply.take().or_else(|| server.receive());
        reply.is_some()
    }));
    assert_eq!(reply, Some(Packet::Reliable(vec![1, 2, 3])));

    server.close("time to sleep");
    assert!(wait(5.0, || {
        client.receive();
        client.status() == Status::Closed("time to sleep".into())
    }));
    drop((server, client, listener));

    let impostor = Identity::generate().unwrap();
    let listener = QuicListener::bind(address, &impostor).unwrap();
    let mut client = QuicConnection::connect(&address.to_string(), known());
    assert!(wait(5.0, || {
        client.update(Duration::ZERO);
        matches!(client.status(), Status::Closed(_))
    }));
    let Status::Closed(reason) = client.status() else {
        unreachable!()
    };
    assert!(
        reason.contains("not the server it was last time"),
        "{reason}"
    );
    drop(listener);

    let silent = UdpSocket::bind(any).unwrap();
    let nobody = silent.local_addr().unwrap().to_string();
    let started = Instant::now();
    let client = QuicConnection::connect(&nobody, known());
    drop(client);
    assert!(started.elapsed() < Duration::from_secs(2));
    std::fs::remove_dir_all(&folder).unwrap();
}
