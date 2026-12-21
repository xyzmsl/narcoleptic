use glam::{Affine3A, Mat3A};
use narcoleptic_ecs::{Component, Entity, Without, World};

use crate::{Parent, Transform};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlobalTransform {
    pub previous: Affine3A,
    pub current: Affine3A,
    pub shift: Option<Affine3A>,
}

impl Component for GlobalTransform {}

impl GlobalTransform {
    pub fn at(&self, alpha: f32) -> Affine3A {
        let place = self.between(alpha);
        self.shift.map_or(place, |shift| shift * place)
    }

    pub fn between(&self, alpha: f32) -> Affine3A {
        if alpha >= 1.0 || self.previous == self.current {
            return self.current;
        }
        let (a, b) = (&self.previous, &self.current);
        let [x, y, z] = [
            (a.matrix3.x_axis, b.matrix3.x_axis),
            (a.matrix3.y_axis, b.matrix3.y_axis),
            (a.matrix3.z_axis, b.matrix3.z_axis),
        ]
        .map(|(a, b)| a.lerp(b, alpha));
        Affine3A {
            matrix3: Mat3A::from_cols(x, y, z),
            translation: a.translation.lerp(b.translation, alpha),
        }
    }
}

struct Node {
    entity: Entity,
    parent: Option<Entity>,
    transform: Affine3A,
    progress: Progress,
}

#[derive(Clone, Copy, PartialEq)]
enum Progress {
    Waiting,
    Started,
    Done,
}

pub fn update_transforms(world: &mut World) {
    let mut nodes = Vec::new();
    let mut positions: Vec<Option<usize>> = Vec::new();
    world.each::<(&Transform, Option<&Parent>)>(|entity, (transform, parent)| {
        if positions.len() <= entity.index() {
            positions.resize(entity.index() + 1, None);
        }
        positions[entity.index()] = Some(nodes.len());
        nodes.push(Node {
            entity,
            parent: parent.map(|parent| parent.0),
            transform: transform.to_affine(),
            progress: Progress::Waiting,
        });
    });

    let mut chain = Vec::new();
    for start in 0..nodes.len() {
        let mut next = Some(start);
        while let Some(i) = next {
            match nodes[i].progress {
                Progress::Done => break,
                Progress::Started => {
                    log::error!("{:?} is its own ancestor", nodes[i].entity);
                    break;
                }
                Progress::Waiting => {}
            }
            nodes[i].progress = Progress::Started;
            chain.push(i);
            next = nodes[i].parent.and_then(|parent| {
                let position = (*positions.get(parent.index())?)?;
                (nodes[position].entity == parent).then_some(position)
            });
        }
        let mut above = match next {
            Some(i) if nodes[i].progress == Progress::Done => nodes[i].transform,
            _ => Affine3A::IDENTITY,
        };
        while let Some(i) = chain.pop() {
            above *= nodes[i].transform;
            nodes[i].transform = above;
            nodes[i].progress = Progress::Done;
        }
    }

    for node in &nodes {
        let current = node.transform;
        if let Some(mut global) = world.get_mut::<GlobalTransform>(node.entity) {
            global.previous = global.current;
            global.current = current;
            global.shift = None;
            continue;
        }
        let global = GlobalTransform {
            previous: current,
            current,
            shift: None,
        };
        world.insert(node.entity, global);
    }
    let mut stale = Vec::new();
    world.each::<(&GlobalTransform, Without<Transform>)>(|entity, _| stale.push(entity));
    for entity in stale {
        world.remove::<GlobalTransform>(entity);
    }
}

pub fn world_transform(world: &World, entity: Entity) -> Affine3A {
    const DEEPEST: usize = 256;
    let mut result = Affine3A::IDENTITY;
    let mut next = Some(entity);
    for _ in 0..DEEPEST {
        let Some(current) = next else { break };
        let Some(transform) = world.get::<Transform>(current) else {
            break;
        };
        result = transform.to_affine() * result;
        next = world.get::<Parent>(current).map(|parent| parent.0);
    }
    result
}

pub fn children(world: &World, entity: Entity) -> Vec<Entity> {
    let mut children = Vec::new();
    world.each::<&Parent>(|child, parent| {
        if parent.0 == entity {
            children.push(child);
        }
    });
    children
}

pub fn despawn_tree(world: &mut World, entity: Entity) {
    let mut pending = vec![entity];
    while let Some(entity) = pending.pop() {
        let below = children(world, entity);
        if world.despawn(entity) {
            pending.extend(below);
        }
    }
}
