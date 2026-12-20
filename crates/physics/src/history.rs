use std::collections::{BTreeMap, VecDeque};

use rapier3d::math::Pose;

use narcoleptic_ecs::Entity;

const LONGEST: usize = 40;

#[derive(Default)]
pub struct History {
    moments: VecDeque<(u32, BTreeMap<Entity, Pose>)>,
}

#[derive(Debug, Clone, Default)]
pub struct Past(pub(crate) BTreeMap<Entity, Pose>);

impl History {
    pub(crate) fn add(&mut self, tick: u32, poses: BTreeMap<Entity, Pose>) {
        self.moments.push_back((tick, poses));
        if self.moments.len() > LONGEST {
            self.moments.pop_front();
        }
    }

    pub fn clear(&mut self) {
        self.moments.clear();
    }

    pub fn at(&self, tick: f64) -> Option<Past> {
        let newest = self.moments.back()?;
        if tick >= f64::from(newest.0) {
            return None;
        }
        let after = self
            .moments
            .iter()
            .position(|(at, _)| f64::from(*at) > tick)
            .unwrap_or(0);
        let (end, later) = &self.moments[after];
        let Some((start, earlier)) = after.checked_sub(1).map(|before| &self.moments[before])
        else {
            return Some(Past(later.clone()));
        };
        let t = (tick - f64::from(*start)) / f64::from(end - start);
        let between = later.iter().map(|(&entity, pose)| {
            let pose = earlier
                .get(&entity)
                .map_or(*pose, |before| before.lerp(pose, t as f32));
            (entity, pose)
        });
        Some(Past(between.collect()))
    }
}
