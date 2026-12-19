use std::{collections::BTreeMap, panic::catch_unwind};

use narcoleptic_ecs::{Component, Entity, Without, World};

#[derive(Debug, Clone, Default, PartialEq)]
struct A(u32);
#[derive(Debug, Clone, Default, PartialEq)]
struct B(u32);
impl Component for A {}
impl Component for B {}

#[test]
fn dead_entities_stay_dead_when_their_slot_is_reused() {
    let mut world = World::new();
    let first = world.spawn((A(1),));
    assert!(world.despawn(first));
    let second = world.spawn((B(2),));
    assert_ne!(first, second);
    assert!(!world.contains(first));
    assert!(world.get::<A>(first).is_none() && world.get::<A>(second).is_none());
    assert!(world.get::<B>(first).is_none());
    assert_eq!(world.insert(first, B(9)), None);
    assert_eq!(*world.get::<B>(second).unwrap(), B(2));
    assert!(!world.despawn(first));
    assert!(!world.contains(Entity::NONE));
    assert_eq!(world.len(), 1);
    assert_eq!(Entity::from_bits(second.to_bits()), second);
}

#[test]
fn queries_match_the_right_entities() {
    let mut world = World::new();
    let both = world.spawn((A(1), B(10)));
    let only_a = world.spawn((A(2),));
    let only_b = world.spawn((B(20),));

    world.each::<(&mut A, &B)>(|_, (a, b)| a.0 += b.0);
    assert_eq!(world.get::<A>(both).unwrap().0, 11);
    assert_eq!(world.get::<A>(only_a).unwrap().0, 2);

    let mut seen = Vec::new();
    world.each::<(&A, Option<&B>)>(|entity, (_, b)| seen.push((entity, b.is_some())));
    assert_eq!(seen, [(both, true), (only_a, false)]);

    let mut seen = Vec::new();
    world.each::<(&B, Without<A>)>(|entity, _| seen.push(entity));
    assert_eq!(seen, [only_b]);

    struct Never;
    impl Component for Never {}
    world.each::<(&A, &Never)>(|_, _| panic!("nothing has this component"));
    let mut count = 0;
    world.each::<Without<Never>>(|_, ()| count += 1);
    assert_eq!(count, 3);
}

#[test]
fn different_components_can_be_used_at_the_same_time() {
    let mut world = World::new();
    world.spawn((A(1), B(1)));
    world.each::<&mut A>(|entity, a| {
        a.0 += world.get::<B>(entity).unwrap().0;
        world.each::<&mut B>(|_, b| b.0 += 1);
    });
    let conflict = std::panic::AssertUnwindSafe(|| world.each::<(&mut A, &A)>(|_, _| {}));
    let message = catch_unwind(conflict).unwrap_err();
    let message = message.downcast_ref::<String>().unwrap();
    assert!(message.contains("::A is read while it is being changed"));
    world.each::<&mut A>(|_, a| assert_eq!(a.0, 2));
}

#[test]
fn random_changes_match_a_simple_model() {
    let mut world = World::new();
    let mut model: BTreeMap<Entity, (Option<u32>, Option<u32>)> = BTreeMap::new();
    let mut state = 12345_u32;
    let mut random = |limit: u32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state % limit
    };
    for step in 0..20_000 {
        let pick = model.keys().nth(random(60) as usize).copied();
        match (random(7), pick) {
            (0 | 1, _) => {
                let entity = world.spawn((A(step),));
                assert!(model.insert(entity, (Some(step), None)).is_none());
            }
            (2, Some(entity)) => {
                assert!(world.despawn(entity));
                model.remove(&entity);
            }
            (3, Some(entity)) => {
                let old = model.get_mut(&entity).unwrap().0.replace(step);
                assert_eq!(world.insert(entity, A(step)), old.map(A));
            }
            (4, Some(entity)) => {
                let old = model.get_mut(&entity).unwrap().1.replace(step);
                assert_eq!(world.insert(entity, B(step)), old.map(B));
            }
            (5, Some(entity)) => {
                let old = model.get_mut(&entity).unwrap().0.take();
                assert_eq!(world.remove::<A>(entity), old.map(A));
            }
            (6, Some(entity)) => {
                let old = model.get_mut(&entity).unwrap().1.take();
                assert_eq!(world.remove::<B>(entity), old.map(B));
            }
            _ => {}
        }
        if step % 500 == 0 {
            let mut found = BTreeMap::new();
            world.each::<(Option<&A>, Option<&B>)>(|entity, (a, b)| {
                found.insert(entity, (a.map(|a| a.0), b.map(|b| b.0)));
            });
            assert_eq!(found, model);
            let mut both = 0;
            world.each::<(&A, &B)>(|_, _| both += 1);
            let expected = model.values().filter(|(a, b)| a.is_some() && b.is_some());
            assert_eq!(both, expected.count());
        }
    }
    assert!(model.len() > 100);
}

#[test]
fn changes_can_be_found() {
    #[derive(Debug, Default, PartialEq, Component)]
    struct Speed(f32);

    let mut registry = narcoleptic_ecs::Registry::default();
    let info = *registry.register::<Speed>();
    let mut world = World::new();
    let [a, b, c] = [1.0, 2.0, 3.0].map(|speed| world.spawn((Speed(speed),)));
    assert_eq!(info.changed_since(&world, 0), [a, b, c]);

    let time = world.advance_change_time();
    assert!(info.changed_since(&world, time).is_empty());
    let _ = *world.get::<Speed>(a).unwrap();
    world.each::<&Speed>(|_, _| {});
    assert!(info.changed_since(&world, time).is_empty());

    world.get_mut::<Speed>(b).unwrap().0 = 5.0;
    assert_eq!(info.changed_since(&world, time), [b]);
    world.despawn(a);
    assert_eq!(info.changed_since(&world, time), [b]);
    assert_eq!(info.count(&world), 2);

    let time = world.advance_change_time();
    world.each::<&mut Speed>(|entity, speed| assert!(entity != a && speed.0 > 0.0));
    world.insert(c, Speed(1.0));
    assert_eq!(info.changed_since(&world, time).len(), 2);
}
