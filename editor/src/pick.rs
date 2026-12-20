use std::{cell::RefCell, collections::HashMap, sync::Arc};

use glam::{Affine3A, Vec3};
use narcoleptic_assets::{Assets, Model};
use narcoleptic_ecs::{Entity, World};
use narcoleptic_scene::{GlobalTransform, MeshRenderer};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl Ray {
    pub fn at(&self, distance: f32) -> Vec3 {
        self.origin + self.direction * distance
    }

    fn inside(&self, place: &Affine3A) -> Self {
        let inverse = place.inverse();
        Self {
            origin: inverse.transform_point3(self.origin),
            direction: inverse.transform_vector3(self.direction),
        }
    }

    fn enters(&self, (min, max): (Vec3, Vec3)) -> bool {
        let inverse = self.direction.recip();
        let (a, b) = ((min - self.origin) * inverse, (max - self.origin) * inverse);
        let near = a.min(b).max_element();
        let far = a.max(b).min_element();
        far >= near.max(0.0)
    }

    fn triangle(&self, [a, b, c]: [Vec3; 3]) -> Option<f32> {
        let (ab, ac) = (b - a, c - a);
        let p = self.direction.cross(ac);
        let determinant = ab.dot(p);
        if determinant == 0.0 {
            return None;
        }
        let from_a = self.origin - a;
        let u = from_a.dot(p) / determinant;
        let q = from_a.cross(ab);
        let v = self.direction.dot(q) / determinant;
        let distance = ac.dot(q) / determinant;
        (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && distance > 0.0).then_some(distance)
    }

    pub fn plane(&self, point: Vec3, normal: Vec3) -> Option<Vec3> {
        let steepness = self.direction.dot(normal);
        let distance = (point - self.origin).dot(normal) / steepness;
        (distance.is_finite() && distance > 0.0).then(|| self.at(distance))
    }
}

#[derive(Clone)]
struct Known {
    model: Arc<Model>,
    mesh: usize,
    bounds: (Vec3, Vec3),
}

#[derive(Default)]
pub struct Meshes {
    known: RefCell<HashMap<(String, String), Option<Known>>>,
}

impl Meshes {
    fn find(&self, assets: &Assets, file: &str, mesh: &str) -> Option<Known> {
        let key = (file.to_owned(), mesh.to_owned());
        if let Some(known) = self.known.borrow().get(&key) {
            return known.clone();
        }
        let find = || {
            let model = assets.model(file)?;
            let index = model.meshes.iter().position(|other| other.name == mesh)?;
            let parts = &model.meshes[index].parts;
            let bounds = parts
                .iter()
                .flat_map(|part| &part.vertices)
                .map(|vertex| (vertex.position, vertex.position))
                .reduce(|(min, max), (a, b)| (min.min(a), max.max(b)))?;
            Some(Known {
                model,
                mesh: index,
                bounds,
            })
        };
        let found = if file.is_empty() { None } else { find() };
        self.known.borrow_mut().insert(key, found.clone());
        found
    }

    pub fn bounds(&self, assets: &Assets, file: &str, mesh: &str) -> Option<(Vec3, Vec3)> {
        self.find(assets, file, mesh).map(|known| known.bounds)
    }

    pub fn bounds_of(
        &self,
        assets: &Assets,
        world: &World,
        entity: Entity,
    ) -> Option<(Vec3, Vec3)> {
        let renderer = world.get::<MeshRenderer>(entity)?;
        self.bounds(assets, &renderer.file, &renderer.mesh)
    }

    pub fn pick(&self, assets: &Assets, world: &World, ray: &Ray) -> Option<(Entity, f32)> {
        let mut nearest: Option<(Entity, f32)> = None;
        world.each::<(&MeshRenderer, &GlobalTransform)>(|entity, (renderer, place)| {
            let Some(known) = self.find(assets, &renderer.file, &renderer.mesh) else {
                return;
            };
            if place.current.matrix3.determinant() == 0.0 {
                return;
            }
            let ray = ray.inside(&place.current);
            if !ray.enters(known.bounds) {
                return;
            }
            for part in &known.model.meshes[known.mesh].parts {
                for corners in part.indices.as_chunks::<3>().0 {
                    let corners = corners.map(|i| part.vertices[i as usize].position);
                    if let Some(distance) = ray.triangle(corners)
                        && nearest.is_none_or(|(_, other)| distance < other)
                    {
                        nearest = Some((entity, distance));
                    }
                }
            }
        });
        nearest
    }
}

pub fn corners((min, max): (Vec3, Vec3)) -> [Vec3; 8] {
    std::array::from_fn(|i| {
        Vec3::new(
            if i & 1 == 0 { min.x } else { max.x },
            if i & 2 == 0 { min.y } else { max.y },
            if i & 4 == 0 { min.z } else { max.z },
        )
    })
}
