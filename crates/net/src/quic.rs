use std::{
    fmt::Write as _,
    fs,
    net::{SocketAddr, ToSocketAddrs, UdpSocket},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel},
    },
    thread::JoinHandle,
    time::Duration,
};

use anyhow::{Context, Result, anyhow};
use quinn::{
    ClientConfig, ConnectionError, Endpoint, EndpointConfig, IdleTimeout, ServerConfig,
    TransportConfig, VarInt,
    crypto::rustls::{QuicClientConfig, QuicServerConfig},
};
use rustls::{
    DigitallySignedStruct, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, verify_tls13_signature},
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
};
use tokio::{
    sync::{
        mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
        watch,
    },
    time::timeout,
};

use crate::{Connection, Listener, Packet, Status, plain_socket::ForgivingRuntime};

pub const DEFAULT_PORT: u16 = 27600;
const PROTOCOL_NAME: &[u8] = b"narcoleptic/1";
const HOST_NAME: &str = "narcoleptic";
const SILENCE: Duration = Duration::from_secs(10);
const KEEP_ALIVE: Duration = Duration::from_secs(2);
const GOODBYE: Duration = Duration::from_millis(500);
const MOST_WAITING_TO_SERVER: usize = 1024;
const MOST_WAITING_TO_CLIENT: usize = 65536;
const LONGEST_TO_SERVER: usize = 4096;
const LONGEST_TO_CLIENT: usize = 64 << 20;
const MOST_QUEUED: usize = 64 << 20;
const DATAGRAM_BUFFER: usize = 64 << 10;

pub struct Identity {
    certificate: CertificateDer<'static>,
    key: Vec<u8>,
}

impl Identity {
    pub fn generate() -> Result<Self> {
        let made = rcgen::generate_simple_self_signed([HOST_NAME.to_owned()])?;
        Ok(Self {
            certificate: made.cert.der().clone(),
            key: made.signing_key.serialize_der(),
        })
    }

    pub fn load_or_create(folder: &Path) -> Result<Self> {
        let certificate_path = folder.join("server.cert");
        let key_path = folder.join("server.key");
        if certificate_path.exists() && key_path.exists() {
            let read = |path: &Path| {
                fs::read(path).with_context(|| format!("could not read {}", path.display()))
            };
            return Ok(Self {
                certificate: read(&certificate_path)?.into(),
                key: read(&key_path)?,
            });
        }
        let identity = Self::generate()?;
        fs::create_dir_all(folder)
            .and_then(|()| write_private(&key_path, &identity.key))
            .and_then(|()| fs::write(&certificate_path, &identity.certificate))
            .with_context(|| format!("could not write to {}", folder.display()))?;
        Ok(identity)
    }

    pub fn fingerprint(&self) -> String {
        fingerprint(&self.certificate)
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(bytes)
}

fn fingerprint(certificate: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, certificate);
    digest.as_ref().iter().fold(String::new(), |mut text, b| {
        let _ = write!(text, "{b:02x}");
        text
    })
}

pub struct KnownServers {
    path: PathBuf,
}

impl KnownServers {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn fingerprint(&self, address: &str) -> Option<String> {
        let text = fs::read_to_string(&self.path).ok()?;
        text.lines().find_map(|line| {
            let (known, fingerprint) = line.rsplit_once(' ')?;
            (known == address).then(|| fingerprint.to_owned())
        })
    }

    fn remember(&self, address: &str, fingerprint: &str) -> Result<()> {
        let mut text = fs::read_to_string(&self.path).unwrap_or_default();
        let _ = writeln!(text, "{address} {fingerprint}");
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(&self.path, text)?;
        Ok(())
    }
}

enum Event {
    Connected,
    Packet(Packet),
    Closed(String),
}

pub struct QuicConnection {
    reliable: UnboundedSender<Vec<u8>>,
    unreliable: UnboundedSender<Vec<u8>>,
    close: watch::Sender<Option<String>>,
    queued: Arc<AtomicUsize>,
    events: Receiver<Event>,
    status: Status,
    thread: Option<JoinHandle<()>>,
}

struct Driver {
    reliable: UnboundedReceiver<Vec<u8>>,
    unreliable: UnboundedReceiver<Vec<u8>>,
    close: watch::Receiver<Option<String>>,
    queued: Arc<AtomicUsize>,
    events: SyncSender<Event>,
    longest: usize,
}

fn connection(most_waiting: usize, longest: usize) -> (QuicConnection, Driver) {
    let (reliable, reliable_out) = unbounded_channel();
    let (unreliable, unreliable_out) = unbounded_channel();
    let (close, closing) = watch::channel(None);
    let (events_in, events) = sync_channel(most_waiting);
    let queued = Arc::new(AtomicUsize::new(0));
    let connection = QuicConnection {
        reliable,
        unreliable,
        close,
        queued: queued.clone(),
        events,
        status: Status::Connecting,
        thread: None,
    };
    let driver = Driver {
        reliable: reliable_out,
        unreliable: unreliable_out,
        close: closing,
        queued,
        events: events_in,
        longest,
    };
    (connection, driver)
}

impl QuicConnection {
    pub fn connect(address: &str, known: KnownServers) -> Self {
        let (mut connection, driver) = connection(MOST_WAITING_TO_CLIENT, LONGEST_TO_CLIENT);
        let address = address.to_owned();
        let events = driver.events.clone();
        let thread = std::thread::Builder::new()
            .name("network".into())
            .spawn(move || {
                let result = runtime()
                    .and_then(|runtime| runtime.block_on(run_client(&address, &known, driver)));
                if let Err(error) = result {
                    let _ = events.try_send(Event::Closed(format!("{error:#}")));
                }
            });
        match thread {
            Ok(thread) => connection.thread = Some(thread),
            Err(error) => connection.status = Status::Closed(error.to_string()),
        }
        connection
    }

    fn poll(&mut self) -> Option<Packet> {
        loop {
            match self.events.try_recv() {
                Ok(Event::Connected) => self.status = Status::Connected,
                Ok(Event::Packet(packet)) => return Some(packet),
                Ok(Event::Closed(reason)) => {
                    if !matches!(self.status, Status::Closed(_)) {
                        self.status = Status::Closed(reason);
                    }
                }
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    if !matches!(self.status, Status::Closed(_)) {
                        self.status = Status::Closed("the connection was lost".into());
                    }
                    return None;
                }
            }
        }
    }
}

impl Connection for QuicConnection {
    fn update(&mut self, _: Duration) {
        if self.status == Status::Connecting
            && let Ok(event) = self.events.try_recv()
        {
            self.status = match event {
                Event::Closed(reason) => Status::Closed(reason),
                Event::Connected | Event::Packet(_) => Status::Connected,
            };
        }
    }

    fn status(&self) -> Status {
        self.status.clone()
    }

    fn send(&mut self, packet: Packet) {
        match packet {
            Packet::Reliable(bytes) => {
                let size = bytes.len();
                if self.queued.fetch_add(size, Ordering::Relaxed) + size > MOST_QUEUED {
                    self.close("the connection is too slow");
                    return;
                }
                let _ = self.reliable.send(bytes);
            }
            Packet::Unreliable(bytes) => {
                let _ = self.unreliable.send(bytes);
            }
        }
    }

    fn receive(&mut self) -> Option<Packet> {
        self.poll()
    }

    fn close(&mut self, reason: &str) {
        if !matches!(self.status, Status::Closed(_)) {
            self.status = Status::Closed(reason.into());
            let _ = self.close.send(Some(reason.into()));
        }
    }
}

impl Drop for QuicConnection {
    fn drop(&mut self) {
        self.close("left the game");
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub struct QuicListener {
    address: SocketAddr,
    incoming: Receiver<QuicConnection>,
    stop: watch::Sender<bool>,
    thread: Option<JoinHandle<()>>,
}

impl QuicListener {
    pub fn bind(address: SocketAddr, identity: &Identity) -> Result<Self> {
        let config = server_config(identity)?;
        let (ready, started) = sync_channel(1);
        let (accepted, incoming) = sync_channel(64);
        let (stop, stopping) = watch::channel(false);
        let thread = std::thread::Builder::new()
            .name("network".into())
            .spawn(move || {
                let runtime = match runtime() {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                runtime.block_on(async {
                    let endpoint = open_endpoint(address, Some(config));
                    let bound = endpoint.and_then(|endpoint| {
                        let address = endpoint.local_addr()?;
                        Ok((endpoint, address))
                    });
                    match bound {
                        Ok((endpoint, address)) => {
                            let _ = ready.send(Ok(address));
                            run_server(endpoint, accepted, stopping).await;
                        }
                        Err(error) => {
                            let _ = ready.send(Err(error.into()));
                        }
                    }
                });
            })?;
        let address = started
            .recv()
            .map_err(|_| anyhow!("the network thread stopped"))?
            .with_context(|| format!("could not listen on {address}"))?;
        Ok(Self {
            address,
            incoming,
            stop,
            thread: Some(thread),
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

impl Listener for QuicListener {
    fn accept(&mut self) -> Option<Box<dyn Connection>> {
        let connection = self.incoming.try_recv().ok()?;
        Some(Box::new(connection))
    }
}

impl Drop for QuicListener {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?)
}

#[allow(deprecated)]
fn crypto() -> CryptoProvider {
    rustls::crypto::ring::default_provider()
}

fn open_endpoint(address: SocketAddr, config: Option<ServerConfig>) -> std::io::Result<Endpoint> {
    let socket = UdpSocket::bind(address)?;
    let runtime = Arc::new(ForgivingRuntime);
    Endpoint::new(EndpointConfig::default(), config, socket, runtime)
}

fn transport() -> Result<Arc<TransportConfig>> {
    let mut transport = TransportConfig::default();
    transport
        .max_idle_timeout(Some(IdleTimeout::try_from(SILENCE)?))
        .keep_alive_interval(Some(KEEP_ALIVE))
        .max_concurrent_bidi_streams(VarInt::from_u32(0))
        .max_concurrent_uni_streams(VarInt::from_u32(1))
        .datagram_send_buffer_size(DATAGRAM_BUFFER);
    Ok(Arc::new(transport))
}

fn server_config(identity: &Identity) -> Result<ServerConfig> {
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(identity.key.clone()));
    let mut tls = rustls::ServerConfig::builder_with_provider(Arc::new(crypto()))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(vec![identity.certificate.clone()], key)?;
    tls.alpn_protocols = vec![PROTOCOL_NAME.to_vec()];
    let mut config = ServerConfig::with_crypto(Arc::new(QuicServerConfig::try_from(tls)?));
    config.transport_config(transport()?);
    Ok(config)
}

async fn run_server(
    endpoint: Endpoint,
    accepted: SyncSender<QuicConnection>,
    mut stopping: watch::Receiver<bool>,
) {
    loop {
        let incoming = tokio::select! {
            incoming = endpoint.accept() => incoming,
            _ = stopping.changed() => break,
        };
        let Some(incoming) = incoming else { break };
        let accepted = accepted.clone();
        tokio::spawn(async move {
            let quic = match incoming.await {
                Ok(quic) => quic,
                Err(error) => {
                    log::debug!("someone could not connect: {error}");
                    return;
                }
            };
            let (mut connection, driver) = connection(MOST_WAITING_TO_SERVER, LONGEST_TO_SERVER);
            connection.status = Status::Connected;
            if accepted.try_send(connection).is_ok() {
                driver.run(quic).await;
            }
        });
    }
    let _ = timeout(GOODBYE, endpoint.wait_idle()).await;
    endpoint.close(VarInt::from_u32(0), b"the server stopped");
    let _ = timeout(GOODBYE, endpoint.wait_idle()).await;
}

async fn run_client(address: &str, known: &KnownServers, driver: Driver) -> Result<()> {
    let with_port = if address.contains(':') {
        address.to_owned()
    } else {
        format!("{address}:{DEFAULT_PORT}")
    };
    let target = with_port
        .to_socket_addrs()
        .ok()
        .and_then(|mut found| found.next())
        .with_context(|| format!("there is no server called {address}"))?;
    let expected = known.fingerprint(&with_port);
    let check = Arc::new(CheckServer {
        provider: crypto(),
        expected: expected.clone(),
        seen: Mutex::new(None),
    });
    let mut tls = rustls::ClientConfig::builder_with_provider(Arc::new(crypto()))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(check.clone())
        .with_no_client_auth();
    tls.alpn_protocols = vec![PROTOCOL_NAME.to_vec()];
    let mut config = ClientConfig::new(Arc::new(QuicClientConfig::try_from(tls)?));
    config.transport_config(transport()?);

    let any: SocketAddr = if target.is_ipv4() {
        ([0, 0, 0, 0], 0).into()
    } else {
        ([0u16; 8], 0).into()
    };
    let endpoint = open_endpoint(any, None)?;
    let connecting = endpoint.connect_with(config, target, HOST_NAME)?;
    let mut close = driver.close.clone();
    let connected = tokio::select! {
        connected = connecting => connected,
        _ = close.changed() => return Ok(()),
    };
    let seen = check.seen.lock().ok().and_then(|seen| seen.clone());
    let quic = match connected {
        Ok(quic) => quic,
        Err(_) if expected.is_some() && seen.is_some() && expected != seen => {
            return Err(anyhow!(
                "{with_port} is not the server it was last time. If that is expected, \
                 remove its line from {}",
                known.path.display()
            ));
        }
        Err(ConnectionError::TimedOut) => return Err(anyhow!("{with_port} does not answer")),
        Err(error) => return Err(error).context(format!("could not connect to {with_port}")),
    };
    if let (None, Some(seen)) = (&expected, &seen) {
        log::info!("first visit to {with_port}, with fingerprint {seen}");
        if let Err(error) = known.remember(&with_port, seen) {
            log::warn!("could not remember the server: {error:#}");
        }
    }
    let _ = driver.events.send(Event::Connected);
    driver.run(quic).await;
    let _ = timeout(GOODBYE, endpoint.wait_idle()).await;
    Ok(())
}

impl Driver {
    async fn run(self, quic: quinn::Connection) {
        let Self {
            mut reliable,
            mut unreliable,
            mut close,
            queued,
            events,
            longest,
        } = self;
        let write = async {
            let mut stream = quic.open_uni().await.ok()?;
            while let Some(bytes) = reliable.recv().await {
                let length = (bytes.len() as u32).to_le_bytes();
                stream.write_all(&length).await.ok()?;
                stream.write_all(&bytes).await.ok()?;
                queued.fetch_sub(bytes.len(), Ordering::Relaxed);
            }
            Some(())
        };
        let throw = async {
            while let Some(bytes) = unreliable.recv().await {
                if quic.send_datagram(bytes.into()).is_err() {
                    log::debug!("a datagram could not be sent");
                }
            }
        };
        let read = async {
            let mut stream = quic.accept_uni().await.ok()?;
            loop {
                let mut length = [0; 4];
                stream.read_exact(&mut length).await.ok()?;
                let length = u32::from_le_bytes(length) as usize;
                if length > longest {
                    return Some("received a message that is too long");
                }
                let mut bytes = vec![0; length];
                stream.read_exact(&mut bytes).await.ok()?;
                let packet = Event::Packet(Packet::Reliable(bytes));
                if let Err(TrySendError::Full(_)) = events.try_send(packet) {
                    return Some("received too many messages");
                }
            }
        };
        let catch = async {
            while let Ok(bytes) = quic.read_datagram().await {
                let _ = events.try_send(Event::Packet(Packet::Unreliable(bytes.to_vec())));
            }
        };
        let stop = async {
            while close.changed().await.is_ok() {
                if let Some(reason) = close.borrow().clone() {
                    return reason;
                }
            }
            "left the game".to_owned()
        };
        let reading = async {
            match read.await {
                Some(problem) => problem.to_owned(),
                None => std::future::pending().await,
            }
        };
        let work = async {
            tokio::join!(write, throw, catch);
            std::future::pending::<()>().await;
        };
        let ended = tokio::select! {
            reason = stop => Err(reason),
            reason = reading => Err(reason),
            error = quic.closed() => Ok(describe(&error)),
            () = work => Ok(String::new()),
        };
        let reason = match ended {
            Ok(reason) => reason,
            Err(reason) => {
                quic.close(VarInt::from_u32(0), reason.as_bytes());
                reason
            }
        };
        let _ = events.try_send(Event::Closed(reason));
    }
}

fn describe(error: &ConnectionError) -> String {
    match error {
        ConnectionError::ApplicationClosed(close) => {
            String::from_utf8_lossy(&close.reason).into_owned()
        }
        ConnectionError::TimedOut => "the connection was lost".into(),
        other => other.to_string(),
    }
}

#[derive(Debug)]
struct CheckServer {
    provider: CryptoProvider,
    expected: Option<String>,
    seen: Mutex<Option<String>>,
}

impl ServerCertVerifier for CheckServer {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer,
        _: &[CertificateDer],
        _: &ServerName,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let found = fingerprint(certificate);
        let matches = self.expected.as_ref().is_none_or(|known| *known == found);
        if let Ok(mut seen) = self.seen.lock() {
            *seen = Some(found);
        }
        if matches {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("a different server".into()))
        }
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 is not used".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            certificate,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}
