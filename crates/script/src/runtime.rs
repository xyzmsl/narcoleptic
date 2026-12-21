use std::collections::BTreeSet;

use narcoleptic_ecs::Entity;

use crate::{
    problem::Result,
    var::{Call, Var},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Start,
    Tick,
    Frame,
    Touched,
    Left,
    Used,
    Message,
    Joined,
    Leaving,
    Move,
    Removed,
}

impl Event {
    pub const ALL: [Self; 11] = [
        Self::Start,
        Self::Tick,
        Self::Frame,
        Self::Touched,
        Self::Left,
        Self::Used,
        Self::Message,
        Self::Joined,
        Self::Leaving,
        Self::Move,
        Self::Removed,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Tick => "tick",
            Self::Frame => "frame",
            Self::Touched => "touched",
            Self::Left => "left",
            Self::Used => "used",
            Self::Message => "message",
            Self::Joined => "joined",
            Self::Leaving => "leaving",
            Self::Move => "move",
            Self::Removed => "removed",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Events(pub u32);

impl Events {
    pub fn add(&mut self, event: Event) {
        self.0 |= 1 << event as u32;
    }

    pub fn has(self, event: Event) -> bool {
        self.0 & (1 << event as u32) != 0
    }
}

pub trait Runtime {
    fn load(&mut self, file: &str) -> Result<Events>;
    fn create(&mut self, id: u32, file: &str, entity: Entity) -> Result<()>;
    fn renew(&mut self, id: u32, file: &str) -> Result<bool>;
    fn call(&mut self, id: u32, file: &str, event: Event, arguments: Vec<Var>) -> Result<()>;
    fn steer(&mut self, file: &str, character: Entity) -> Result<()>;
    fn answer(&mut self, call: &Call, value: Option<f32>) -> Result<()>;
    fn forget(&mut self, id: u32);
    fn reload(&mut self);
    fn memory(&self) -> usize;

    fn functions(&self) -> usize {
        0
    }

    fn keep_functions(&mut self, _used: &BTreeSet<u32>) {}

    fn clean(&mut self) {}
}
