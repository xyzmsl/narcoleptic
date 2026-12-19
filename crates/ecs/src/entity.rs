use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Entity {
    pub(crate) index: u32,
    pub(crate) generation: u32,
}

impl Entity {
    pub const NONE: Self = Self {
        index: u32::MAX,
        generation: 0,
    };

    pub fn index(self) -> usize {
        self.index as usize
    }

    pub fn to_bits(self) -> u64 {
        u64::from(self.generation) << 32 | u64::from(self.index)
    }

    pub fn from_bits(bits: u64) -> Self {
        Self {
            index: bits as u32,
            generation: (bits >> 32) as u32,
        }
    }
}

impl Default for Entity {
    fn default() -> Self {
        Self::NONE
    }
}

impl fmt::Debug for Entity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if *self == Self::NONE {
            f.write_str("no entity")
        } else {
            write!(f, "entity {}v{}", self.index, self.generation)
        }
    }
}

#[derive(Default)]
pub(crate) struct Entities {
    slots: Vec<(u32, bool)>,
    free: Vec<u32>,
}

impl Entities {
    pub fn create(&mut self) -> Entity {
        let index = self.free.pop().unwrap_or_else(|| {
            self.slots.push((0, false));
            self.slots.len() as u32 - 1
        });
        let slot = &mut self.slots[index as usize];
        slot.1 = true;
        Entity {
            index,
            generation: slot.0,
        }
    }

    pub fn destroy(&mut self, entity: Entity) -> bool {
        if !self.contains(entity) {
            return false;
        }
        let slot = &mut self.slots[entity.index as usize];
        *slot = (slot.0.wrapping_add(1), false);
        self.free.push(entity.index);
        true
    }

    pub fn contains(&self, entity: Entity) -> bool {
        self.slots.get(entity.index as usize) == Some(&(entity.generation, true))
    }

    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = Entity> {
        (0..)
            .zip(&self.slots)
            .filter(|(_, (_, used))| *used)
            .map(|(index, &(generation, _))| Entity { index, generation })
    }
}
