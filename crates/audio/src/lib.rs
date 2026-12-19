mod audio;
mod components;

pub use audio::{Audio, Bus};
pub use components::{Music, SoundSource};

use narcoleptic_ecs::Registry;

pub fn register_components(registry: &mut Registry) {
    registry.register::<Music>();
    registry.register::<SoundSource>();
}
