use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    rc::Rc,
    time::Duration,
};

use anyhow::{Result, bail, ensure};
use narcoleptic_assets::Assets;
use narcoleptic_ecs::{ComponentInfo, Entity, Registry, Value, World};
use narcoleptic_physics::{
    Actions, Body, CharacterMotion, Movement, Physics, PlayerInput, SEEN_STEPS,
};
use narcoleptic_scene::{Datum, Transform};
use serde::{Serialize, de::DeserializeOwned};

use crate::{
    Connection, Packet, Status,
    prediction::Prediction,
    protocol::{
        Header, LONGEST_MESSAGE, MAX_INPUTS_PER_PACKET, Received, Rules, ToClient, ToServer,
        fingerprint, replicated,
    },
    server::{greeting, inputs_packet},
    shown::Shown,
    snapshot::{Change, Links, Reader, Update, put, read_update},
};

const WAITING_WINDOW: usize = 60;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stats {
    pub ping: Duration,
    pub shown_delay: Duration,
    pub correction: f32,
    pub bytes_per_second: f32,
    pub unanswered_inputs: usize,
}

pub struct Client {
    connection: Box<dyn Connection>,
    components: Vec<ComponentInfo>,
    place_component: Option<u8>,
    greeted: bool,
    game: u32,
    closed: Option<String>,
    received: Received,
    newest: u32,
    before_newest: u32,
    ready: bool,
    latest: World,
    links: Links,
    ticks: HashMap<u64, u32>,
    shown: Shown,
    events: VecDeque<Vec<u8>>,
    player: Option<u64>,
    answered: u32,
    prediction: Prediction,
    sent_at: VecDeque<(u32, Duration)>,
    waiting: VecDeque<u32>,
    now: Duration,
    ping: f32,
    bytes: VecDeque<usize>,
}

impl Client {
    pub fn new(connection: impl Connection + 'static, registry: &Registry) -> Self {
        Self::with_rules(connection, registry, Rules::default())
    }

    pub fn with_rules(
        connection: impl Connection + 'static,
        registry: &Registry,
        rules: Rules,
    ) -> Self {
        let components = replicated(registry);
        Self {
            connection: Box::new(connection),
            place_component: components
                .iter()
                .position(|info| info.name == "Transform")
                .map(|i| i as u8),
            components,
            greeted: false,
            game: rules.game,
            closed: None,
            received: Received::default(),
            newest: 0,
            before_newest: 0,
            ready: false,
            latest: World::new(),
            links: Links::default(),
            ticks: HashMap::new(),
            shown: Shown::default(),
            events: VecDeque::new(),
            player: None,
            answered: 0,
            prediction: Prediction::new(rules.gravity),
            sent_at: VecDeque::new(),
            waiting: VecDeque::new(),
            now: Duration::ZERO,
            ping: 0.0,
            bytes: VecDeque::new(),
        }
    }

    pub fn set_actions(&mut self, actions: Rc<Actions>) {
        self.prediction.actions = actions;
    }

    pub fn actions(&self) -> &Rc<Actions> {
        &self.prediction.actions
    }

    pub fn set_movement(&mut self, movement: Box<dyn Movement>) {
        self.prediction.movement = movement;
    }

    pub fn physics(&self) -> Rc<RefCell<Physics>> {
        self.prediction.physics.clone()
    }

    pub fn local(&self, remote: Entity) -> Option<Entity> {
        self.shown.links.get(remote.to_bits())
    }

    pub fn remote(&self, local: Entity) -> Option<Entity> {
        self.shown.links.remote(local).map(Entity::from_bits)
    }

    pub fn send_message(&mut self, message: &impl Serialize) -> Result<()> {
        let mut data = Vec::new();
        put(&mut data, message);
        if data.len() > LONGEST_MESSAGE {
            bail!("this message is too long");
        }
        let mut bytes = Vec::new();
        put(&mut bytes, &ToServer::Message(data));
        self.connection.send(Packet::Reliable(bytes));
        Ok(())
    }

    pub fn status(&self) -> Status {
        match &self.closed {
            Some(reason) => Status::Closed(reason.clone()),
            None if !self.ready => Status::Connecting,
            None => Status::Connected,
        }
    }

    pub fn player(&self) -> Option<Entity> {
        self.shown.links.get(self.player?)
    }

    pub fn latest(&self) -> &World {
        &self.latest
    }

    pub fn stats(&self) -> Stats {
        let tick = 1.0 / narcoleptic_core::TICK_RATE as f32;
        let seconds = self.bytes.len().max(1) as f32 * tick;
        Stats {
            ping: Duration::from_secs_f32(self.ping.max(0.0)),
            shown_delay: Duration::from_secs_f32(self.shown.delay() as f32 * tick),
            correction: self.prediction.correction,
            bytes_per_second: self.bytes.iter().sum::<usize>() as f32 / seconds,
            unanswered_inputs: self.prediction.waiting(),
        }
    }

    pub fn time_scale(&self) -> f32 {
        if self.waiting.len() < WAITING_WINDOW {
            return 1.0;
        }
        let least = self.waiting.iter().copied().min().unwrap_or(1);
        1.0 + (0.02 * (1.0 - least as f32)).clamp(-0.05, 0.02)
    }

    pub fn next_event<T: DeserializeOwned>(&mut self) -> Option<T> {
        while let Some(event) = self.events.pop_front() {
            match postcard::from_bytes(&event) {
                Ok(event) => return Some(event),
                Err(error) => log::warn!("the server sent an unknown event: {error}"),
            }
        }
        None
    }

    pub fn close(&mut self, reason: &str) {
        self.connection.close(reason);
        self.closed.get_or_insert(reason.into());
    }

    pub fn send(&mut self, now: Duration, mut input: PlayerInput) {
        self.now = now;
        self.connection.update(now);
        if self.connection.status() == Status::Connected && !self.greeted {
            self.greeted = true;
            let actions = (**self.actions()).clone();
            let hello = greeting(fingerprint(&self.components), self.game, actions);
            self.connection.send(hello);
        }
        if !self.ready || self.closed.is_some() {
            return;
        }
        input.seen = (self.shown.tick() * f64::from(SEEN_STEPS)).round().max(0.0) as u32;
        self.prediction.add(input);
        let newest = self.prediction.newest();
        if self.sent_at.back().is_none_or(|(last, _)| *last < newest) {
            self.sent_at.push_back((newest, now));
        }
        let inputs = self.prediction.latest(MAX_INPUTS_PER_PACKET);
        self.connection
            .send(inputs_packet(self.received, newest, inputs));
    }

    pub fn receive(&mut self, world: &mut World, assets: &Assets, dt: f32) {
        if self.closed.is_some() {
            return;
        }
        let mut bytes = 0;
        while let Some(packet) = self.connection.receive() {
            let result = match packet {
                Packet::Reliable(message) => {
                    bytes += message.len();
                    self.on_message(&message)
                }
                Packet::Unreliable(snapshot) => {
                    bytes += snapshot.len();
                    self.on_snapshot(&snapshot)
                }
            };
            if let Err(error) = result {
                self.close(&format!("the server sent something invalid: {error:#}"));
                return;
            }
        }
        self.bytes.push_back(bytes);
        if self.bytes.len() > 60 {
            self.bytes.pop_front();
        }
        if let Status::Closed(reason) = self.connection.status() {
            self.closed = Some(reason);
            return;
        }
        if !self.ready {
            return;
        }
        match self
            .shown
            .advance(world, &self.components, self.newest, self.player)
        {
            Ok(events) => self.events.extend(events),
            Err(error) => {
                self.close(&format!("the server sent something invalid: {error:#}"));
                return;
            }
        }
        self.predict(world, assets, dt);
    }

    fn predict(&mut self, world: &mut World, assets: &Assets, dt: f32) {
        let Some(latest) = self.player.and_then(|player| self.links.get(player)) else {
            return;
        };
        let body = self.prediction.run(&mut self.latest, assets, latest, dt);
        let (Some(mut body), Some(shown)) = (body, self.player()) else {
            return;
        };
        for datum in body.state.values_mut() {
            if let Datum::Entity(entity) = datum {
                let remote = self.links.remote(*entity);
                let local = remote.and_then(|remote| self.shown.links.get(remote));
                *entity = local.unwrap_or(Entity::NONE);
            }
        }
        if world.has::<Transform>(shown) && world.has::<CharacterMotion>(shown) {
            body.write(world, shown);
        }
    }

    pub fn ahead(&mut self, input: PlayerInput, dt: f32) -> Option<Body> {
        let player = self.links.get(self.player?)?;
        self.prediction.ahead(&mut self.latest, player, input, dt)
    }

    fn on_message(&mut self, message: &[u8]) -> Result<()> {
        match postcard::from_bytes(message)? {
            ToClient::Control { entity } => {
                let entity = (entity != Entity::NONE.to_bits()).then_some(entity);
                if entity != self.player {
                    self.player = entity;
                    self.prediction.forget();
                    self.answer(self.answered);
                }
                Ok(())
            }
            ToClient::Snapshot(snapshot) => self.on_snapshot(&snapshot),
            ToClient::Event { tick, data } => {
                self.shown.queue_event(tick, data);
                Ok(())
            }
        }
    }

    fn on_snapshot(&mut self, snapshot: &[u8]) -> Result<()> {
        let mut reader = Reader(snapshot);
        let header: Header = reader.take()?;
        ensure!(header.tick > 0, "a snapshot without a tick");
        let newer = header.tick > self.newest;
        if newer {
            self.before_newest = self.newest;
            self.newest = header.tick;
        }
        while !reader.0.is_empty() {
            let update = read_update(&mut reader, &self.components)?;
            self.on_update(header.tick, update)?;
        }
        self.received.add(header.sequence);
        self.ready |= header.everything;
        if header.first && newer {
            self.on_answer(&header);
        }
        Ok(())
    }

    fn on_answer(&mut self, header: &Header) {
        self.answer(header.input);
        self.waiting
            .push_back(header.newest_input.saturating_sub(header.input));
        if self.waiting.len() > WAITING_WINDOW {
            self.waiting.pop_front();
        }
        while let Some(&(sequence, sent)) = self.sent_at.front()
            && sequence <= header.newest_input
        {
            self.sent_at.pop_front();
            if sequence == header.newest_input {
                let trip = self.now.saturating_sub(sent).as_secs_f32();
                self.ping += (trip - self.ping) * if self.ping == 0.0 { 1.0 } else { 0.1 };
            }
        }
    }

    fn answer(&mut self, input: u32) {
        self.answered = input;
        let player = self.player.and_then(|player| self.links.get(player));
        let body = player.and_then(|player| Body::read(&self.latest, player));
        self.prediction.answered(input, body);
    }

    fn on_update(&mut self, tick: u32, update: Update) -> Result<()> {
        let Update { entity, change } = update;
        let last = self.ticks.entry(entity).or_insert(0);
        if *last >= tick {
            return Ok(());
        }
        *last = tick;
        let changes = match change {
            Change::Gone => {
                *last = u32::MAX;
                self.links.despawn(&mut self.latest, entity);
                self.shown.queue(tick, entity, Change::Gone, None);
                return Ok(());
            }
            Change::Components(changes) => changes,
        };
        let place = |links: &Links, world: &World| -> Option<Transform> {
            Some(*world.get::<Transform>(links.get(entity)?)?)
        };
        let before = place(&self.links, &self.latest);
        let mut rest: Vec<(u8, Option<Value>)> = Vec::new();
        let mut moved = false;
        for (component, value) in changes {
            let info = &self.components[usize::from(component)];
            self.links
                .apply(&mut self.latest, entity, info, value.clone())?;
            if Some(component) == self.place_component && value.is_some() {
                moved = true;
            } else {
                rest.push((component, value));
            }
        }
        let now = place(&self.links, &self.latest).filter(|_| moved);
        if let Some(now) = now {
            let held = if tick == self.newest {
                self.before_newest
            } else {
                tick - 1
            };
            self.shown.moved(entity, (held, before), (tick, now));
        }
        if !rest.is_empty() || (before.is_none() && now.is_some()) {
            self.shown
                .queue(tick, entity, Change::Components(rest), now);
        }
        Ok(())
    }
}
