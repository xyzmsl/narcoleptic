use std::collections::HashMap;

use narcoleptic_ecs::{Entity, World};
use narcoleptic_scene::update_transforms;

use crate::document::{Document, Id};

#[derive(Default)]
pub struct Stage {
    entities: HashMap<Id, Entity>,
    ids: HashMap<Entity, Id>,
}

impl Stage {
    pub fn entity(&self, id: Id) -> Option<Entity> {
        self.entities.get(&id).copied()
    }

    pub fn id(&self, entity: Entity) -> Option<Id> {
        self.ids.get(&entity).copied()
    }

    pub fn update(&mut self, world: &mut World, document: &mut Document) {
        let changed = document.take_changed();
        if changed.is_empty() {
            return;
        }
        for &id in &changed {
            match (document.contains(id), self.entity(id)) {
                (true, None) => {
                    let entity = world.spawn(());
                    self.entities.insert(id, entity);
                    self.ids.insert(entity, id);
                }
                (false, Some(entity)) => {
                    world.despawn(entity);
                    self.entities.remove(&id);
                    self.ids.remove(&entity);
                }
                _ => {}
            }
        }
        for id in changed {
            let Some(entity) = self.entity(id) else {
                continue;
            };
            for info in document.registry().iter() {
                let Some(value) = document.component(id, info.name) else {
                    info.remove(world, entity);
                    continue;
                };
                let mut value = value.clone();
                value.map_entities(&mut |target| {
                    self.entity(target.to_bits()).unwrap_or(Entity::NONE)
                });
                if let Err(error) = info.insert(world, entity, value) {
                    log::error!("entity {id}: {error}");
                }
            }
        }
        update_transforms(world);
    }
}
