use std::collections::{BTreeMap, VecDeque};

use narcoleptic_ecs::{ComponentInfo, Entity, World};

use crate::{
    Packet,
    protocol::{Header, MAX_DATAGRAM, Received, ToClient},
    snapshot::{encode, mentions_entities, put, write_component, write_gone, write_start},
    table::Table,
};

const MAX_PACKETS_PER_TICK: usize = 8;
const MOST_IN_FLIGHT: usize = 1024;
const RETRY_RELIABLE: u32 = 600;

pub struct Replicator {
    components: Vec<ComponentInfo>,
    counts: Vec<usize>,
    records: Table<Record>,
    seen: u64,
    scratch: Vec<u8>,
}

#[derive(Default)]
struct Record {
    version: u32,
    parts: Vec<Part>,
}

struct Part {
    component: u8,
    present: bool,
    version: u32,
    fields: Vec<(Vec<u8>, u32)>,
}

#[derive(Default)]
pub struct Changes {
    changed: Vec<Entity>,
    gone: Vec<Entity>,
}

impl Replicator {
    pub fn new(components: Vec<ComponentInfo>) -> Self {
        Self {
            counts: vec![0; components.len()],
            components,
            records: Table::default(),
            seen: 0,
            scratch: Vec::new(),
        }
    }

    pub fn scan(&mut self, world: &mut World, tick: u32) -> Changes {
        let mut changes = Changes::default();
        let mut something_removed = false;
        let some_gone = self
            .records
            .iter()
            .any(|(entity, _)| !world.contains(entity));
        if some_gone {
            self.find_removed(world, tick, &mut changes);
        }
        for (i, info) in self.components.iter().enumerate() {
            let since = if some_gone && mentions_entities(info.shape) {
                0
            } else {
                self.seen
            };
            for entity in info.changed_since(world, since) {
                let Some(mut value) = info.get(world, entity) else {
                    continue;
                };
                value.map_entities(&mut |target| {
                    if world.contains(target) {
                        target
                    } else {
                        Entity::NONE
                    }
                });
                let record = self.records.get_or_default(entity);
                let place = record
                    .parts
                    .binary_search_by_key(&(i as u8), |part| part.component)
                    .unwrap_or_else(|place| {
                        let part = Part {
                            component: i as u8,
                            present: false,
                            version: 0,
                            fields: Vec::new(),
                        };
                        record.parts.insert(place, part);
                        place
                    });
                let part = &mut record.parts[place];
                if !part.present {
                    part.present = true;
                    part.version = tick;
                    part.fields.clear();
                    self.counts[i] += 1;
                }
                encode(&value, info.shape, &mut self.scratch, |k, bytes| match part
                    .fields
                    .get_mut(k)
                {
                    Some((known, _)) if known == bytes => {}
                    Some((known, version)) => {
                        known.clear();
                        known.extend(bytes);
                        *version = tick;
                        part.version = tick;
                    }
                    None => part.fields.push((bytes.to_vec(), tick)),
                });
                if part.version == tick && record.version != tick {
                    record.version = tick;
                    changes.changed.push(entity);
                }
            }
            something_removed |= info.count(world) != self.counts[i];
        }
        if something_removed {
            self.find_removed(world, tick, &mut changes);
        }
        self.seen = world.advance_change_time();
        changes
    }

    fn find_removed(&mut self, world: &World, tick: u32, changes: &mut Changes) {
        let Self {
            components,
            counts,
            records,
            ..
        } = self;
        for (entity, record) in records.iter_mut() {
            if !world.contains(entity) {
                changes.gone.push(entity);
            }
            for part in &mut record.parts {
                let i = usize::from(part.component);
                if part.present && !components[i].has(world, entity) {
                    part.present = false;
                    part.version = tick;
                    counts[i] -= 1;
                    if record.version != tick {
                        record.version = tick;
                        changes.changed.push(entity);
                    }
                }
            }
        }
        for &entity in &changes.gone {
            records.remove(entity);
        }
        changes.changed.retain(|entity| world.contains(*entity));
    }

    fn write(&self, entity: Entity, known: u32, out: &mut Vec<u8>) {
        let Some(record) = self.records.get(entity) else {
            return;
        };
        let parts = || record.parts.iter().filter(|part| part.version > known);
        write_start(out, entity, parts().count());
        for part in parts() {
            let fields = part
                .fields
                .iter()
                .enumerate()
                .filter(|(_, (_, version))| part.present && *version > known)
                .map(|(i, (bytes, _))| (i, bytes.as_slice()));
            write_component(out, part.component, part.present, fields);
        }
    }
}

#[derive(Default)]
pub struct PeerView {
    known: Table<Known>,
    gone: BTreeMap<Entity, u32>,
    in_flight: VecDeque<Sent>,
    sequence: u32,
    started: bool,
    round_trip: f32,
}

#[derive(Default)]
struct Known {
    delivered: u32,
    sent: u32,
    retry_at: u32,
    pending: bool,
}

struct Sent {
    sequence: u32,
    tick: u32,
    reliable: bool,
    entities: Vec<Entity>,
    gone: Vec<Entity>,
}

impl PeerView {
    pub fn note(&mut self, changes: &Changes) {
        for &entity in &changes.gone {
            if self
                .known
                .remove(entity)
                .is_some_and(|known| known.sent > 0)
            {
                self.gone.insert(entity, 0);
            }
        }
        for &entity in &changes.changed {
            self.known.get_or_default(entity).pending = true;
        }
    }

    pub fn acknowledge(&mut self, received: &Received, replicator: &Replicator, tick: u32) {
        let mut waiting = VecDeque::with_capacity(self.in_flight.len());
        for sent in self.in_flight.drain(..) {
            if !received.contains(sent.sequence) {
                waiting.push_back(sent);
                continue;
            }
            if !sent.reliable {
                let trip = tick.saturating_sub(sent.tick) as f32;
                self.round_trip += (trip - self.round_trip) * 0.05;
            }
            for entity in sent.entities {
                let (Some(known), Some(record)) =
                    (self.known.get_mut(entity), replicator.records.get(entity))
                else {
                    continue;
                };
                known.delivered = known.delivered.max(sent.tick);
                known.pending = record.version > known.delivered;
            }
            for entity in sent.gone {
                self.gone.remove(&entity);
            }
        }
        while waiting.len() > MOST_IN_FLIGHT {
            waiting.pop_front();
        }
        self.in_flight = waiting;
    }

    pub fn packets(
        &mut self,
        replicator: &Replicator,
        mut header: Header,
        own: Option<Entity>,
        packet_size: usize,
    ) -> Vec<Packet> {
        if !self.started {
            self.started = true;
            header.everything = true;
            header.first = true;
            let entities = replicator
                .records
                .iter()
                .map(|(entity, _)| entity)
                .collect();
            return vec![self.reliable(replicator, header, entities)];
        }
        let tick = header.tick;
        let retry_after = (self.round_trip * 1.5) as u32 + 3;
        let mut urgent = Vec::new();
        let mut optional = Vec::new();
        for (entity, known) in self.known.iter().filter(|(_, known)| known.pending) {
            let record = replicator.records.get(entity);
            let new = record.is_some_and(|record| record.version > known.sent);
            if Some(entity) == own {
                urgent.push((0, entity));
            } else if new || tick >= known.retry_at {
                urgent.push((known.sent + 1, entity));
            } else {
                optional.push((known.sent, entity));
            }
        }
        urgent.sort();
        optional.sort();

        let mut packets = Vec::new();
        let mut open = Open::new(self.next(header, true), tick);
        for (&entity, retry_at) in &mut self.gone {
            if tick >= *retry_at && open.bytes.len() < packet_size / 2 {
                *retry_at = tick + retry_after;
                write_gone(&mut open.bytes, entity);
                open.sent.gone.push(entity);
            }
        }
        let mut bytes = Vec::new();
        for (must, (_, entity)) in urgent
            .into_iter()
            .map(|item| (true, item))
            .chain(optional.into_iter().map(|item| (false, item)))
        {
            let delivered = self.known.get(entity).map_or(0, |known| known.delivered);
            bytes.clear();
            replicator.write(entity, delivered, &mut bytes);
            if open.bytes.len() + bytes.len() > packet_size {
                if !must {
                    break;
                }
                if bytes.len() + 32 > packet_size {
                    packets.push(self.reliable(replicator, header, vec![entity]));
                    continue;
                }
                if packets.len() + 1 >= MAX_PACKETS_PER_TICK {
                    break;
                }
                let next = Open::new(self.next(header, false), tick);
                let full = std::mem::replace(&mut open, next);
                self.in_flight.push_back(full.sent);
                packets.push(Packet::Unreliable(full.bytes));
            }
            open.bytes.extend(&bytes);
            open.sent.entities.push(entity);
            let known = self.known.get_or_default(entity);
            known.sent = tick;
            known.retry_at = tick + retry_after;
        }
        self.in_flight.push_back(open.sent);
        packets.push(Packet::Unreliable(open.bytes));
        packets
    }

    fn next(&mut self, header: Header, first: bool) -> Header {
        self.sequence += 1;
        Header {
            sequence: self.sequence,
            first,
            ..header
        }
    }

    fn reliable(
        &mut self,
        replicator: &Replicator,
        header: Header,
        entities: Vec<Entity>,
    ) -> Packet {
        let header = self.next(header, header.first);
        let mut open = Open::new(header, header.tick);
        for &entity in &entities {
            let known = self.known.get_or_default(entity);
            known.pending = true;
            replicator.write(entity, known.delivered, &mut open.bytes);
            known.sent = header.tick;
            known.retry_at = header.tick + RETRY_RELIABLE;
        }
        open.sent.reliable = true;
        open.sent.entities = entities;
        self.in_flight.push_back(open.sent);
        let mut bytes = Vec::new();
        put(&mut bytes, &ToClient::Snapshot(open.bytes));
        Packet::Reliable(bytes)
    }
}

struct Open {
    bytes: Vec<u8>,
    sent: Sent,
}

impl Open {
    fn new(header: Header, tick: u32) -> Self {
        let mut bytes = Vec::with_capacity(MAX_DATAGRAM);
        put(&mut bytes, &header);
        Self {
            bytes,
            sent: Sent {
                sequence: header.sequence,
                tick,
                reliable: false,
                entities: Vec::new(),
                gone: Vec::new(),
            },
        }
    }
}
