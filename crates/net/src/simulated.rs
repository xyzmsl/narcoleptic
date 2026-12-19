use std::{collections::BTreeMap, time::Duration};

use crate::{Connection, Packet, Status};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Conditions {
    pub one_way_delay: Duration,
    pub jitter: Duration,
    pub loss: f32,
    pub seed: u64,
}

impl Conditions {
    pub fn is_perfect(&self) -> bool {
        self.one_way_delay.is_zero() && self.jitter.is_zero() && self.loss <= 0.0
    }
}

pub struct Simulated<C> {
    inner: C,
    conditions: Conditions,
    random: u64,
    now: Duration,
    sequence: u64,
    outgoing: Line,
    incoming: Line,
}

#[derive(Default)]
struct Line {
    packets: BTreeMap<(Duration, u64), Packet>,
    last_reliable: Duration,
}

impl<C: Connection> Simulated<C> {
    pub fn new(inner: C, conditions: Conditions) -> Self {
        Self {
            inner,
            conditions,
            random: conditions.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
            now: Duration::ZERO,
            sequence: 0,
            outgoing: Line::default(),
            incoming: Line::default(),
        }
    }

    fn chance(&mut self) -> f32 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        (self.random >> 40) as f32 / (1u64 << 24) as f32
    }

    fn arrival(&mut self, reliable: bool) -> Option<Duration> {
        let trip = self.conditions.one_way_delay;
        let mut arrival = self.now + trip + self.conditions.jitter.mul_f32(self.chance());
        while self.chance() < self.conditions.loss.min(0.9) {
            if !reliable {
                return None;
            }
            arrival += trip * 3;
        }
        Some(arrival)
    }

    fn put(&mut self, packet: Packet, outgoing: bool) {
        let reliable = matches!(packet, Packet::Reliable(_));
        let Some(mut arrival) = self.arrival(reliable) else {
            return;
        };
        let line = if outgoing {
            &mut self.outgoing
        } else {
            &mut self.incoming
        };
        if reliable {
            arrival = arrival.max(line.last_reliable);
            line.last_reliable = arrival;
        }
        self.sequence += 1;
        line.packets.insert((arrival, self.sequence), packet);
    }
}

impl Line {
    fn due(&mut self, now: Duration) -> Option<Packet> {
        let first = self.packets.first_entry()?;
        (first.key().0 <= now).then(|| first.remove())
    }
}

impl<C: Connection> Connection for Simulated<C> {
    fn update(&mut self, now: Duration) {
        self.inner.update(now);
        self.now = now;
        while let Some(packet) = self.inner.receive() {
            self.put(packet, false);
        }
        while let Some(packet) = self.outgoing.due(now) {
            self.inner.send(packet);
        }
    }

    fn status(&self) -> Status {
        self.inner.status()
    }

    fn send(&mut self, packet: Packet) {
        self.put(packet, true);
        while let Some(packet) = self.outgoing.due(self.now) {
            self.inner.send(packet);
        }
    }

    fn receive(&mut self) -> Option<Packet> {
        while let Some(packet) = self.inner.receive() {
            self.put(packet, false);
        }
        self.incoming.due(self.now)
    }

    fn close(&mut self, reason: &str) {
        self.inner.close(reason);
    }
}
