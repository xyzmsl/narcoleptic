use std::collections::{BTreeMap, HashMap, VecDeque};

use anyhow::Result;
use narcoleptic_ecs::{ComponentInfo, Value, World};
use narcoleptic_scene::Transform;

use crate::snapshot::{Change, Links};

const WINDOW: usize = 120;
const LONGEST_DELAY: i64 = 30;
const FASTEST: f32 = 3.0;

#[derive(Default)]
pub struct Shown {
    pub links: Links,
    queue: BTreeMap<u32, Vec<Queued>>,
    events: BTreeMap<u32, Vec<Vec<u8>>>,
    paths: HashMap<u64, VecDeque<(u32, Transform)>>,
    staleness: VecDeque<i64>,
    local: i64,
    tick: Option<f64>,
}

struct Queued {
    entity: u64,
    change: Change,
    place: Option<Transform>,
}

impl Shown {
    pub fn queue(&mut self, tick: u32, entity: u64, change: Change, place: Option<Transform>) {
        self.queue.entry(tick).or_default().push(Queued {
            entity,
            change,
            place,
        });
    }

    pub fn queue_event(&mut self, tick: u32, data: Vec<u8>) {
        self.events.entry(tick).or_default().push(data);
    }

    pub fn moved(&mut self, entity: u64, before: (u32, Option<Transform>), now: (u32, Transform)) {
        let path = self.paths.entry(entity).or_default();
        let last = path.back().copied();
        if let Some(place) = last.map(|(_, place)| place).or(before.1) {
            let far = place.translation.distance(now.1.translation);
            let since = last.map_or(before.0, |(tick, _)| tick.max(before.0));
            let ticks = now.0.saturating_sub(since).max(1);
            let held = if far > FASTEST * ticks as f32 {
                now.0 - 1
            } else {
                before.0
            };
            if held < now.0 && last.is_none_or(|(tick, _)| tick < held) {
                path.push_back((held, place));
            }
        }
        path.push_back(now);
    }

    pub fn tick(&self) -> f64 {
        self.tick.unwrap_or(0.0)
    }

    pub fn delay(&self) -> i64 {
        let longest = self.staleness.iter().copied().max().unwrap_or(0);
        let shortest = self.staleness.iter().copied().min().unwrap_or(0);
        longest - shortest
    }

    pub fn advance(
        &mut self,
        world: &mut World,
        components: &[ComponentInfo],
        newest: u32,
        own: Option<u64>,
    ) -> Result<Vec<Vec<u8>>> {
        let newest = i64::from(newest);
        if self.tick.is_none() {
            self.local = newest;
        } else {
            self.local += 1;
        }
        let stale = self.local - newest;
        self.staleness.push_back(stale);
        if self.staleness.len() > WINDOW {
            self.staleness.pop_front();
        }
        let longest = self.staleness.iter().copied().max().unwrap_or(0);
        let shortest = self.staleness.iter().copied().min().unwrap_or(0);
        let target = (self.local - longest.min(shortest + LONGEST_DELAY)) as f64;
        let tick = match self.tick {
            Some(tick) if (target - tick).abs() < 60.0 => {
                tick + 1.0 + ((target - tick - 1.0) * 0.05).clamp(-0.1, 0.1)
            }
            _ => target,
        };
        let tick = tick.min(newest as f64);
        self.tick = Some(tick);

        while let Some(first) = self.queue.first_entry()
            && f64::from(*first.key()) <= tick + 1e-6
        {
            for queued in first.remove() {
                self.apply(world, components, queued)?;
            }
        }
        self.follow_paths(world, tick, own);
        let mut events = Vec::new();
        while let Some(first) = self.events.first_entry()
            && f64::from(*first.key()) <= tick + 1e-6
        {
            events.extend(first.remove());
        }
        Ok(events)
    }

    fn apply(
        &mut self,
        world: &mut World,
        components: &[ComponentInfo],
        queued: Queued,
    ) -> Result<()> {
        let changes: Vec<(u8, Option<Value>)> = match queued.change {
            Change::Gone => {
                self.links.despawn(world, queued.entity);
                self.paths.remove(&queued.entity);
                return Ok(());
            }
            Change::Components(changes) => changes,
        };
        for (component, value) in changes {
            let info = &components[usize::from(component)];
            self.links.apply(world, queued.entity, info, value)?;
        }
        if let Some(place) = queued.place {
            let entity = self.links.get_or_spawn(world, queued.entity);
            if !world.has::<Transform>(entity) {
                world.insert(entity, place);
            }
        }
        Ok(())
    }

    fn follow_paths(&mut self, world: &World, tick: f64, own: Option<u64>) {
        let links = &self.links;
        self.paths.retain(|&remote, path| {
            while path.len() > 1 && f64::from(path[1].0) <= tick + 1e-6 {
                path.pop_front();
            }
            let (from, start) = path[0];
            if f64::from(from) > tick + 1e-6 {
                return true;
            }
            let place = match path.get(1) {
                Some(&(to, end)) => {
                    let t = (tick - f64::from(from)) / f64::from(to - from);
                    blend(&start, &end, t.clamp(0.0, 1.0) as f32)
                }
                None => start,
            };
            let entity = links.get(remote).filter(|_| Some(remote) != own);
            if let Some(mut shown) = entity.and_then(|entity| world.get_mut::<Transform>(entity)) {
                *shown = place;
            }
            path.len() > 1
        });
    }
}

fn blend(a: &Transform, b: &Transform, t: f32) -> Transform {
    if t >= 1.0 {
        return *b;
    }
    Transform {
        translation: a.translation.lerp(b.translation, t),
        rotation: a.rotation.slerp(b.rotation, t),
        scale: a.scale.lerp(b.scale, t),
    }
}
