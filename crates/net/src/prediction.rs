use std::collections::VecDeque;

use glam::Vec3;
use narcoleptic_assets::Assets;
use narcoleptic_ecs::{Entity, World};
use narcoleptic_physics::{CharacterMotion, Physics};

use crate::PlayerInput;

const MOST_WAITING: usize = 120;
const TELEPORT: f32 = 2.0;
const FADE: f32 = 0.85;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Body {
    pub feet: Vec3,
    pub motion: CharacterMotion,
}

pub struct Prediction {
    physics: Physics,
    inputs: VecDeque<(u32, PlayerInput)>,
    newest: u32,
    base: Option<Body>,
    stale: bool,
    last: Option<Body>,
    offset: Vec3,
    pub correction: f32,
}

impl Prediction {
    pub fn new(gravity: f32) -> Self {
        let mut physics = Physics::follower();
        physics.set_gravity(gravity);
        Self {
            physics,
            inputs: VecDeque::new(),
            newest: 0,
            base: None,
            stale: true,
            last: None,
            offset: Vec3::ZERO,
            correction: 0.0,
        }
    }

    pub fn add(&mut self, input: PlayerInput) {
        if self.inputs.len() < MOST_WAITING {
            self.newest += 1;
            self.inputs.push_back((self.newest, input));
        }
    }

    pub fn newest(&self) -> u32 {
        self.newest
    }

    pub fn waiting(&self) -> usize {
        self.inputs.len()
    }

    pub fn latest(&self, most: usize) -> impl Iterator<Item = PlayerInput> {
        let skip = self.inputs.len().saturating_sub(most);
        self.inputs.iter().skip(skip).map(|(_, input)| *input)
    }

    pub fn answered(&mut self, input: u32, body: Option<Body>) {
        self.inputs.retain(|(sequence, _)| *sequence > input);
        self.base = body;
        self.stale = true;
    }

    pub fn forget(&mut self) {
        self.base = None;
        self.last = None;
        self.offset = Vec3::ZERO;
    }

    pub fn run(
        &mut self,
        world: &mut World,
        assets: &Assets,
        player: Entity,
        dt: f32,
    ) -> Option<Body> {
        let mut body = self.base?;
        if self.stale {
            self.stale = false;
            self.physics.follow(world, assets);
        }
        for (i, (_, input)) in self.inputs.iter().enumerate() {
            if i + 1 == self.inputs.len()
                && let Some(last) = self.last
            {
                let wrong = last.feet - body.feet;
                self.correction = wrong.length();
                self.offset += wrong;
            }
            self.physics.walk(
                player,
                &mut body.feet,
                &mut body.motion,
                &input.character(),
                dt,
            );
        }
        if self.offset.length() > TELEPORT {
            self.offset = Vec3::ZERO;
        }
        self.offset *= FADE;
        self.last = Some(body);
        Some(Body {
            feet: body.feet + self.offset,
            ..body
        })
    }
}
