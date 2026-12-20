use glam::{Affine3A, Quat, Vec3};
use narcoleptic_ecs::{Component, Entity, Registry, World};
use narcoleptic_scene::{
    Data, Datum, GlobalTransform, Name, Parent, PointLight, Scripts, Transform, despawn_tree,
    load_scene, register_components, save_scene, update_transforms,
};

#[derive(Debug, Clone, Default, PartialEq, Component)]
struct Follow {
    target: Entity,
    others: Vec<Entity>,
}

fn registry() -> Registry {
    let mut registry = Registry::default();
    register_components(&mut registry);
    registry.register::<Follow>();
    registry
}

fn position(world: &World, entity: Entity) -> Vec3 {
    let global = world.get::<GlobalTransform>(entity).unwrap();
    global.current.translation.into()
}

#[test]
fn saved_scenes_load_exactly_and_save_the_same_again() {
    let registry = registry();
    let mut world = World::new();
    let gone = world.spawn(());
    let child = world.spawn((
        Name::new("Child \"quoted\""),
        Transform {
            translation: Vec3::new(0.1, 1.0 / 3.0, -1e-30),
            rotation: Quat::from_rotation_y(0.7),
            scale: Vec3::splat(1.1),
        },
    ));
    let parent = world.spawn((Transform::default(), PointLight::default()));
    world.insert(child, Parent(parent));
    world.despawn(gone);
    let nothing = world.spawn(());
    let follow = Follow {
        target: gone,
        others: vec![child, nothing],
    };
    world.insert(parent, follow);

    let text = save_scene(&world, &registry).unwrap();
    let mut loaded = World::new();
    loaded.spawn((Name::new("Already here"),));
    let entities = load_scene(&text, &mut loaded, &registry).unwrap();
    assert_eq!(entities.len(), 3, "{text}");

    let find = |test: &dyn Fn(Entity) -> bool| *entities.iter().find(|&&e| test(e)).unwrap();
    let new_child = find(&|e| loaded.has::<Name>(e));
    let new_parent = find(&|e| loaded.has::<PointLight>(e));
    assert_eq!(loaded.get::<Parent>(new_child).unwrap().0, new_parent);
    assert_eq!(
        *loaded.get::<Transform>(new_child).unwrap(),
        *world.get::<Transform>(child).unwrap()
    );
    let follow = loaded.get::<Follow>(new_parent).unwrap();
    assert_eq!(follow.target, Entity::NONE);
    assert_eq!(follow.others[0], new_child);

    let mut alone = World::new();
    load_scene(&text, &mut alone, &registry).unwrap();
    assert_eq!(save_scene(&alone, &registry).unwrap(), text);
}

#[test]
fn broken_files_are_explained_and_change_nothing() {
    let registry = registry();
    let mut world = World::new();
    for (entities, hint) in [
        ("{1: {\"Nmae\": \"x\"}}", "3:"),
        ("{1: {\"Nmae\": \"x\"}}", "no component called Nmae"),
        ("{1: {\"Name\": 5}}", "3:"),
        ("{1: {\"PointLight\": (colour: (1, 1, 1))}}", "colour"),
        ("{1: {\"Parent\": 7}}", "refers to entity 7"),
        ("{1: {}, 1: {}}", "two entities 1"),
        ("{0: {}}", "start at 1"),
        ("{1: {\"Name\": \"a\", \"Name\": \"b\"}}", "twice"),
        ("{1: {}", "3:"),
    ] {
        let text = format!("(\nversion: 1,\nentities: {entities})");
        let error = load_scene(&text, &mut world, &registry).unwrap_err();
        assert!(format!("{error:#}").contains(hint), "{entities}: {error:#}");
        assert!(world.is_empty());
    }
    let newer = load_scene("(version: 2, stuff: 1)", &mut world, &registry);
    assert!(newer.unwrap_err().to_string().contains("version 2"));
}

#[test]
fn children_move_with_their_parents() {
    let mut world = World::new();
    let hand = world.spawn((Transform::from_translation(Vec3::X),));
    let arm = world.spawn((Transform {
        translation: Vec3::X * 2.0,
        scale: Vec3::splat(3.0),
        ..Default::default()
    },));
    let body = world.spawn((Transform {
        translation: Vec3::Y,
        rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        ..Default::default()
    },));
    world.insert(hand, Parent(arm));
    world.insert(arm, Parent(body));
    update_transforms(&mut world);
    assert!(position(&world, hand).distance(Vec3::new(0.0, 1.0, -5.0)) < 1e-5);

    world.get_mut::<Transform>(body).unwrap().translation.y = 3.0;
    update_transforms(&mut world);
    let global = *world.get::<GlobalTransform>(hand).unwrap();
    assert!((global.at(0.5).translation.y - 2.0).abs() < 1e-5);
    assert_eq!(global.at(1.0), global.current);
    assert_eq!(global.at(0.0), global.previous);

    world.despawn(body);
    update_transforms(&mut world);
    assert!(position(&world, arm).distance(Vec3::X * 2.0) < 1e-5);
    world.remove::<Transform>(arm);
    update_transforms(&mut world);
    assert!(!world.has::<GlobalTransform>(arm));
    assert!(position(&world, hand).distance(Vec3::X) < 1e-5);
}

#[test]
fn loops_of_parents_are_survived() {
    let mut world = World::new();
    let [a, b, c] = [0; 3].map(|_| world.spawn((Transform::from_translation(Vec3::X),)));
    world.insert(a, Parent(b));
    world.insert(b, Parent(a));
    world.insert(c, Parent(c));
    update_transforms(&mut world);
    assert!(world.get::<GlobalTransform>(a).unwrap().current != Affine3A::ZERO);
    despawn_tree(&mut world, a);
    assert!(!world.contains(a) && !world.contains(b) && world.contains(c));
}

#[test]
fn scripts_and_their_data_are_saved() {
    let mut registry = Registry::default();
    register_components(&mut registry);
    let text = r#"(version: 1, entities: {
        1: {
            "Scripts": ["a.luau", "a.client.luau"],
            "Data": {"speed": Number(2.5), "friend": Entity(2), "label": Text("hi"), "open": Bool(true), "at": Vector((1, 2, 3))},
            "Usable": "Open",
        },
        2: {},
    })"#;
    let mut world = World::new();
    let entities = load_scene(text, &mut world, &registry).unwrap();
    let data = world.get::<Data>(entities[0]).unwrap().0.clone();
    assert_eq!(data["speed"], Datum::Number(2.5));
    assert_eq!(data["friend"], Datum::Entity(entities[1]));
    assert_eq!(data.len(), 5);
    let saved = save_scene(&world, &registry).unwrap();
    let mut again = World::new();
    let entities = load_scene(&saved, &mut again, &registry).unwrap();
    assert_eq!(save_scene(&again, &registry).unwrap(), saved);
    assert_eq!(again.get::<Scripts>(entities[0]).unwrap().0.len(), 2);

    let twice = text.replace("\"speed\"", "\"open\"");
    let error = load_scene(&twice, &mut World::new(), &registry).unwrap_err();
    assert!(error.to_string().contains("open is there twice"), "{error}");
}

#[test]
fn files_only_contain_what_differs_from_the_defaults() {
    let registry = registry();
    let mut world = World::new();
    world.spawn((Transform::from_translation(Vec3::X), PointLight::default()));
    let text = save_scene(&world, &registry).unwrap();
    assert!(text.contains("\"PointLight\": (),"), "{text}");
    assert!(
        text.contains("\"Transform\": (translation: (1.0, 0.0, 0.0)),"),
        "{text}"
    );
}
