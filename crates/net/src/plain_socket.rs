use std::{
    future::Future,
    io::{self, IoSliceMut},
    net::SocketAddr,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, ready},
    time::Instant,
};

use quinn::{
    AsyncTimer, AsyncUdpSocket, Runtime, TokioRuntime, UdpPoller,
    udp::{RecvMeta, Transmit},
};
use tokio::{io::ReadBuf, net::UdpSocket};

#[derive(Debug)]
pub struct ForgivingRuntime;

impl Runtime for ForgivingRuntime {
    fn new_timer(&self, at: Instant) -> Pin<Box<dyn AsyncTimer>> {
        TokioRuntime.new_timer(at)
    }

    fn spawn(&self, future: Pin<Box<dyn Future<Output = ()> + Send>>) {
        TokioRuntime.spawn(future);
    }

    fn wrap_udp_socket(&self, socket: std::net::UdpSocket) -> io::Result<Arc<dyn AsyncUdpSocket>> {
        let copy = socket.try_clone()?;
        TokioRuntime.wrap_udp_socket(socket).or_else(|error| {
            log::info!("using a plain network socket, because of: {error}");
            PlainSocket::wrap(copy)
        })
    }

    fn now(&self) -> Instant {
        TokioRuntime.now()
    }
}

#[derive(Debug)]
pub struct PlainSocket(UdpSocket);

impl PlainSocket {
    pub fn wrap(socket: std::net::UdpSocket) -> io::Result<Arc<dyn AsyncUdpSocket>> {
        socket.set_nonblocking(true)?;
        Ok(Arc::new(Self(UdpSocket::from_std(socket)?)))
    }
}

const WINDOWS_PACKET_TOO_LONG: i32 = 10040;

fn is_harmless(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::ConnectionReset
        || (cfg!(windows) && error.raw_os_error() == Some(WINDOWS_PACKET_TOO_LONG))
}

#[derive(Debug)]
struct Writable(Arc<PlainSocket>);

impl UdpPoller for Writable {
    fn poll_writable(self: Pin<&mut Self>, context: &mut Context) -> Poll<io::Result<()>> {
        self.0.0.poll_send_ready(context)
    }
}

impl AsyncUdpSocket for PlainSocket {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        Box::pin(Writable(self))
    }

    fn try_send(&self, transmit: &Transmit) -> io::Result<()> {
        match self.0.try_send_to(transmit.contents, transmit.destination) {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Err(error),
            Err(error) => {
                log::debug!("a packet could not be sent: {error}");
                Ok(())
            }
            Ok(_) => Ok(()),
        }
    }

    fn poll_recv(
        &self,
        context: &mut Context,
        buffers: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        let mut buffer = ReadBuf::new(&mut buffers[0]);
        let from = loop {
            match ready!(self.0.poll_recv_from(context, &mut buffer)) {
                Err(error) if is_harmless(&error) => {}
                result => break result?,
            }
        };
        meta[0] = RecvMeta::default();
        meta[0].addr = from;
        meta[0].len = buffer.filled().len();
        meta[0].stride = meta[0].len;
        Poll::Ready(Ok(1))
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.0.local_addr()
    }

    fn may_fragment(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn plain_sockets_send_and_receive() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let bind = || {
                let socket = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
                PlainSocket::wrap(socket).unwrap()
            };
            let (a, b) = (bind(), bind());
            let transmit = Transmit {
                destination: b.local_addr().unwrap(),
                ecn: None,
                contents: b"hello",
                segment_size: None,
                src_ip: None,
            };
            let mut poller = a.clone().create_io_poller();
            std::future::poll_fn(|context| poller.as_mut().poll_writable(context))
                .await
                .unwrap();
            a.try_send(&transmit).unwrap();
            let mut bytes = [0; 2000];
            let mut meta = [RecvMeta::default()];
            let count = std::future::poll_fn(|context| {
                b.poll_recv(context, &mut [IoSliceMut::new(&mut bytes)], &mut meta)
            })
            .await
            .unwrap();
            assert_eq!((count, meta[0].len, meta[0].stride), (1, 5, 5));
            assert_eq!(meta[0].addr, a.local_addr().unwrap());
            assert_eq!(&bytes[..5], b"hello");
        });
    }
}
