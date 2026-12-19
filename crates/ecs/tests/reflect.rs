use glam::{Quat, Vec2, Vec3, Vec4};
use narcoleptic_ecs::{
    Component, Entity, Reflect, Registry, Shape, ShapedSeed, ShapedValue, Value, World,
};
use serde::de::DeserializeSeed;

#[derive(Debug, Clone, Default, PartialEq, Reflect)]
struct Inner {
    weight: f64,
    label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Reflect)]
enum Mode {
    #[default]
    Off,
    Level(f32),
    Custom(Inner),
}

#[derive(Debug, Clone, Default, PartialEq, Reflect)]
struct Wrapper(u8);

#[derive(Debug, Clone, PartialEq, Component)]
struct Everything {
    #[doc = " Whether it is on."]
    #[doc = " Really."]
    on: bool,
    small: i8,
    big: i64,
    ratio: f32,
    name: String,
    a: Vec2,
    b: Vec3,
    c: Vec4,
    turn: Quat,
    target: Entity,
    maybe: Option<Vec3>,
    list: Vec<Mode>,
    inner: Inner,
    wrapper: Wrapper,
}

impl Default for Everything {
    fn default() -> Self {
        Self {
            on: true,
            small: -5,
            big: i64::MIN,
            ratio: 0.1,
            name: "default \"quoted\"\n".into(),
            a: Vec2::ONE,
            b: Vec3::new(1.0 / 3.0, f32::MIN_POSITIVE, -0.0),
            c: Vec4::ONE,
            turn: Quat::from_rotation_x(1.0),
            target: Entity::from_bits(7 << 32 | 3),
            maybe: None,
            list: vec![],
            inner: Inner::default(),
            wrapper: Wrapper(200),
        }
    }
}

fn sample() -> Everything {
    Everything {
        on: false,
        maybe: Some(Vec3::Y),
        list: vec![
            Mode::Off,
            Mode::Level(0.3),
            Mode::Custom(Inner {
                weight: 1e-300,
                label: "ü".into(),
            }),
        ],
        ..Default::default()
    }
}

#[test]
fn survives_text_and_binary_formats_exactly() {
    for original in [Everything::default(), sample()] {
        let value = original.to_value();
        let shaped = ShapedValue(&value, Everything::SHAPE);

        let text = ron::ser::to_string_pretty(&shaped, Default::default()).unwrap();
        let read = ron::Options::default()
            .from_str_seed(&text, ShapedSeed(Everything::SHAPE))
            .unwrap_or_else(|error| panic!("{error}\n{text}"));
        assert_eq!(read, value);
        assert_eq!(Everything::from_value(read).unwrap(), original);

        let bytes = postcard::to_stdvec(&shaped).unwrap();
        let mut reader = postcard::Deserializer::from_bytes(&bytes);
        let read = ShapedSeed(Everything::SHAPE)
            .deserialize(&mut reader)
            .unwrap();
        assert_eq!(read, value);
        assert!(reader.finalize().unwrap().is_empty());
    }
}

fn parse(text: &str) -> Result<Everything, String> {
    let value = ron::Options::default()
        .from_str_seed(text, ShapedSeed(Everything::SHAPE))
        .map_err(|error| error.to_string())?;
    Everything::from_value(value).map_err(|error| error.to_string())
}

#[test]
fn missing_fields_get_defaults_and_mistakes_are_explained() {
    let partial = parse("(ratio: 2, list: [Level(1)], inner: (label: \"x\"))").unwrap();
    assert_eq!(partial.ratio, 2.0);
    assert_eq!(partial.list, [Mode::Level(1.0)]);
    assert_eq!(partial.inner.label, "x");
    assert_eq!(partial.name, Everything::default().name);

    for (text, hint) in [
        ("(small: 300)", "small: 300 is not between -128 and 127"),
        ("(rato: 1.0)", "rato"),
        ("(ratio: 1.0, ratio: 2.0)", "ratio"),
        ("(list: [Sideways])", "Sideways"),
        ("(on: 5)", "1:6"),
    ] {
        let error = parse(text).unwrap_err();
        assert!(error.contains(hint), "{text} gave: {error}");
    }
}

#[test]
fn shapes_describe_the_source_code() {
    let Shape::Struct { name, fields, .. } = Everything::SHAPE else {
        panic!("not a struct");
    };
    assert_eq!(*name, "Everything");
    assert_eq!(fields[0].name, "on");
    assert_eq!(fields[0].doc, "Whether it is on. Really.");
    assert!(matches!(
        fields[1].shape,
        Shape::Int {
            min: -128,
            max: 127
        }
    ));
    assert!(matches!(
        fields.last().unwrap().shape,
        Shape::Int { min: 0, max: 255 }
    ));
}

#[test]
fn components_can_be_used_by_name() {
    let mut registry = Registry::default();
    registry.register::<Everything>();
    registry.register::<Everything>();
    let info = registry.get("Everything").unwrap();
    let mut world = World::new();
    let entity = world.spawn(());
    assert_eq!(info.get(&world, entity), None);

    let change = Value::Struct(vec![("ratio", Value::Float(4.0))]);
    assert!(!info.patch(&world, entity, change.clone()).unwrap());
    info.insert(&mut world, entity, sample().to_value())
        .unwrap();
    assert!(info.patch(&world, entity, change).unwrap());
    let expected = Everything {
        ratio: 4.0,
        ..sample()
    };
    assert_eq!(*world.get::<Everything>(entity).unwrap(), expected);

    let wrong = Value::Struct(vec![(
        "inner",
        Value::Struct(vec![("label", Value::Int(1))]),
    )]);
    let error = info.patch(&world, entity, wrong).unwrap_err().to_string();
    assert!(
        error.starts_with("Everything.inner.label: expected text"),
        "{error}"
    );

    assert!(info.remove(&mut world, entity));
    assert!(!world.has::<Everything>(entity));
}

#[test]
fn entities_inside_values_can_be_replaced() {
    #[derive(Default, Reflect)]
    struct Links {
        one: Entity,
        many: Vec<Option<Entity>>,
    }
    let old = Entity::from_bits(1);
    let new = Entity::from_bits(2);
    let mut value = Links {
        one: old,
        many: vec![None, Some(old)],
    }
    .to_value();
    value.map_entities(&mut |entity| if entity == old { new } else { entity });
    let links = Links::from_value(value).unwrap();
    assert_eq!(links.one, new);
    assert_eq!(links.many, [None, Some(new)]);
}
