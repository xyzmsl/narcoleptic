extern crate self as narcoleptic_ecs;

mod codec;
mod entity;
mod query;
mod reflect;
mod registry;
mod storage;
mod world;

pub use codec::{ShapedChanges, ShapedSeed, ShapedValue};
pub use entity::Entity;
pub use narcoleptic_macros::{Component, Reflect};
pub use query::{Query, Without};
pub use reflect::{Field, Reflect, ReflectError, Shape, Value, Variant};
pub use registry::{ComponentInfo, Registry};
pub use world::{Bundle, World};

pub trait Component: Send + 'static {}
