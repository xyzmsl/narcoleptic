use std::{any::type_name, collections::BTreeMap};

use crate::{Component, Entity, Reflect, ReflectError, Shape, Value, World};

#[derive(Clone, Copy)]
pub struct ComponentInfo {
    pub name: &'static str,
    pub shape: &'static Shape,
    default: fn() -> Value,
    complete: fn(Value) -> Result<Value, ReflectError>,
    get: fn(&World, Entity) -> Option<Value>,
    insert: fn(&mut World, Entity, Value) -> Result<(), ReflectError>,
    patch: fn(&World, Entity, Value) -> Result<bool, ReflectError>,
    remove: fn(&mut World, Entity) -> bool,
    has: fn(&World, Entity) -> bool,
    changed: fn(&World, u64) -> Vec<Entity>,
    count: fn(&World) -> usize,
    replicated: bool,
}

impl ComponentInfo {
    pub fn default_value(&self) -> Value {
        (self.default)()
    }

    pub fn complete(&self, value: Value) -> Result<Value, ReflectError> {
        (self.complete)(value).map_err(|error| error.inside(self.name))
    }

    pub fn get(&self, world: &World, entity: Entity) -> Option<Value> {
        (self.get)(world, entity)
    }

    pub fn insert(
        &self,
        world: &mut World,
        entity: Entity,
        value: Value,
    ) -> Result<(), ReflectError> {
        (self.insert)(world, entity, value).map_err(|error| error.inside(self.name))
    }

    pub fn patch(&self, world: &World, entity: Entity, value: Value) -> Result<bool, ReflectError> {
        (self.patch)(world, entity, value).map_err(|error| error.inside(self.name))
    }

    pub fn remove(&self, world: &mut World, entity: Entity) -> bool {
        (self.remove)(world, entity)
    }

    pub fn has(&self, world: &World, entity: Entity) -> bool {
        (self.has)(world, entity)
    }

    pub fn changed_since(&self, world: &World, time: u64) -> Vec<Entity> {
        (self.changed)(world, time)
    }

    pub fn entities(&self, world: &World) -> Vec<Entity> {
        (self.changed)(world, 0)
    }

    pub fn count(&self, world: &World) -> usize {
        (self.count)(world)
    }

    pub fn is_replicated(&self) -> bool {
        self.replicated
    }

    pub fn server_only(&mut self) {
        self.replicated = false;
    }
}

#[derive(Clone, Default)]
pub struct Registry {
    components: BTreeMap<&'static str, ComponentInfo>,
}

impl Registry {
    pub fn register<T: Component + Reflect>(&mut self) -> &mut ComponentInfo {
        let path = type_name::<T>();
        let name = path.rsplit("::").next().unwrap_or(path);
        let info = ComponentInfo {
            name,
            shape: T::SHAPE,
            default: || T::default().to_value(),
            complete: |value| T::from_value(value).map(|component| component.to_value()),
            get: |world, entity| world.get::<T>(entity).map(|component| component.to_value()),
            insert: |world, entity, value| {
                world.insert(entity, T::from_value(value)?);
                Ok(())
            },
            patch: |world, entity, value| match world.get_mut::<T>(entity) {
                Some(mut component) => component.apply(value).map(|()| true),
                None => Ok(false),
            },
            remove: |world, entity| world.remove::<T>(entity).is_some(),
            has: |world, entity| world.has::<T>(entity),
            changed: |world, time| {
                world
                    .read::<T>()
                    .map_or(Vec::new(), |storage| storage.changed_since(time))
            },
            count: |world| {
                world
                    .read::<T>()
                    .map_or(0, |storage| storage.entities.len())
            },
            replicated: true,
        };
        let previous = self.components.insert(name, info);
        assert!(
            previous.is_none_or(|previous| std::ptr::eq(previous.shape, info.shape)),
            "two components are called {name}"
        );
        self.components
            .get_mut(name)
            .expect("the component was just added")
    }

    pub fn get(&self, name: &str) -> Option<&ComponentInfo> {
        self.components.get(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &ComponentInfo> {
        self.components.values()
    }
}
