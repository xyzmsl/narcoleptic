use narcoleptic_ecs::Component;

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
