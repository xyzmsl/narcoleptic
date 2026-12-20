use glam::Vec3;
use narcoleptic_ecs::{ComponentInfo, Registry};
use narcoleptic_physics::CharacterInput;
use serde::{Deserialize, Serialize};

pub const PROTOCOL: u32 = 3;
pub const MAX_DATAGRAM: usize = 1100;
pub const MAX_INPUTS_PER_PACKET: usize = 30;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerInput {
    pub direction: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub run: bool,
    pub jump: bool,
    pub interact: bool,
}

impl PlayerInput {
    pub fn is_valid(&self) -> bool {
        self.direction.is_finite() && self.yaw.is_finite() && self.pitch.is_finite()
    }

    pub fn character(&self) -> CharacterInput {
        CharacterInput {
            direction: self.direction,
            run: self.run,
            jump: self.jump,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rules {
    pub game: u32,
    pub gravity: f32,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            game: 0,
            gravity: 9.81,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub enum ToServer {
    Hello {
        protocol: u32,
        components: u32,
        game: u32,
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub enum ToClient {
    Control { entity: u64 },
    Snapshot(Vec<u8>),
    Event { tick: u32, data: Vec<u8> },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Received {
    pub latest: u32,
    pub before: u64,
}

impl Received {
    pub fn add(&mut self, sequence: u32) {
        if sequence > self.latest {
            let ahead = sequence - self.latest;
            self.before = match ahead {
                1..=63 => self.before << ahead | 1 << (ahead - 1),
                64 => 1 << 63,
                _ => 0,
            };
            self.latest = sequence;
        } else if let back @ 1..=64 = self.latest - sequence {
            self.before |= 1 << (back - 1);
        }
    }

    pub fn contains(&self, sequence: u32) -> bool {
        match self.latest.checked_sub(sequence) {
            Some(0) => sequence > 0,
            Some(back @ 1..=64) => sequence > 0 && self.before & 1 << (back - 1) != 0,
            _ => false,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Inputs {
    pub received: Received,
    pub newest: u32,
    pub inputs: Vec<PlayerInput>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub sequence: u32,
    pub tick: u32,
    pub first: bool,
    pub everything: bool,
    pub input: u32,
    pub newest_input: u32,
}

pub fn replicated(registry: &Registry) -> Vec<ComponentInfo> {
    let components: Vec<_> = registry
        .iter()
        .filter(|info| info.is_replicated())
        .copied()
        .collect();
    assert!(components.len() < 255, "too many kinds of components");
    components
}

pub fn fingerprint(components: &[ComponentInfo]) -> u32 {
    let mut hasher = crc32fast::Hasher::new();
    for info in components {
        hasher.update(format!("{}: {:?};", info.name, info.shape).as_bytes());
    }
    hasher.finalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn received_packets_are_remembered_in_any_order() {
        let mut received = Received::default();
        assert!(!received.contains(0));
        for sequence in [1, 2, 5, 4, 70, 69, 6, 5] {
            received.add(sequence);
        }
        for sequence in 0..80 {
            let expected = [6, 69, 70].contains(&sequence);
            assert_eq!(received.contains(sequence), expected, "{sequence}");
        }
        received.add(134);
        assert!(received.contains(70) && !received.contains(69));
        received.add(1000);
        assert!(received.contains(1000) && !received.contains(134));
    }
}
