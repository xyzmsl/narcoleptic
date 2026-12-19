use std::{any::Any, cell::RefCell};

use crate::{Component, Entity};

const EMPTY: u32 = u32::MAX;

pub struct Storage<T> {
    positions: Vec<u32>,
    pub entities: Vec<Entity>,
    values: Vec<T>,
    changed: Vec<u64>,
    pub now: u64,
}

impl<T> Default for Storage<T> {
    fn default() -> Self {
        Self {
            positions: Vec::new(),
            entities: Vec::new(),
            values: Vec::new(),
            changed: Vec::new(),
            now: 0,
        }
    }
}

impl<T> Storage<T> {
    fn position(&self, entity: Entity) -> Option<usize> {
        let position = *self.positions.get(entity.index as usize)? as usize;
        (self.entities.get(position) == Some(&entity)).then_some(position)
    }

    pub fn get(&self, entity: Entity) -> Option<&T> {
        self.position(entity).map(|position| &self.values[position])
    }

    pub fn get_mut(&mut self, entity: Entity) -> Option<&mut T> {
        let position = self.position(entity)?;
        self.changed[position] = self.now;
        Some(&mut self.values[position])
    }

    pub fn changed_since(&self, time: u64) -> Vec<Entity> {
        self.entities
            .iter()
            .zip(&self.changed)
            .filter(|(_, changed)| **changed >= time)
            .map(|(entity, _)| *entity)
            .collect()
    }

    pub fn insert(&mut self, entity: Entity, value: T) -> Option<T> {
        if let Some(old) = self.get_mut(entity) {
            return Some(std::mem::replace(old, value));
        }
        let index = entity.index as usize;
        if self.positions.len() <= index {
            self.positions.resize(index + 1, EMPTY);
        }
        self.positions[index] = self.entities.len() as u32;
        self.entities.push(entity);
        self.values.push(value);
        self.changed.push(self.now);
        None
    }

    pub fn remove(&mut self, entity: Entity) -> Option<T> {
        let position = self.position(entity)?;
        self.positions[entity.index as usize] = EMPTY;
        self.entities.swap_remove(position);
        self.changed.swap_remove(position);
        if let Some(moved) = self.entities.get(position) {
            self.positions[moved.index as usize] = position as u32;
        }
        Some(self.values.swap_remove(position))
    }
}

pub trait AnyStorage: Any + Send {
    fn remove_entity(&mut self, entity: Entity);
}

impl<T: Component> AnyStorage for RefCell<Storage<T>> {
    fn remove_entity(&mut self, entity: Entity) {
        self.get_mut().remove(entity);
    }
}
