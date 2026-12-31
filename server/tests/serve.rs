//! What a connection is given, and how many there are at once.

use std::{
    io::{self, ErrorKind, Read, Write},
    net::{SocketAddr, TcpStream},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{Router, routing::get};
use flow_server::serve::{Accept, Limits, serve};
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle};

/// Long enough for a request to arrive on a loaded machine.
const SHORT: Duration = Duration::from_secs(1);
/// Far more than the sockets and the server's own buffer hold.
const BIG: usize = 64 << 20;

fn limits(header_timeout: Duration, connections: usize) -> Limits {
    Limits {
        header_timeout,
        connections,
        accept_pause: SHORT,
    }
}

fn unheard(_: &str) {}

struct Server {
    address: SocketAddr,
    stop: oneshot::Sender<()>,
    served: JoinHandle<()>,
}

async fn listening() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    (listener, address)
}

fn run(
    listener: impl Accept + Send + Sync + 'static,
    address: SocketAddr,
    limits: Limits,
    log: fn(&str),
) -> Server {
    let router = Router::new()
        .route("/small", get(|| async { "ok" }))
        .route("/big", get(|| async { vec![b'x'; BIG] }));
    let (stop, stopped) = oneshot::channel();
    let served = tokio::spawn(serve(listener, router, limits, log, async {
        let _ = stopped.await;
    }));
    Server {
        address,
        stop,
        served,
    }
}

async fn server(header_timeout: Duration, connections: usize) -> Server {
    let (listener, address) = listening().await;
    run(
        listener,
        address,
        limits(header_timeout, connections),
        unheard,
    )
}

fn connect(address: SocketAddr, sent: &str) -> TcpStream {
    let mut stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream.write_all(sent.as_bytes()).unwrap();
    stream
}

/// All that comes until the server closes. Panics if it does not.
fn until_closed(mut stream: TcpStream) -> Vec<u8> {
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    answer
}

const REQUEST: &str = "GET /small HTTP/1.1\r\nHost: localhost\r\n\r\n";

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_whose_headers_never_end_is_closed() {
    let server = server(SHORT, 2).await;

    for sent in ["", "GET /sm"] {
        assert_eq!(until_closed(connect(server.address, sent)), b"", "{sent}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_left_idle_after_an_answer_is_closed() {
    let server = server(SHORT, 2).await;

    let answer = until_closed(connect(server.address, REQUEST));

    assert!(answer.ends_with(b"\r\n\r\nok"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_to_a_paused_player_is_not_cut() {
    let server = server(SHORT, 2).await;
    let stream = connect(
        server.address,
        "GET /big HTTP/1.1\r\nHost: localhost\r\n\r\n",
    );

    tokio::time::sleep(SHORT * 3).await;
    let answer = until_closed(stream);

    let body = answer
        .iter()
        .rev()
        .take_while(|byte| **byte == b'x')
        .count();
    assert_eq!(body, BIG);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_too_many_waits_for_a_place() {
    let server = server(Duration::from_secs(60), 1).await;
    let first = connect(server.address, "");
    let mut second = connect(server.address, REQUEST);
    second.set_read_timeout(Some(SHORT * 2)).unwrap();
    let mut start = [0; 12];

    let waiting = second.read(&mut start).unwrap_err();
    drop(first);
    second
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    second.read_exact(&mut start).unwrap();

    assert_eq!(waiting.kind(), ErrorKind::WouldBlock);
    assert_eq!(&start, b"HTTP/1.1 200");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_closes_the_port_and_the_idle_connections_even_when_full() {
    let server = server(Duration::from_secs(60), 1).await;
    let mut idle = connect(server.address, REQUEST);
    idle.read_exact(&mut [0; 12]).unwrap();

    server.stop.send(()).unwrap();
    server.served.await.unwrap();

    until_closed(idle);
    assert!(TcpStream::connect(server.address).is_err());
}

#[tokio::test]
async fn an_accepted_connection_sends_without_waiting_to_fill_a_packet() {
    let (listener, address) = listening().await;
    let _caller = connect(address, "");

    let accepted = Accept::accept(&listener).await.unwrap();

    assert!(accepted.nodelay().unwrap());
}

/// Fails as told before it accepts for real.
struct Failing {
    listener: TcpListener,
    errors: Mutex<Vec<ErrorKind>>,
}

impl Accept for Failing {
    async fn accept(&self) -> io::Result<tokio::net::TcpStream> {
        let error = self.errors.lock().unwrap().pop();
        match error {
            Some(kind) => Err(kind.into()),
            None => Accept::accept(&self.listener).await,
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_accept_is_logged_and_waited_out() {
    static LOGGED: AtomicUsize = AtomicUsize::new(0);
    let (listener, address) = listening().await;
    // The callers' own errors are neither logged nor waited out.
    let errors = Mutex::new(vec![
        ErrorKind::Other,
        ErrorKind::Other,
        ErrorKind::ConnectionAborted,
        ErrorKind::ConnectionRefused,
        ErrorKind::ConnectionReset,
        ErrorKind::HostUnreachable,
        ErrorKind::NetworkDown,
        ErrorKind::NetworkUnreachable,
    ]);
    let since = Instant::now();
    let _server = run(
        Failing { listener, errors },
        address,
        limits(SHORT, 1),
        |_| {
            LOGGED.fetch_add(1, Ordering::SeqCst);
        },
    );

    let answer = until_closed(connect(address, REQUEST));

    assert!(answer.ends_with(b"ok"));
    assert!(since.elapsed() >= SHORT * 2);
    assert_eq!(LOGGED.load(Ordering::SeqCst), 2);
}
