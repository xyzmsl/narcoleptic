use glam::Vec3;
use narcoleptic_ecs::Entity;
use rapier3d::{
    math::Pose,
    parry::query::{self, ShapeCastOptions},
    pipeline::QueryFilter,
    prelude::{Collider, ColliderHandle, Ray, SharedShape},
};

use crate::{
    History, Past, Physics,
    math::{from_rapier, pose, to_rapier},
    physics::entity_of,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub entity: Entity,
    pub position: Vec3,
    pub normal: Vec3,
    pub distance: f32,
}

pub struct Cast<'a> {
    pub from: Vec3,
    pub direction: Vec3,
    pub distance: f32,
    pub radius: f32,
    pub ignored: &'a dyn Fn(Entity) -> bool,
    pub past: Option<&'a Past>,
}

impl Physics {
    pub fn cast(&self, cast: &Cast) -> Option<Hit> {
        let direction = cast.direction.try_normalize()?;
        let moved = |collider: &Collider| {
            cast.past
                .is_some_and(|past| past.0.contains_key(&self.body_of(collider)))
        };
        let wanted = |_: ColliderHandle, collider: &Collider| {
            !(cast.ignored)(entity_of(collider)) && !moved(collider)
        };
        let filter = QueryFilter::default().exclude_sensors().predicate(&wanted);
        let queries = self.world.query_pipeline_with_filter(filter);
        let ray = Ray::new(to_rapier(cast.from), to_rapier(direction));
        let ball = SharedShape::ball(cast.radius.max(1e-3));
        let start = pose(cast.from, glam::Quat::IDENTITY);
        let options = ShapeCastOptions::with_max_time_of_impact(cast.distance);
        let hit = |collider: &Collider, distance: f32, normal: Vec3| Hit {
            entity: entity_of(collider),
            position: cast.from + direction * distance
                - if cast.radius > 0.0 {
                    normal * cast.radius
                } else {
                    Vec3::ZERO
                },
            normal,
            distance,
        };
        let mut best = if cast.radius > 0.0 {
            queries
                .cast_shape(&start, ray.dir, &*ball, options)
                .map(|(handle, found)| {
                    let normal = from_rapier(found.normal1).normalize_or(-direction);
                    hit(
                        &self.world.colliders[handle],
                        found.time_of_impact,
                        away(normal, direction),
                    )
                })
        } else {
            queries
                .cast_ray_and_get_normal(&ray, cast.distance, true)
                .map(|(handle, found)| {
                    let normal = from_rapier(found.normal).normalize_or(-direction);
                    hit(&self.world.colliders[handle], found.time_of_impact, normal)
                })
        };
        let Some(past) = cast.past else { return best };
        for (collider, place) in self.back_then(past) {
            if (cast.ignored)(entity_of(collider)) {
                continue;
            }
            let furthest = best.map_or(cast.distance, |best| best.distance);
            let sphere = collider.shape().compute_bounding_sphere(&place);
            let middle = from_rapier(sphere.center) - cast.from;
            let along = middle.dot(direction).clamp(0.0, furthest);
            if middle.distance(direction * along) > sphere.radius + cast.radius {
                continue;
            }
            let found = if cast.radius > 0.0 {
                let still = to_rapier(Vec3::ZERO);
                let options = ShapeCastOptions::with_max_time_of_impact(furthest);
                query::cast_shapes(
                    &place,
                    still,
                    collider.shape(),
                    &start,
                    ray.dir,
                    &*ball,
                    options,
                )
                .ok()
                .flatten()
                .map(|found| {
                    let normal = place.rotation * found.normal1;
                    let normal = from_rapier(normal).normalize_or(-direction);
                    (found.time_of_impact, away(normal, direction))
                })
            } else {
                collider
                    .shape()
                    .cast_ray_and_get_normal(&place, &ray, furthest, true)
                    .map(|found| {
                        let normal = from_rapier(found.normal).normalize_or(-direction);
                        (found.time_of_impact, normal)
                    })
            };
            if let Some((distance, normal)) = found {
                best = Some(hit(collider, distance, normal));
            }
        }
        best
    }

    pub fn near(
        &self,
        place: Vec3,
        radius: f32,
        ignored: &dyn Fn(Entity) -> bool,
        past: Option<&Past>,
    ) -> Vec<(Entity, f32)> {
        let moved = |collider: &Collider| {
            past.is_some_and(|past| past.0.contains_key(&self.body_of(collider)))
        };
        let wanted = |_: ColliderHandle, collider: &Collider| {
            !ignored(entity_of(collider)) && !moved(collider)
        };
        let filter = QueryFilter::default().exclude_sensors().predicate(&wanted);
        let queries = self.world.query_pipeline_with_filter(filter);
        let ball = SharedShape::ball(radius.max(1e-3));
        let point = to_rapier(place);
        let distance =
            |collider: &Collider, at: &Pose| collider.shape().distance_to_point(at, point, true);
        let mut found: Vec<(Entity, f32)> = queries
            .intersect_shape(pose(place, glam::Quat::IDENTITY), &*ball)
            .map(|(_, collider)| (entity_of(collider), distance(collider, collider.position())))
            .collect();
        for (collider, at) in past.into_iter().flat_map(|past| self.back_then(past)) {
            let distance = distance(collider, &at);
            if distance <= radius && !ignored(entity_of(collider)) {
                found.push((entity_of(collider), distance));
            }
        }
        found.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        found
    }

    pub fn remember(&self, history: &mut History, tick: u32) {
        let walkers = self.walkers.iter().map(|(&entity, walker)| {
            let pose = *self.world.bodies[walker.body].position();
            (entity, pose)
        });
        let bodies = self.bodies.iter().map(|(&entity, body)| {
            let pose = *self.world.bodies[body.handle].position();
            (entity, pose)
        });
        history.add(tick, walkers.chain(bodies).collect());
    }

    fn back_then<'a>(&'a self, past: &'a Past) -> impl Iterator<Item = (&'a Collider, Pose)> {
        past.0.iter().flat_map(move |(entity, place)| {
            let walker = self.walkers.get(entity).map(|walker| walker.body);
            let handle = walker.or_else(|| Some(self.bodies.get(entity)?.handle));
            let body = handle.and_then(|handle| self.world.bodies.get(handle));
            body.into_iter()
                .flat_map(|body| body.colliders())
                .filter_map(move |&collider| {
                    let collider = self.world.colliders.get(collider)?;
                    let offset = collider.position_wrt_parent().copied();
                    let at = *place * offset.unwrap_or(Pose::IDENTITY);
                    (!collider.is_sensor()).then_some((collider, at))
                })
        })
    }

    fn body_of(&self, collider: &Collider) -> Entity {
        let entity = entity_of(collider);
        let owner = self.colliders.get(&entity).and_then(|found| found.owner);
        owner.unwrap_or(entity)
    }
}

fn away(normal: Vec3, direction: Vec3) -> Vec3 {
    if normal.dot(direction) > 0.0 {
        -normal
    } else {
        normal
    }
}
