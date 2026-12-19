use narcoleptic_ecs::Entity;

pub struct Table<T>(Vec<Option<(Entity, T)>>);

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T> Table<T> {
    pub fn get(&self, entity: Entity) -> Option<&T> {
        match self.0.get(entity.index()) {
            Some(Some((found, value))) if *found == entity => Some(value),
            _ => None,
        }
    }

    pub fn get_mut(&mut self, entity: Entity) -> Option<&mut T> {
        match self.0.get_mut(entity.index()) {
            Some(Some((found, value))) if *found == entity => Some(value),
            _ => None,
        }
    }

    pub fn get_or_default(&mut self, entity: Entity) -> &mut T
    where
        T: Default,
    {
        if self.0.len() <= entity.index() {
            self.0.resize_with(entity.index() + 1, || None);
        }
        let slot = &mut self.0[entity.index()];
        if slot.as_ref().is_some_and(|(found, _)| *found != entity) {
            *slot = None;
        }
        &mut slot.get_or_insert_with(|| (entity, T::default())).1
    }

    pub fn remove(&mut self, entity: Entity) -> Option<T> {
        self.get(entity)?;
        self.0[entity.index()].take().map(|(_, value)| value)
    }

    pub fn iter(&self) -> impl Iterator<Item = (Entity, &T)> {
        self.0
            .iter()
            .flatten()
            .map(|(entity, value)| (*entity, value))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (Entity, &mut T)> {
        self.0
            .iter_mut()
            .flatten()
            .map(|(entity, value)| (*entity, value))
    }
}
