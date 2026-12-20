use glam::{Quat, Vec3};
use narcoleptic_assets::{Assets, Mesh, MeshPart, Model, Vertex};
use narcoleptic_ecs::{Entity, World};
use narcoleptic_physics::*;
use narcoleptic_scene::{MeshRenderer, Parent, Transform, despawn_tree};

const DT: f32 = 1.0 / 60.0;

struct Sim {
    world: World,
    physics: Physics,
    assets: Assets,
    impacts: Vec<Impact>,
}

impl Sim {
    fn new() -> Self {
        let mut sim = Self {
            world: World::new(),
            physics: Physics::default(),
            assets: Assets::new(""),
            impacts: Vec::new(),
        };
        sim.solid(Vec3::new(0.0, -0.5, 0.0), Vec3::new(100.0, 1.0, 100.0));
        sim
    }

    fn solid(&mut self, at: Vec3, size: Vec3) -> Entity {
        self.world
            .spawn((Transform::from_translation(at), a_box(size)))
    }

    fn crate_at(&mut self, at: Vec3) -> Entity {
        let entity = self.solid(at, Vec3::ONE);
        self.world.insert(entity, RigidBody::default());
        entity
    }

    fn character(&mut self, at: Vec3) -> Entity {
        let place = Transform::from_translation(at);
        self.world
            .spawn((place, Character::default(), CharacterInput::default()))
    }

    fn run(&mut self, seconds: f32) {
        for _ in 0..(seconds / DT).round() as u32 {
            let impacts = self.physics.step(&mut self.world, &self.assets, DT).impacts;
            self.impacts.extend(impacts);
        }
    }

    fn walk(&self, entity: Entity, direction: Vec3) {
        let mut input = self.world.get_mut::<CharacterInput>(entity).unwrap();
        input.direction = direction;
    }

    fn look(
        &self,
        from: Vec3,
        direction: Vec3,
        distance: f32,
        not: Entity,
    ) -> Option<(Entity, f32)> {
        let hit = self
            .physics
            .cast(&ray(from, direction, distance, &|e| e == not))?;
        Some((hit.entity, hit.distance))
    }

    fn at(&self, entity: Entity) -> Vec3 {
        self.world.get::<Transform>(entity).unwrap().translation
    }
}

fn ray<'a>(
    from: Vec3,
    direction: Vec3,
    distance: f32,
    ignored: &'a dyn Fn(Entity) -> bool,
) -> Cast<'a> {
    Cast {
        from,
        direction,
        distance,
        radius: 0.0,
        ignored,
        past: None,
    }
}

fn a_box(size: Vec3) -> Collider {
    Collider {
        shape: ColliderShape::Box(size),
        ..Default::default()
    }
}

#[track_caller]
fn near(a: f32, b: f32, tolerance: f32) {
    assert!((a - b).abs() < tolerance, "{a} should be {b}");
}

#[test]
fn things_fall_and_come_to_rest() {
    let mut sim = Sim::new();
    let falling = sim.crate_at(Vec3::Y * 5.5);
    sim.run(0.5);
    near(sim.at(falling).y, 5.5 - 0.5 * 9.81 * 0.25, 0.1);
    sim.run(3.0);
    near(sim.at(falling).y, 0.5, 0.02);
    let velocity = *sim.world.get::<Velocity>(falling).unwrap();
    assert!(velocity.linear.length() < 0.01);

    let hardest = sim
        .impacts
        .iter()
        .max_by(|a, b| a.speed.total_cmp(&b.speed));
    let hardest = hardest.unwrap();
    near(hardest.speed, 9.9, 0.3);
    assert!(hardest.entities.contains(&falling));
    near(hardest.position.y, 0.5, 0.3);
}

#[test]
fn changes_by_the_game_are_picked_up() {
    let mut sim = Sim::new();
    let body = sim.crate_at(Vec3::Y * 0.5);
    sim.run(2.0);

    sim.world.get_mut::<Transform>(body).unwrap().translation = Vec3::new(20.0, 3.0, 0.0);
    sim.run(2.0);
    assert!(sim.at(body).distance(Vec3::new(20.0, 0.5, 0.0)) < 0.1);
    sim.world.get_mut::<Velocity>(body).unwrap().linear = Vec3::Y * 10.0;
    sim.run(0.5);
    assert!(sim.at(body).y > 3.0);

    sim.run(3.0);
    sim.world.get_mut::<RigidBody>(body).unwrap().gravity_scale = 0.0;
    let floor = sim.world.entities().next().unwrap();
    sim.world.despawn(floor);
    sim.run(1.0);
    near(sim.at(body).y, 0.5, 0.05);
    sim.world.get_mut::<RigidBody>(body).unwrap().gravity_scale = 1.0;
    sim.run(1.0);
    assert!(sim.at(body).y < -3.0);
    let stays = sim.at(body);
    sim.world.remove::<RigidBody>(body);
    sim.run(0.5);
    assert_eq!(sim.at(body), stays);
    despawn_tree(&mut sim.world, body);
    sim.run(0.1);
}

#[test]
fn scale_and_parents_are_respected() {
    let mut sim = Sim::new();
    let group = sim.world.spawn((Transform {
        translation: Vec3::new(5.0, 0.0, 0.0),
        rotation: Quat::from_rotation_y(1.0),
        ..Default::default()
    },));
    let large = sim.crate_at(Vec3::new(0.0, 4.0, 0.0));
    sim.world.get_mut::<Transform>(large).unwrap().scale = Vec3::splat(3.0);
    sim.world.insert(large, Parent(group));
    let table = sim.world.spawn((
        Transform::from_translation(Vec3::new(-9.0, 3.0, 0.0)),
        RigidBody::default(),
    ));
    for x in [-2.0, 2.0] {
        let leg = sim.solid(Vec3::new(x, -1.0, 0.0), Vec3::ONE);
        sim.world.insert(leg, Parent(table));
    }
    sim.run(4.0);
    assert!(
        sim.at(large).distance(Vec3::Y * 1.5) < 0.05,
        "{}",
        sim.at(large)
    );
    near(sim.at(table).y, 1.5, 0.05);
    let up = sim.world.get::<Transform>(table).unwrap().rotation * Vec3::Y;
    assert!(up.y > 0.999);
}

#[test]
fn meshes_can_be_solid() {
    let corner = |x: f32, z: f32| Vertex {
        position: Vec3::new(x, 0.0, z),
        normal: Vec3::Y,
        uv: glam::Vec2::ZERO,
    };
    let mut part = MeshPart::default();
    for (x0, x1) in [(-10.0, -2.0), (2.0, 10.0)] {
        let first = part.vertices.len() as u32;
        let corners = [
            corner(x0, -10.0),
            corner(x0, 10.0),
            corner(x1, 10.0),
            corner(x1, -10.0),
        ];
        part.vertices.extend(corners);
        part.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    }
    let mesh = Mesh {
        name: "Holes".into(),
        parts: vec![part],
    };
    let model = Model {
        meshes: vec![mesh],
        ..Default::default()
    };
    let mut sim = Sim::new();
    sim.assets.add_model("m", model);
    let renderer = MeshRenderer {
        file: "m".into(),
        mesh: "Holes".into(),
    };
    let collider = Collider {
        shape: ColliderShape::Mesh,
        ..Default::default()
    };
    let place = Transform::from_translation(Vec3::Y * 5.0);
    sim.world.spawn((place, renderer, collider));
    let caught = sim.crate_at(Vec3::new(5.0, 7.0, 0.0));
    let through = sim.crate_at(Vec3::new(0.0, 7.0, 0.0));
    sim.run(3.0);
    near(sim.at(caught).y, 5.5, 0.05);
    near(sim.at(through).y, 0.5, 0.05);
}

#[test]
fn characters_walk_run_and_stop_at_walls() {
    let mut sim = Sim::new();
    let someone = sim.character(Vec3::Y * 0.5);
    sim.run(1.0);
    near(sim.at(someone).y, 0.0, 0.03);
    assert!(sim.world.get::<CharacterMotion>(someone).unwrap().grounded);

    sim.walk(someone, Vec3::X);
    sim.run(2.0);
    near(sim.at(someone).x, 7.85, 0.05);
    for _ in 0..600 {
        let before = sim.at(someone);
        sim.run(DT);
        near(sim.at(someone).x - before.x, 4.0 * DT, 0.005);
        near(sim.at(someone).y, 0.0, 0.01);
    }
    sim.world
        .get_mut::<Transform>(someone)
        .unwrap()
        .translation
        .x = 8.0;
    sim.world.get_mut::<CharacterInput>(someone).unwrap().run = true;
    sim.run(1.0);
    near(sim.at(someone).x, 15.0, 0.6);

    sim.solid(Vec3::new(20.5, 2.0, 0.0), Vec3::new(1.0, 4.0, 60.0));
    sim.walk(someone, Vec3::new(1.0, 0.0, 1.0).normalize());
    sim.run(3.0);
    near(sim.at(someone).x, 20.0 - 0.35, 0.06);
    assert!(sim.at(someone).z > 8.0);
    near(sim.at(someone).y, 0.0, 0.05);

    sim.walk(someone, Vec3::ZERO);
    sim.run(0.5);
    let rest = sim.at(someone);
    sim.run(0.5);
    assert!(sim.at(someone).distance(rest) < 1e-3);
}

#[test]
fn jumps_reach_the_chosen_height_once() {
    let mut sim = Sim::new();
    let someone = sim.character(Vec3::ZERO);
    sim.run(0.2);
    let start = sim.at(someone).y;
    sim.world.get_mut::<CharacterInput>(someone).unwrap().jump = true;
    let mut highest = 0.0_f32;
    for tick in 0..50 {
        sim.run(DT);
        highest = highest.max(sim.at(someone).y - start);
        if tick == 5 {
            assert!(!sim.world.get::<CharacterMotion>(someone).unwrap().grounded);
        }
        if tick == 30 {
            sim.world.get_mut::<CharacterInput>(someone).unwrap().jump = false;
        }
    }
    near(highest, 1.1, 0.03);
    sim.run(0.5);
    near(sim.at(someone).y, start, 0.02);

    sim.solid(Vec3::Y * 2.6, Vec3::new(4.0, 1.0, 4.0));
    sim.world.get_mut::<CharacterInput>(someone).unwrap().jump = true;
    sim.run(0.15);
    sim.world.get_mut::<CharacterInput>(someone).unwrap().jump = false;
    sim.run(0.35);
    near(sim.at(someone).y, start, 0.02);
}

#[test]
fn stairs_and_gentle_slopes_can_be_climbed() {
    let mut sim = Sim::new();
    for step in 0..5 {
        let top = 0.25 * (step + 1) as f32;
        let place = Vec3::new(3.0 + step as f32 * 0.5, top * 0.5, 0.0);
        sim.solid(place, Vec3::new(0.5, top, 4.0));
    }
    sim.solid(Vec3::new(8.0, 0.625, 0.0), Vec3::new(5.5, 1.25, 4.0));
    sim.solid(Vec3::new(3.0, 0.3, 10.0), Vec3::new(1.0, 0.6, 4.0));
    for (z, degrees) in [(20.0, 30.0_f32), (30.0, 60.0)] {
        let ramp = sim.solid(Vec3::new(8.0, 0.0, z), Vec3::new(16.0, 0.1, 4.0));
        sim.world.get_mut::<Transform>(ramp).unwrap().rotation =
            Quat::from_rotation_z(degrees.to_radians());
    }
    let walkers = [0.0, 10.0, 20.0, 30.0].map(|z| {
        let x = if z < 15.0 { 0.0 } else { 6.0 };
        sim.character(Vec3::new(x, 0.1, z))
    });
    for walker in walkers {
        sim.walk(walker, Vec3::X);
    }
    sim.run(2.0);
    let [stairs, ledge, gentle, steep] = walkers.map(|walker| sim.at(walker));
    near(stairs.y, 1.25, 0.05);
    assert!(stairs.x > 6.0, "{stairs}");
    assert!(ledge.x < 2.5 && ledge.y < 0.05, "{ledge}");
    assert!(gentle.y > 1.5, "{gentle}");
    assert!(steep.y < 0.7, "{steep}");
}

#[test]
fn characters_push_crates_but_not_walls() {
    let mut sim = Sim::new();
    let someone = sim.character(Vec3::ZERO);
    let light = sim.crate_at(Vec3::new(2.0, 0.5, 0.0));
    sim.run(0.5);
    sim.walk(someone, Vec3::X);
    sim.run(2.0);
    let pushed = sim.at(light);
    assert!(pushed.x > 3.5, "{pushed}");
    assert!(pushed.y < 0.7, "{pushed}");
    assert!(sim.at(someone).x < pushed.x - 0.5);
    let speed = sim.world.get::<Velocity>(light).unwrap().linear.length();
    assert!(speed < 6.0, "pushed, not launched: {speed}");

    let top = sim.character(Vec3::new(pushed.x, 1.5, 10.0));
    sim.crate_at(Vec3::new(pushed.x, 0.5, 10.0));
    sim.run(2.0);
    near(sim.at(top).y, 1.0, 0.06);
}

#[test]
fn the_same_world_always_gives_the_same_result() {
    let simulate = || {
        let mut sim = Sim::new();
        let someone = sim.character(Vec3::new(-3.0, 0.0, 0.0));
        let crates: Vec<_> = (0..12)
            .map(|i| sim.crate_at(Vec3::new((i % 3) as f32 * 1.05, 0.5 + (i / 3) as f32, 0.1)))
            .collect();
        sim.walk(someone, Vec3::X);
        sim.run(4.0);
        crates.iter().map(|&c| sim.at(c)).collect::<Vec<_>>()
    };
    let first = simulate();
    assert!(first.iter().any(|at| at.x > 4.0), "they were pushed");
    assert_eq!(first, simulate());
}

#[test]
fn moving_platforms_carry_and_push_characters() {
    let mut sim = Sim::new();
    let platform = sim.solid(Vec3::new(0.0, 0.5, 0.0), Vec3::new(4.0, 1.0, 4.0));
    let kinematic = RigidBody {
        kind: BodyKind::Kinematic,
        ..Default::default()
    };
    sim.world.insert(platform, kinematic);
    let rider = sim.character(Vec3::Y);
    let bystander = sim.character(Vec3::new(4.0, 0.0, 0.0));
    for _ in 0..180 {
        sim.world
            .get_mut::<Transform>(platform)
            .unwrap()
            .translation
            .x += 2.0 * DT;
        sim.run(DT);
    }
    near(sim.at(rider).x, 6.0, 0.1);
    near(sim.at(rider).y, 1.0, 0.05);
    assert!(sim.at(bystander).x > 8.0, "{}", sim.at(bystander));

    sim.walk(rider, Vec3::ZERO);
    sim.world.get_mut::<Transform>(rider).unwrap().translation = Vec3::new(7.5, 1.0, 0.0);
    sim.run(0.1);
    for i in 1..=120 {
        let mut place = sim.world.get_mut::<Transform>(platform).unwrap();
        place.translation.y += 1.0 * DT;
        place.rotation = Quat::from_rotation_y(i as f32 / 120.0 * std::f32::consts::FRAC_PI_2);
        drop(place);
        sim.run(DT);
    }
    let end = Vec3::new(6.0, 3.0, -1.5);
    assert!(sim.at(rider).distance(end) < 0.1, "{}", sim.at(rider));
}

#[test]
fn a_follower_predicts_walking_exactly() {
    let mut sim = Sim::new();
    for step in 1..=4 {
        let height = step as f32 * 0.25;
        let at = Vec3::new(3.0 + step as f32 * 0.5, height * 0.5, 0.0);
        sim.solid(at, Vec3::new(0.5, height, 4.0));
    }
    sim.solid(Vec3::new(9.0, 2.0, 0.0), Vec3::new(1.0, 4.0, 8.0));
    let low = sim.solid(Vec3::new(-2.0, 0.1, 0.0), Vec3::new(0.5, 0.2, 0.5));
    sim.world.insert(low, RigidBody::default());
    sim.world.get_mut::<Collider>(low).unwrap().density = 1e6;
    let crates = [sim.crate_at(Vec3::new(0.0, 0.5, 4.0)), low];
    let walker = sim.character(Vec3::ZERO);
    sim.run(1.0);

    let mut follower = Physics::follower();
    let mut copies: std::collections::HashMap<Entity, Entity> = Default::default();
    let mut copy = World::new();
    let inputs = |tick: u32| {
        let angle = if tick < 200 { 0.1 } else { 3.0 };
        CharacterInput {
            direction: Quat::from_rotation_y(angle) * Vec3::X,
            run: tick % 90 > 60,
            jump: tick % 70 == 5,
        }
    };
    for start in (0..500).step_by(12) {
        for entity in sim.world.entities().collect::<Vec<_>>() {
            let to = *copies.entry(entity).or_insert_with(|| copy.spawn(()));
            copy.insert(to, *sim.world.get::<Transform>(entity).unwrap());
            if let Some(collider) = sim.world.get::<Collider>(entity) {
                copy.insert(to, collider.clone());
            }
            if let Some(body) = sim.world.get::<RigidBody>(entity) {
                copy.insert(to, body.clone());
            }
            if let Some(character) = sim.world.get::<Character>(entity) {
                copy.insert(to, character.clone());
            }
        }
        follower.follow(&mut copy, &sim.assets);
        let mut body = Body::read(&sim.world, walker).unwrap();
        for tick in start..start + 12 {
            let intent =
                PlayerIntent::from_character(Default::default(), &inputs(tick), Quat::IDENTITY);
            follower.advance(copies[&walker], &mut body, &intent, false, DT);
            sim.world.insert(walker, inputs(tick));
            sim.run(DT);
        }
        let expected = Body::read(&sim.world, walker).unwrap();
        assert_eq!(body, expected, "after {start}");
        for entity in crates {
            let seen = copy.get::<Transform>(copies[&entity]).unwrap().translation;
            assert!(seen.distance(sim.at(entity)) < 0.01, "only moves when told");
        }
    }
    assert!(sim.at(walker).distance(Vec3::ZERO) > 2.0);
}

#[test]
fn paused_characters_wait() {
    let mut sim = Sim::new();
    let walker = sim.character(Vec3::Y * 3.0);
    sim.run(0.2);
    let (place, motion) = (
        sim.at(walker),
        *sim.world.get::<CharacterMotion>(walker).unwrap(),
    );
    sim.world.insert(walker, Paused);
    sim.run(0.5);
    assert_eq!(sim.at(walker), place);
    assert_eq!(*sim.world.get::<CharacterMotion>(walker).unwrap(), motion);
    sim.world.remove::<Paused>(walker);
    sim.run(1.0);
    near(sim.at(walker).y, 0.0, 0.05);
}

#[test]
fn sensors_notice_characters_without_stopping_them() {
    let mut sim = Sim::new();
    let walker = sim.character(Vec3::ZERO);
    let zone = sim.solid(Vec3::new(3.0, 1.0, 0.0), Vec3::new(1.0, 2.0, 1.0));
    sim.world.get_mut::<Collider>(zone).unwrap().sensor = true;
    let mut touches = Vec::new();
    for _ in 0..120 {
        sim.walk(walker, Vec3::X);
        let contacts = sim.physics.step(&mut sim.world, &sim.assets, DT);
        assert!(contacts.impacts.is_empty());
        for touch in contacts.touches {
            assert!(touch.entities.contains(&walker) && touch.entities.contains(&zone));
            assert_eq!(touch.bodies, touch.entities);
            touches.push((touch.began, sim.at(walker).x));
        }
    }
    near(sim.at(walker).x, 8.0, 0.3);
    let [(true, entered), (false, left)] = touches[..] else {
        panic!("{touches:?}");
    };
    near(entered, 2.15, 0.15);
    near(left, 3.85, 0.15);

    sim.world.get_mut::<Transform>(walker).unwrap().translation = Vec3::X * 3.0;
    sim.walk(walker, Vec3::ZERO);
    let touches = |sim: &mut Sim| {
        let contacts = sim.physics.step(&mut sim.world, &sim.assets, DT);
        contacts.touches.iter().map(|t| t.began).collect::<Vec<_>>()
    };
    assert_eq!(touches(&mut sim), [true]);
    sim.world.despawn(zone);
    assert_eq!(touches(&mut sim), [false]);
}

#[test]
fn looking_finds_the_first_solid_thing() {
    let mut sim = Sim::new();
    let walker = sim.character(Vec3::ZERO);
    let near_thing = sim.solid(Vec3::new(2.0, 1.5, 0.0), Vec3::ONE);
    sim.solid(Vec3::new(4.0, 1.5, 0.0), Vec3::ONE);
    let zone = sim.solid(Vec3::new(1.0, 1.5, 0.0), Vec3::splat(0.5));
    sim.world.get_mut::<Collider>(zone).unwrap().sensor = true;
    sim.run(DT);
    let eyes = Vec3::Y * 1.5;
    let (seen, distance) = sim.look(eyes, Vec3::X, 2.5, walker).unwrap();
    assert_eq!(seen, near_thing);
    near(distance, 1.5, 0.01);
    assert!(sim.look(eyes, Vec3::X, 1.0, walker).is_none());
    assert!(sim.look(eyes, Vec3::NEG_X, 2.5, walker).is_none());
    assert!(sim.look(eyes, Vec3::ZERO, 2.5, walker).is_none());
}

#[test]
fn gravity_can_be_chosen() {
    let mut heights = Vec::new();
    for gravity in [0.0, 1.62, 9.81] {
        let mut sim = Sim::new();
        sim.physics.set_gravity(gravity);
        let ball = sim.crate_at(Vec3::Y * 50.0);
        let player = sim.character(Vec3::X * 5.0);
        sim.run(1.0);
        let fallen = 50.0 - sim.at(ball).y;
        near(fallen, gravity * 0.5, gravity * 0.02 + 1e-4);
        sim.world.get_mut::<CharacterInput>(player).unwrap().jump = true;
        sim.run(DT);
        sim.world.get_mut::<CharacterInput>(player).unwrap().jump = false;
        let mut highest = 0.0_f32;
        for _ in 0..180 {
            sim.run(DT);
            highest = highest.max(sim.at(player).y);
        }
        assert!(sim.at(player).is_finite());
        heights.push(highest);
    }
    let wanted = Character::default().jump_height;
    near(heights[1], wanted, 0.1);
    near(heights[2], wanted, 0.1);
}

#[test]
fn a_changed_model_changes_the_collider() {
    let mut sim = Sim::new();
    let slab = |height: f32| {
        let corner = |x: f32, y: f32, z: f32| Vertex {
            position: Vec3::new(x, y, z),
            normal: Vec3::Y,
            uv: glam::Vec2::ZERO,
        };
        let vertices = [0.0, height]
            .into_iter()
            .flat_map(|y| {
                [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, z)| corner(x, y, z))
            })
            .collect();
        Model {
            meshes: vec![Mesh {
                name: "Slab".into(),
                parts: vec![MeshPart {
                    vertices,
                    indices: vec![0, 1, 2, 4, 5, 6],
                    material: 0,
                }],
            }],
            ..Default::default()
        }
    };
    sim.assets.add_model("slab", slab(1.0));
    sim.world.spawn((
        Transform::default(),
        Collider {
            shape: ColliderShape::Hull,
            ..Default::default()
        },
        MeshRenderer {
            file: "slab".into(),
            mesh: "Slab".into(),
        },
    ));
    let height = |sim: &Sim| {
        let found = sim.look(Vec3::Y * 10.0, Vec3::NEG_Y, 20.0, Entity::NONE);
        10.0 - found.unwrap().1
    };
    sim.run(0.1);
    near(height(&sim), 1.0, 0.01);
    sim.assets.add_model("slab", slab(3.0));
    sim.run(0.1);
    near(height(&sim), 3.0, 0.01);
}

#[test]
fn casts_describe_what_they_hit() {
    let mut sim = Sim::new();
    let wall = sim.solid(Vec3::new(5.0, 1.0, 0.0), Vec3::new(1.0, 2.0, 1.0));
    sim.run(DT);
    let nothing = |_| false;
    let from = Vec3::Y;
    let thin = ray(from, Vec3::X * 3.0, 10.0, &nothing);
    let hit = sim.physics.cast(&thin).unwrap();
    assert_eq!(hit.entity, wall);
    assert!(hit.position.distance(Vec3::new(4.5, 1.0, 0.0)) < 1e-3);
    assert!(hit.normal.distance(Vec3::NEG_X) < 1e-3);

    let beside = Vec3::new(0.0, 1.0, 0.7);
    assert!(
        sim.physics
            .cast(&ray(beside, Vec3::X, 10.0, &nothing))
            .is_none()
    );
    let thick = Cast {
        radius: 0.4,
        ..ray(Vec3::Y, Vec3::X, 10.0, &nothing)
    };
    let hit = sim.physics.cast(&thick).unwrap();
    near(hit.distance, 4.1, 0.01);
    assert!(hit.normal.distance(Vec3::NEG_X) < 1e-3, "{}", hit.normal);
    near(hit.position.x, 4.5, 0.01);
    let wide = Cast {
        from: beside,
        ..thick
    };
    assert!(sim.physics.cast(&wide).is_some());
}

#[test]
fn near_things_are_found_in_order() {
    let mut sim = Sim::new();
    let far = sim.crate_at(Vec3::new(3.0, 0.5, 0.0));
    let close = sim.crate_at(Vec3::new(-1.5, 0.5, 0.0));
    let someone = sim.character(Vec3::new(0.0, 0.0, 2.0));
    let wide = sim.solid(Vec3::new(0.0, 0.5, -20.0), Vec3::new(1.0, 1.0, 38.0));
    sim.run(DT);
    let floor = sim.world.entities().next().unwrap();
    let find = |radius| {
        let found = sim
            .physics
            .near(Vec3::Y * 0.5, radius, &|e| e == floor, None);
        found
            .into_iter()
            .map(|(entity, _)| entity)
            .collect::<Vec<_>>()
    };
    assert_eq!(find(4.0), [close, wide, someone, far]);
    assert_eq!(find(1.2), [close, wide]);
    assert!(find(0.5).is_empty());
}

#[test]
fn the_past_can_be_searched() {
    let mut sim = Sim::new();
    let runner = sim.character(Vec3::new(5.0, 0.0, -2.0));
    let body = sim.crate_at(Vec3::new(8.0, 0.5, 0.0));
    let hand = sim.world.spawn((
        Transform::from_translation(Vec3::Y * 2.0),
        a_box(Vec3::splat(0.4)),
        Parent(body),
    ));
    let wall = sim.solid(Vec3::new(12.0, 1.0, 0.0), Vec3::new(1.0, 8.0, 30.0));
    sim.walk(runner, Vec3::Z);
    let mut history = History::default();
    let mut places = Vec::new();
    for tick in 1..=60 {
        sim.run(DT);
        sim.physics.remember(&mut history, tick);
        places.push(sim.at(runner));
    }
    sim.world.get_mut::<Transform>(body).unwrap().translation.z = 10.0;
    sim.run(DT);
    sim.physics.remember(&mut history, 61);

    let cast = |tick: f64, from: Vec3, radius: f32| {
        let past = history.at(tick);
        let nothing = |_| false;
        let hit = sim.physics.cast(&Cast {
            past: past.as_ref(),
            radius,
            ..ray(from, Vec3::X, 20.0, &nothing)
        });
        hit.map(|hit| hit.entity)
    };
    for tick in [30.0_f64, 41.5, 60.0] {
        let before = places[tick as usize - 1];
        let after = places[(tick.ceil() as usize - 1).min(59)];
        let at = Vec3::new(0.0, 1.0, (before.z + after.z) * 0.5);
        for radius in [0.0, 0.1] {
            assert_eq!(cast(tick, at, radius), Some(runner), "{tick}");
        }
    }
    let old = Vec3::new(0.0, 1.0, places[29].z);
    assert_ne!(cast(61.0, old, 0.0), Some(runner));
    let line = Vec3::new(0.0, 0.5, 0.0);
    assert_eq!(cast(60.0, line, 0.0), Some(body));
    assert_eq!(cast(62.0, line, 0.0), Some(wall));
    assert_eq!(cast(60.0, Vec3::new(0.0, 2.5, 0.0), 0.0), Some(hand));
    assert_eq!(cast(62.0, Vec3::new(0.0, 2.5, 0.0), 0.0), Some(wall));
    let past = history.at(30.0).unwrap();
    let found = sim
        .physics
        .near(old.with_x(5.0), 0.5, &|_| false, Some(&past));
    assert!(found.iter().any(|(entity, _)| *entity == runner));
    let found = sim.physics.near(old.with_x(5.0), 0.5, &|_| false, None);
    assert!(found.iter().all(|(entity, _)| *entity != runner));
}

#[test]
fn a_steered_character_moves_by_its_velocity() {
    let mut sim = Sim::new();
    sim.solid(Vec3::new(5.0, 2.0, 0.0), Vec3::new(1.0, 4.0, 8.0));
    let walker = sim.character(Vec3::ZERO);
    sim.run(0.2);
    let mut body = Body::read(&sim.world, walker).unwrap();
    let mut follower = Physics::follower();
    follower.follow(&mut sim.world, &sim.assets);
    let intent = PlayerIntent::default();
    for tick in 0..120 {
        body.motion.velocity.x = 6.0;
        body.motion.velocity.y = match (tick, body.motion.grounded) {
            (10, _) => 5.0,
            (_, true) => 0.0,
            _ => body.motion.velocity.y - 9.81 * DT,
        };
        follower.advance(walker, &mut body, &intent, true, DT);
        if tick == 20 {
            near(body.feet.x, 2.1, 0.01);
            assert!(body.feet.y > 0.5 && !body.motion.grounded);
        }
    }
    assert!(body.motion.grounded && body.feet.y < 0.05);
    near(body.feet.x, 4.5 - 0.35 - 0.02, 0.02);
}

#[test]
fn characters_can_turn_to_where_they_walk() {
    let mut sim = Sim::new();
    let walker = sim.character(Vec3::ZERO);
    sim.world.get_mut::<Character>(walker).unwrap().faces = Facing::Movement;
    sim.walk(walker, Vec3::X);
    sim.run(DT);
    let forward = |sim: &Sim| sim.world.get::<Transform>(walker).unwrap().rotation * Vec3::NEG_Z;
    assert!(forward(&sim).distance(Vec3::X) > 0.5, "not at once");
    sim.run(0.5);
    assert!(forward(&sim).distance(Vec3::X) < 1e-3);
    sim.walk(walker, Vec3::ZERO);
    sim.run(0.5);
    assert!(forward(&sim).distance(Vec3::X) < 1e-3);
}
