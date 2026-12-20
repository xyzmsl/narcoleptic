use std::{
    collections::{BTreeMap, VecDeque},
    rc::Rc,
    time::Duration,
};

use narcoleptic_ecs::{Entity, Registry, World};
use narcoleptic_physics::{Actions, PlayerInput};
use serde::Serialize;

use crate::{
    Connection, Listener, Packet, Status,
    protocol::{
        Header, Inputs, LONGEST_MESSAGE, MAX_DATAGRAM, PROTOCOL, Received, Rules, ToClient,
        ToServer, fingerprint, replicated,
    },
    replicator::{PeerView, Replicator},
    snapshot::put,
};

const GREETING_TIME: Duration = Duration::from_secs(10);
const MOST_PACKETS_PER_TICK: usize = 64;
const MOST_WAITING_INPUTS: usize = 20;
const LONGEST_WAIT: u32 = 15;
const MOST_MESSAGES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PeerId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeerEvent {
    Joined(PeerId),
    Left(PeerId, String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NextInput {
    Ready(PlayerInput),
    Late,
    Missing,
}

pub struct Server {
    replicator: Replicator,
    components: u32,
    game: u32,
    listeners: Vec<Box<dyn Listener>>,
    greeting: Vec<Guest>,
    peers: BTreeMap<PeerId, Peer>,
    next_peer: u32,
    most_peers: usize,
    tick: u32,
}

struct Guest {
    connection: Box<dyn Connection>,
    since: Duration,
}

struct Peer {
    connection: Box<dyn Connection>,
    view: PeerView,
    inputs: VecDeque<(u32, PlayerInput)>,
    newest_input: u32,
    used_input: u32,
    late: u32,
    player: Option<Entity>,
    actions: Rc<Actions>,
    messages: Vec<Vec<u8>>,
}

impl Server {
    pub fn new(registry: &Registry, most_peers: usize) -> Self {
        let components = replicated(registry);
        Self {
            components: fingerprint(&components),
            game: Rules::default().game,
            replicator: Replicator::new(components),
            listeners: Vec::new(),
            greeting: Vec::new(),
            peers: BTreeMap::new(),
            next_peer: 1,
            most_peers,
            tick: 0,
        }
    }

    pub fn set_rules(&mut self, rules: Rules) {
        self.game = rules.game;
    }

    pub fn listen(&mut self, listener: impl Listener + 'static) {
        self.listeners.push(Box::new(listener));
    }

    pub fn add(&mut self, connection: impl Connection + 'static, now: Duration) {
        self.greeting.push(Guest {
            connection: Box::new(connection),
            since: now,
        });
    }

    pub fn tick(&self) -> u32 {
        self.tick
    }

    pub fn peers(&self) -> impl Iterator<Item = PeerId> {
        self.peers.keys().copied()
    }

    pub fn receive(&mut self, now: Duration) -> Vec<PeerEvent> {
        let mut events = Vec::new();
        for listener in &mut self.listeners {
            while let Some(connection) = listener.accept() {
                self.greeting.push(Guest {
                    connection,
                    since: now,
                });
            }
        }
        self.greet(now, &mut events);
        let (replicator, tick) = (&self.replicator, self.tick);
        self.peers.retain(|&id, peer| {
            peer.connection.update(now);
            for _ in 0..MOST_PACKETS_PER_TICK {
                let Some(packet) = peer.connection.receive() else {
                    break;
                };
                if !peer.handle(packet, replicator, tick) {
                    peer.connection.close("received something invalid");
                    break;
                }
            }
            match peer.connection.status() {
                Status::Closed(reason) => {
                    events.push(PeerEvent::Left(id, reason));
                    false
                }
                _ => true,
            }
        });
        events
    }

    fn greet(&mut self, now: Duration, events: &mut Vec<PeerEvent>) {
        let mut waiting = Vec::new();
        for mut guest in self.greeting.drain(..) {
            guest.connection.update(now);
            let Some(packet) = guest.connection.receive() else {
                let closed = matches!(guest.connection.status(), Status::Closed(_));
                if now.saturating_sub(guest.since) > GREETING_TIME {
                    guest.connection.close("took too long to say hello");
                } else if !closed {
                    waiting.push(guest);
                }
                continue;
            };
            let mut hello = match &packet {
                Packet::Reliable(bytes) => postcard::from_bytes(bytes).ok(),
                Packet::Unreliable(_) => None,
            };
            let problem = match &hello {
                None => Some("received something invalid"),
                Some(ToServer::Hello {
                    protocol,
                    components,
                    ..
                }) if *protocol != PROTOCOL || *components != self.components => {
                    Some("this server runs a different version of the engine")
                }
                Some(ToServer::Message(_)) => Some("received something invalid"),
                Some(ToServer::Hello { actions, .. }) if !actions.is_valid() => {
                    Some("received something invalid")
                }
                Some(ToServer::Hello { game, .. }) if *game != self.game => {
                    Some("this server runs a different game")
                }
                Some(_) if self.peers.len() >= self.most_peers => Some("the server is full"),
                Some(_) => None,
            };
            if let Some(problem) = problem {
                guest.connection.close(problem);
                continue;
            }
            let id = PeerId(self.next_peer);
            self.next_peer += 1;
            let actions = match hello.take() {
                Some(ToServer::Hello { actions, .. }) => actions,
                _ => Actions::default(),
            };
            self.peers.insert(id, Peer::new(guest.connection, actions));
            events.push(PeerEvent::Joined(id));
        }
        self.greeting = waiting;
    }

    pub fn set_player(&mut self, id: PeerId, player: Option<Entity>) {
        if let Some(peer) = self.peers.get_mut(&id) {
            peer.player = player;
            let entity = player.unwrap_or(Entity::NONE).to_bits();
            peer.send_reliable(&ToClient::Control { entity });
        }
    }

    pub fn actions(&self, id: PeerId) -> Rc<Actions> {
        let peer = self.peers.get(&id);
        peer.map(|peer| peer.actions.clone()).unwrap_or_default()
    }

    pub fn take_messages(&mut self) -> Vec<(PeerId, Vec<u8>)> {
        let mut messages = Vec::new();
        for (&id, peer) in &mut self.peers {
            messages.extend(peer.messages.drain(..).map(|message| (id, message)));
        }
        messages
    }

    pub fn send_event(&mut self, id: PeerId, event: &impl Serialize) {
        let mut data = Vec::new();
        put(&mut data, event);
        if let Some(peer) = self.peers.get_mut(&id) {
            peer.send_reliable(&ToClient::Event {
                tick: self.tick + 1,
                data,
            });
        }
    }

    pub fn next_input(&mut self, id: PeerId) -> NextInput {
        self.peers
            .get_mut(&id)
            .map_or(NextInput::Missing, Peer::next_input)
    }

    pub fn broadcast(&mut self, event: &impl Serialize) {
        let mut data = Vec::new();
        put(&mut data, event);
        let event = ToClient::Event {
            tick: self.tick + 1,
            data,
        };
        for peer in self.peers.values_mut() {
            peer.send_reliable(&event);
        }
    }

    pub fn send(&mut self, world: &mut World) {
        self.tick += 1;
        let changes = self.replicator.scan(world, self.tick);
        for peer in self.peers.values_mut() {
            peer.view.note(&changes);
            let header = Header {
                sequence: 0,
                tick: self.tick,
                first: false,
                everything: false,
                input: peer.used_input,
                newest_input: peer.newest_input,
            };
            let size = if peer.connection.is_local() {
                usize::MAX
            } else {
                MAX_DATAGRAM
            };
            let packets = peer
                .view
                .packets(&self.replicator, header, peer.player, size);
            for packet in packets {
                peer.connection.send(packet);
            }
        }
    }

    pub fn close(&mut self, reason: &str) {
        for peer in self.peers.values_mut() {
            peer.connection.close(reason);
        }
        for guest in &mut self.greeting {
            guest.connection.close(reason);
        }
    }
}

impl Peer {
    fn new(connection: Box<dyn Connection>, actions: Actions) -> Self {
        Self {
            connection,
            view: PeerView::default(),
            inputs: VecDeque::new(),
            newest_input: 0,
            used_input: 0,
            late: 0,
            player: None,
            actions: Rc::new(actions),
            messages: Vec::new(),
        }
    }

    fn send_reliable(&mut self, message: &ToClient) {
        let mut bytes = Vec::new();
        put(&mut bytes, message);
        self.connection.send(Packet::Reliable(bytes));
    }

    fn handle(&mut self, packet: Packet, replicator: &Replicator, tick: u32) -> bool {
        let bytes = match packet {
            Packet::Unreliable(bytes) => bytes,
            Packet::Reliable(bytes) => {
                let Ok(ToServer::Message(message)) = postcard::from_bytes(&bytes) else {
                    return false;
                };
                let fits = message.len() <= LONGEST_MESSAGE && self.messages.len() < MOST_MESSAGES;
                if fits {
                    self.messages.push(message);
                }
                return fits;
            }
        };
        let Ok(message) = postcard::from_bytes::<Inputs>(&bytes) else {
            return false;
        };
        let possible = message.newest < u32::MAX / 2
            && message.inputs.len() as u64 <= u64::from(message.newest)
            && message.inputs.iter().all(PlayerInput::is_valid);
        if !possible {
            return false;
        }
        self.accept_inputs(&message);
        self.view.acknowledge(&message.received, replicator, tick);
        true
    }

    fn accept_inputs(&mut self, message: &Inputs) {
        let oldest = message.newest + 1 - message.inputs.len() as u32;
        for (sequence, input) in (oldest..).zip(&message.inputs) {
            if sequence > self.newest_input {
                self.inputs.push_back((sequence, *input));
                self.newest_input = sequence;
            }
        }
        while self.inputs.len() > MOST_WAITING_INPUTS {
            self.inputs.pop_front();
        }
    }

    fn next_input(&mut self) -> NextInput {
        if let Some((sequence, input)) = self.inputs.pop_front() {
            self.used_input = sequence;
            self.late = 0;
            return NextInput::Ready(input);
        }
        self.late += 1;
        if self.used_input > 0 && self.late <= LONGEST_WAIT {
            NextInput::Late
        } else {
            NextInput::Missing
        }
    }
}

pub(crate) fn greeting(components: u32, game: u32, actions: Actions) -> Packet {
    let mut bytes = Vec::new();
    let hello = ToServer::Hello {
        protocol: PROTOCOL,
        components,
        game,
        actions,
    };
    put(&mut bytes, &hello);
    Packet::Reliable(bytes)
}

pub(crate) fn inputs_packet(
    received: Received,
    newest: u32,
    inputs: impl Iterator<Item = PlayerInput>,
) -> Packet {
    let mut bytes = Vec::new();
    let message = Inputs {
        received,
        newest,
        inputs: inputs.collect(),
    };
    put(&mut bytes, &message);
    Packet::Unreliable(bytes)
}
