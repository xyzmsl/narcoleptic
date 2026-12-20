use std::collections::BTreeMap;

use glam::{Affine3A, Quat, Vec3};
use narcoleptic_ecs::{Component, Entity, Reflect, Registry};

#[derive(Debug, Clone, Default, PartialEq, Component)]
pub struct Name(pub String);

impl Name {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Component)]
pub struct Transform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Transform {
    pub fn from_translation(translation: Vec3) -> Self {
        Self {
            translation,
            ..Default::default()
        }
    }

    pub fn to_affine(&self) -> Affine3A {
        Affine3A::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Component)]
pub struct Parent(pub Entity);

#[derive(Debug, Clone, Default, PartialEq, Component)]
pub struct MeshRenderer {
    pub file: String,
    pub mesh: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Component)]
pub struct Sun {
    pub color: Vec3,
    pub lux: f32,
}

impl Default for Sun {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            lux: 3.0 * 683.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Component)]
pub struct PointLight {
    pub color: Vec3,
    pub candela: f32,
    pub range: f32,
}

impl Default for PointLight {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            candela: 5000.0,
            range: 30.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Component)]
pub struct Camera {
    pub fov_y: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self { fov_y: 0.9 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Component)]
pub struct PlayerCamera {
    pub view: CameraView,
    pub distance: f32,
    pub offset: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y: f32,
    pub crosshair: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Reflect)]
pub enum CameraView {
    FirstPerson,
    #[default]
    ThirdPerson,
    TopDown,
    Side,
}

impl Default for PlayerCamera {
    fn default() -> Self {
        Self {
            view: CameraView::ThirdPerson,
            distance: 3.5,
            offset: Vec3::new(0.5, 0.1, 0.0),
            yaw: 0.0,
            pitch: -60.0,
            fov_y: 0.9,
            crosshair: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Component)]
pub struct Environment {
    pub zenith: Vec3,
    pub horizon: Vec3,
    pub ground: Vec3,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            zenith: Vec3::new(60.0, 150.0, 340.0),
            horizon: Vec3::new(310.0, 400.0, 490.0),
            ground: Vec3::new(110.0, 95.0, 80.0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Component)]
pub struct SoundSource {
    pub file: String,
    pub volume: f32,
    pub looping: bool,
    pub playing: bool,
    pub range: f32,
}

impl Default for SoundSource {
    fn default() -> Self {
        Self {
            file: String::new(),
            volume: 1.0,
            looping: true,
            playing: true,
            range: 20.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Component)]
pub struct Music {
    pub file: String,
    pub volume: f32,
}

impl Default for Music {
    fn default() -> Self {
        Self {
            file: String::new(),
            volume: 1.0,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Component)]
pub struct Scripts(pub Vec<String>);

#[derive(Debug, Clone, Default, PartialEq, Component)]
pub struct Data(pub BTreeMap<String, Datum>);

#[derive(Debug, Clone, PartialEq, Reflect)]
pub enum Datum {
    Bool(bool),
    Number(f64),
    Text(String),
    Vector(Vec3),
    Entity(Entity),
}

impl Default for Datum {
    fn default() -> Self {
        Self::Bool(false)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Component)]
pub struct Usable(pub String);

#[derive(Debug, Clone, Copy, Default, PartialEq, Component)]
pub struct LooksAt(pub Entity);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hidden;

impl Component for Hidden {}

pub fn register_components(registry: &mut Registry) {
    registry.register::<Name>();
    registry.register::<Transform>();
    registry.register::<Parent>();
    registry.register::<MeshRenderer>();
    registry.register::<Sun>();
    registry.register::<PointLight>();
    registry.register::<Camera>();
    registry.register::<PlayerCamera>();
    registry.register::<Environment>();
    registry.register::<SoundSource>();
    registry.register::<Music>();
    registry.register::<Scripts>();
    registry.register::<Data>();
    registry.register::<Usable>();
    registry.register::<LooksAt>();
}
