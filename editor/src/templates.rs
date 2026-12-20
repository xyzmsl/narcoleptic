use glam::{Quat, Vec3};
use narcoleptic_assets::SHAPES;
use narcoleptic_ecs::{Entity, Reflect, Value};
use narcoleptic_physics::{Capsule, Character, Collider, ColliderShape, RigidBody};
use narcoleptic_scene::{
    Camera, Environment, MeshRenderer, Music, Name, PointLight, SavedEntity, SavedScene, Scripts,
    SoundSource, Sun, Transform,
};

pub const NOT_ADDABLE: [&str; 7] = [
    "Name",
    "Parent",
    "CharacterInput",
    "CharacterMotion",
    "CharacterState",
    "LooksAt",
    "Velocity",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Template {
    Empty,
    Shape(&'static str),
    Crate,
    PointLight,
    Sun,
    Sky,
    PlayerStart,
    Zone,
    Sound,
    Music,
    Camera,
}

pub const SHAPE_NAMES: [&str; 6] = ["Box", "Sphere", "Cylinder", "Cone", "Capsule", "Ramp"];

pub const OTHERS: [(&str, Template); 10] = [
    ("Falling crate", Template::Crate),
    ("Point light", Template::PointLight),
    ("Sun", Template::Sun),
    ("Sky", Template::Sky),
    ("Player start", Template::PlayerStart),
    ("Zone", Template::Zone),
    ("Sound", Template::Sound),
    ("Music", Template::Music),
    ("Camera", Template::Camera),
    ("Empty", Template::Empty),
];

#[derive(Default)]
pub struct Parts(SavedEntity);

impl Parts {
    pub fn named(name: &str) -> Self {
        Self::default().with("Name", Name::new(name))
    }

    pub fn with(mut self, name: &'static str, component: impl Reflect) -> Self {
        self.0.insert(name, component.to_value());
        self
    }

    pub fn at(self, place: Vec3) -> Self {
        self.with("Transform", Transform::from_translation(place))
    }

    pub fn build(self) -> SavedEntity {
        self.0
    }
}

impl From<SavedEntity> for Parts {
    fn from(entity: SavedEntity) -> Self {
        Self(entity)
    }
}

impl Template {
    pub fn build(self, ground: Vec3) -> SavedEntity {
        let shape = |mesh: &str| MeshRenderer {
            file: SHAPES.to_owned(),
            mesh: mesh.to_owned(),
        };
        match self {
            Self::Empty => Parts::named("Empty").at(ground),
            Self::Shape(name) => {
                let height = if name == "Capsule" { 2.0 } else { 1.0 };
                Parts::named(name)
                    .at(ground + Vec3::Y * height * 0.5)
                    .with("MeshRenderer", shape(name))
                    .with("Collider", collider_for_shape(name))
            }
            Self::Crate => Parts::named("Crate")
                .at(ground + Vec3::Y * 0.5)
                .with("MeshRenderer", shape("Box"))
                .with("Collider", Collider::default())
                .with("RigidBody", RigidBody::default()),
            Self::PointLight => Parts::named("Light")
                .at(ground + Vec3::Y * 2.5)
                .with("PointLight", PointLight::default()),
            Self::Sun => Parts::named("Sun")
                .with(
                    "Transform",
                    Transform {
                        translation: ground + Vec3::Y * 5.0,
                        rotation: Quat::from_rotation_y(0.6) * Quat::from_rotation_x(-0.9),
                        scale: Vec3::ONE,
                    },
                )
                .with("Sun", Sun::default()),
            Self::Sky => Parts::named("Sky").with("Environment", Environment::default()),
            Self::PlayerStart => Parts::named("Player")
                .at(ground)
                .with("MeshRenderer", shape("Person"))
                .with("Character", Character::default()),
            Self::Zone => Parts::named("Zone").at(ground + Vec3::Y).with(
                "Collider",
                Collider {
                    shape: ColliderShape::Box(Vec3::splat(2.0)),
                    sensor: true,
                    ..Default::default()
                },
            ),
            Self::Sound => Parts::named("Sound")
                .at(ground + Vec3::Y)
                .with("SoundSource", SoundSource::default()),
            Self::Music => Parts::named("Music").with("Music", Music::default()),
            Self::Camera => Parts::named("Camera")
                .at(ground + Vec3::Y * 1.7)
                .with("Camera", Camera::default()),
        }
        .build()
    }
}

fn collider_for_shape(name: &str) -> Collider {
    let shape = match name {
        "Sphere" => ColliderShape::Sphere(0.5),
        "Capsule" => ColliderShape::Capsule(Default::default()),
        "Box" => ColliderShape::Box(Vec3::ONE),
        _ => ColliderShape::Hull,
    };
    Collider {
        shape,
        ..Default::default()
    }
}

pub fn floor(place: Vec3) -> SavedEntity {
    mesh_parts(SHAPES, "Floor", place)
        .with("Name", Name::new("Ground"))
        .with(
            "Collider",
            Collider {
                shape: ColliderShape::Box(Vec3::new(40.0, 1.0, 40.0)),
                offset: Vec3::Y * -0.5,
                ..Default::default()
            },
        )
        .build()
}

pub fn new_scene() -> SavedScene {
    let ground = floor(Vec3::ZERO);
    (1..)
        .zip([
            Template::Sky.build(Vec3::ZERO),
            Template::Sun.build(Vec3::ZERO),
            ground,
            Template::PlayerStart.build(Vec3::Z * 4.0),
        ])
        .collect()
}

pub fn fitted(bounds: Option<(Vec3, Vec3)>) -> Collider {
    let Some((min, max)) = bounds else {
        return Collider::default();
    };
    Collider {
        shape: ColliderShape::Box((max - min).max(Vec3::splat(0.02))),
        offset: (min + max) * 0.5,
        ..Default::default()
    }
}

pub fn fitted_shape(variant: &str, bounds: Option<(Vec3, Vec3)>) -> Option<Value> {
    let size = bounds.map_or(Vec3::ONE, |(min, max)| max - min);
    let wide = size.x.max(size.z) * 0.5;
    let shape = match variant {
        "Box" => ColliderShape::Box(size.max(Vec3::splat(0.02))),
        "Sphere" => ColliderShape::Sphere(size.max_element() * 0.5),
        "Capsule" if bounds.is_some() => ColliderShape::Capsule(Capsule {
            radius: wide.min(size.y * 0.5),
            height: size.y,
        }),
        "Capsule" => ColliderShape::Capsule(Default::default()),
        "Hull" => ColliderShape::Hull,
        "Mesh" => ColliderShape::Mesh,
        _ => return None,
    };
    Some(shape.to_value())
}

pub fn sound(file: &str, place: Vec3) -> SavedEntity {
    Parts::named(stem(file))
        .at(place)
        .with(
            "SoundSource",
            SoundSource {
                file: file.to_owned(),
                ..Default::default()
            },
        )
        .build()
}

pub fn script(file: &str, place: Vec3) -> SavedEntity {
    Parts::named(stem(file))
        .at(place)
        .with("Scripts", Scripts(vec![file.to_owned()]))
        .build()
}

pub fn mesh(file: &str, mesh: &str, place: Vec3) -> SavedEntity {
    mesh_parts(file, mesh, place).build()
}

fn mesh_parts(file: &str, mesh: &str, place: Vec3) -> Parts {
    Parts::named(mesh).at(place).with(
        "MeshRenderer",
        MeshRenderer {
            file: file.to_owned(),
            mesh: mesh.to_owned(),
        },
    )
}

pub fn group(name: &str, mut parts: SavedScene) -> SavedScene {
    let roots: Vec<u64> = parts
        .iter()
        .filter(|(_, entity)| !entity.contains_key("Parent"))
        .map(|(&id, _)| id)
        .collect();
    if roots.len() == 1 {
        return parts;
    }
    let id = parts.keys().next_back().map_or(1, |last| last + 1);
    for root in roots {
        if let Some(entity) = parts.get_mut(&root) {
            entity.insert("Parent", Value::Entity(Entity::from_bits(id)));
        }
    }
    parts.insert(id, Parts::named(name).at(Vec3::ZERO).build());
    parts
}

pub fn stem(file: &str) -> &str {
    let name = file.rsplit('/').next().unwrap_or(file);
    name.split('.').next().unwrap_or(name)
}
