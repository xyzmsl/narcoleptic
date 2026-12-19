use std::{
    any::{Any, TypeId, type_name},
    cell::{Ref, RefCell, RefMut},
    collections::HashMap,
};

use crate::{
    Component, Entity, Query,
    entity::Entities,
    storage::{AnyStorage, Storage},
};

#[derive(Default)]
pub struct World {
    entities: Entities,
    storages: HashMap<TypeId, Box<dyn AnyStorage>>,
    time: u64,
}

impl World {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn change_time(&self) -> u64 {
        self.time
    }

    pub fn advance_change_time(&mut self) -> u64 {
        self.time += 1;
        self.time
    }

    pub fn spawn(&mut self, components: impl Bundle) -> Entity {
        let entity = self.entities.create();
        components.insert_into(self, entity);
        entity
    }

    pub fn despawn(&mut self, entity: Entity) -> bool {
        let existed = self.entities.destroy(entity);
        if existed {
            for storage in self.storages.values_mut() {
                storage.remove_entity(entity);
            }
        }
        existed
    }

    pub fn contains(&self, entity: Entity) -> bool {
        self.entities.contains(entity)
    }

    pub fn len(&self) -> usize {
        self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn entities(&self) -> impl Iterator<Item = Entity> {
        self.entities.iter()
    }

    pub fn insert<T: Component>(&mut self, entity: Entity, component: T) -> Option<T> {
        if !self.contains(entity) {
            return None;
        }
        let storage: &mut dyn Any = self
            .storages
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(RefCell::new(Storage::<T>::default())))
            .as_mut();
        let storage = downcast_mut::<T>(storage);
        storage.now = self.time;
        storage.insert(entity, component)
    }

    pub fn remove<T: Component>(&mut self, entity: Entity) -> Option<T> {
        let storage: &mut dyn Any = self.storages.get_mut(&TypeId::of::<T>())?.as_mut();
        downcast_mut::<T>(storage).remove(entity)
    }

    pub fn has<T: Component>(&self, entity: Entity) -> bool {
        self.get::<T>(entity).is_some()
    }

    pub fn get<T: Component>(&self, entity: Entity) -> Option<Ref<'_, T>> {
        Ref::filter_map(self.read()?, |storage| storage.get(entity)).ok()
    }

    pub fn get_mut<T: Component>(&self, entity: Entity) -> Option<RefMut<'_, T>> {
        RefMut::filter_map(self.write()?, |storage| storage.get_mut(entity)).ok()
    }

    pub fn each<Q: Query>(&self, mut f: impl FnMut(Entity, Q::Item<'_>)) {
        let mut guard = Q::lock(self);
        let candidates = match Q::candidates(&guard) {
            Some(entities) => entities.to_vec(),
            None => self.entities().collect(),
        };
        for entity in candidates {
            if let Some(item) = Q::fetch(&mut guard, entity) {
                f(entity, item);
            }
        }
    }

    pub(crate) fn read<T: Component>(&self) -> Option<Ref<'_, Storage<T>>> {
        Some(self.cell::<T>()?.try_borrow().unwrap_or_else(|_| {
            panic!("{} is read while it is being changed", type_name::<T>());
        }))
    }

    pub(crate) fn write<T: Component>(&self) -> Option<RefMut<'_, Storage<T>>> {
        let mut storage = self.cell::<T>()?.try_borrow_mut().unwrap_or_else(|_| {
            panic!("{} is changed while it is in use", type_name::<T>());
        });
        storage.now = self.time;
        Some(storage)
    }

    fn cell<T: Component>(&self) -> Option<&RefCell<Storage<T>>> {
        let storage: &dyn Any = self.storages.get(&TypeId::of::<T>())?.as_ref();
        storage.downcast_ref()
    }
}

fn downcast_mut<T: Component>(storage: &mut dyn Any) -> &mut Storage<T> {
    let cell: &mut RefCell<Storage<T>> = storage
        .downcast_mut()
        .expect("storages are keyed by their component type");
    cell.get_mut()
}

pub trait Bundle {
    fn insert_into(self, world: &mut World, entity: Entity);
}

macro_rules! bundle {
    ($($name:ident)*) => {
        impl<$($name: Component),*> Bundle for ($($name,)*) {
            #[allow(non_snake_case, unused_variables)]
            fn insert_into(self, world: &mut World, entity: Entity) {
                let ($($name,)*) = self;
                $(world.insert(entity, $name);)*
            }
        }
    };
}

bundle!();
bundle!(A);
bundle!(A B);
bundle!(A B C);
bundle!(A B C D);
bundle!(A B C D E);
bundle!(A B C D E F);
bundle!(A B C D E F G);
bundle!(A B C D E F G H);
