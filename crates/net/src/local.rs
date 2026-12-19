use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use crate::{Connection, Packet, Status};

enum Wire {
    Packet(Packet),
    Close(String),
}

pub struct LocalConnection {
    outgoing: Sender<Wire>,
    incoming: Receiver<Wire>,
    closed: Option<String>,
}

pub fn local_pair() -> (LocalConnection, LocalConnection) {
    let (to_b, from_a) = channel();
    let (to_a, from_b) = channel();
    let new = |outgoing, incoming| LocalConnection {
        outgoing,
        incoming,
        closed: None,
    };
    (new(to_b, from_b), new(to_a, from_a))
}

impl Connection for LocalConnection {
    fn is_local(&self) -> bool {
        true
    }

    fn status(&self) -> Status {
        match &self.closed {
            Some(reason) => Status::Closed(reason.clone()),
            None => Status::Connected,
        }
    }

    fn send(&mut self, packet: Packet) {
        if self.closed.is_none() {
            let _ = self.outgoing.send(Wire::Packet(packet));
        }
    }

    fn receive(&mut self) -> Option<Packet> {
        match self.incoming.try_recv() {
            Ok(Wire::Packet(packet)) => Some(packet),
            Ok(Wire::Close(reason)) => {
                self.closed.get_or_insert(reason);
                None
            }
            Err(TryRecvError::Disconnected) => {
                self.closed.get_or_insert("the other side is gone".into());
                None
            }
            Err(TryRecvError::Empty) => None,
        }
    }

    fn close(&mut self, reason: &str) {
        if self.closed.is_none() {
            let _ = self.outgoing.send(Wire::Close(reason.into()));
            self.closed = Some(reason.into());
        }
    }
}
