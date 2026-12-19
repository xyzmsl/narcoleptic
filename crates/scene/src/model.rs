use narcoleptic_assets::{Light, Model};
use narcoleptic_ecs::{Entity, World};

use crate::{Camera, MeshRenderer, Name, Parent, PointLight, Sun, Transform};

pub fn spawn_model(world: &mut World, file: &str, model: &Model) -> Vec<Entity> {
    let mut entities: Vec<Entity> = Vec::with_capacity(model.nodes.len());
    for node in &model.nodes {
        let transform = Transform {
            translation: node.translation,
            rotation: node.rotation,
            scale: node.scale,
        };
        let entity = world.spawn((Name::new(&node.name), transform));
        if let Some(parent) = node.parent {
            world.insert(entity, Parent(entities[parent]));
        }
        if let Some(mesh) = node.mesh {
            let renderer = MeshRenderer {
                file: file.to_owned(),
                mesh: model.meshes[mesh].name.clone(),
            };
            world.insert(entity, renderer);
        }
        match node.light {
            Some(Light::Sun { color, lux }) => {
                world.insert(entity, Sun { color, lux });
            }
            Some(Light::Point {
                color,
                candela,
                range,
            }) => {
                let light = PointLight {
                    color,
                    candela,
                    range,
                };
                world.insert(entity, light);
            }
            None => {}
        }
        if let Some(fov_y) = node.camera_fov_y {
            world.insert(entity, Camera { fov_y });
        }
        entities.push(entity);
    }
    entities
}
