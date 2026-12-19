use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Connecting,
    Connected,
    Closed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Packet {
    Reliable(Vec<u8>),
    Unreliable(Vec<u8>),
}

pub trait Connection: Send {
    fn update(&mut self, _now: Duration) {}

    fn is_local(&self) -> bool {
        false
    }

    fn status(&self) -> Status;

    fn send(&mut self, packet: Packet);

    fn receive(&mut self) -> Option<Packet>;

    fn close(&mut self, reason: &str);
}

pub trait Listener: Send {
    fn accept(&mut self) -> Option<Box<dyn Connection>>;
}
