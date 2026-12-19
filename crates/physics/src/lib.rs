mod character;
mod components;
mod math;
mod physics;

pub use character::{Character, CharacterInput, CharacterMotion, Paused};
pub use components::{BodyKind, Capsule, Collider, ColliderShape, RigidBody, Velocity};
pub use physics::{Impact, Physics};

use narcoleptic_ecs::Registry;

pub fn register_components(registry: &mut Registry) {
    registry.register::<RigidBody>();
    registry.register::<Velocity>().server_only();
    registry.register::<Collider>();
    registry.register::<Character>();
    registry.register::<CharacterMotion>();
}
