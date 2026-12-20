mod character;
mod components;
mod history;
mod input;
mod math;
mod physics;
mod queries;

pub use character::{
    Body, BuiltIn, Character, CharacterInput, CharacterMotion, CharacterState, Facing, Movement,
    Paused,
};
pub use components::{BodyKind, Capsule, Collider, ColliderShape, RigidBody, Velocity};
pub use history::{History, Past};
pub use input::{
    Actions, MOST_BUTTONS, MOST_STICKS, PlayerInput, PlayerIntent, SEEN_STEPS, aim, angles,
};
pub use physics::{Contacts, Impact, Physics, Touch, own_intent};
pub use queries::{Cast, Hit};

use narcoleptic_ecs::Registry;

pub fn register_components(registry: &mut Registry) {
    registry.register::<RigidBody>();
    registry.register::<Velocity>().server_only();
    registry.register::<Collider>();
    registry.register::<Character>();
    registry.register::<CharacterMotion>();
    registry.register::<CharacterState>();
    registry.register::<CharacterInput>().server_only();
}
