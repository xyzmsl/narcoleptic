use glam::Vec3;
use narcoleptic_ecs::{Component, Reflect};

#[derive(Debug, Clone, PartialEq, Component)]
pub struct RigidBody {
    pub kind: BodyKind,
    pub gravity_scale: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub fast: bool,
}

impl Default for RigidBody {
    fn default() -> Self {
        Self {
            kind: BodyKind::Dynamic,
            gravity_scale: 1.0,
            linear_damping: 0.0,
            angular_damping: 0.1,
            fast: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Reflect)]
pub enum BodyKind {
    #[default]
    Dynamic,
    Kinematic,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Component)]
pub struct Velocity {
    pub linear: Vec3,
    pub angular: Vec3,
}

#[derive(Debug, Clone, PartialEq, Component)]
pub struct Collider {
    pub shape: ColliderShape,
    pub offset: Vec3,
    pub friction: f32,
    pub restitution: f32,
    pub density: f32,
    pub sensor: bool,
}

impl Default for Collider {
    fn default() -> Self {
        Self {
            shape: ColliderShape::default(),
            offset: Vec3::ZERO,
            friction: 0.6,
            restitution: 0.1,
            density: 200.0,
            sensor: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub enum ColliderShape {
    Box(Vec3),
    Sphere(f32),
    Capsule(Capsule),
    Hull,
    Mesh,
}

impl Default for ColliderShape {
    fn default() -> Self {
        Self::Box(Vec3::ONE)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub struct Capsule {
    pub radius: f32,
    pub height: f32,
}

impl Default for Capsule {
    fn default() -> Self {
        Self {
            radius: 0.5,
            height: 2.0,
        }
    }
}
