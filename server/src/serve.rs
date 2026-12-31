//! The connections: who is accepted, and how long one may say nothing.

use std::{future::Future, io, sync::Arc, time::Duration};

use axum::Router;
use hyper::server::conn::http1;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    server::graceful::GracefulShutdown,
    service::TowerToHyperService,
};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::Semaphore,
};

pub struct Limits {
    /// For the headers of a request to arrive, those of a next one on a kept connection
    /// included. hyper starts it once the last answer has left its buffer.
    // shortcut: what has left it may still sit in the system's own, a few megabytes at most: a
    // player paused that close to the end is cut in the end. To lift if one is seen to be.
    pub header_timeout: Duration,
    /// At once. The others wait.
    pub connections: usize,
    /// After a failed accept.
    pub accept_pause: Duration,
}

pub trait Accept {
    fn accept(&self) -> impl Future<Output = io::Result<TcpStream>> + Send;
}

impl Accept for TcpListener {
    async fn accept(&self) -> io::Result<TcpStream> {
        let (stream, _) = TcpListener::accept(self).await?;
        // Otherwise a small answer waits 40 ms, its body for the caller to acknowledge its
        // headers: at each jump in a film. Refused, it is only slower.
        let _ = stream.set_nodelay(true);
        Ok(stream)
    }
}

/// Whether an accept failed for that caller alone, gone or out of reach (Linux reports there
/// what the network said of it): the next one may be there already. Not every such error is
/// here: one left out only costs a pause.
fn is_the_callers(kind: io::ErrorKind) -> bool {
    matches!(
        kind,
        io::ErrorKind::ConnectionAborted
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::HostUnreachable
            | io::ErrorKind::NetworkDown
            | io::ErrorKind::NetworkUnreachable
    )
}

/// Answers on the connections `listener` accepts until `stop`, then lets those under way end.
pub async fn serve(
    listener: impl Accept,
    router: Router,
    limits: Limits,
    log: fn(&str),
    stop: impl Future<Output = ()>,
) {
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(limits.header_timeout);
    let places = Arc::new(Semaphore::new(limits.connections));
    let connections = GracefulShutdown::new();
    let accepting = async {
        loop {
            // Before accepting: a connection too many stays in the system's queue.
            let place = places.clone().acquire_owned().await.expect("never closed");
            let stream = match listener.accept().await {
                Ok(stream) => stream,
                Err(error) if is_the_callers(error.kind()) => continue,
                // Out of file descriptors, most likely: connections have to end first.
                Err(error) => {
                    log(&format!("cannot accept a connection: {error}"));
                    tokio::time::sleep(limits.accept_pause).await;
                    continue;
                }
            };
            let connection = connections.watch(http.serve_connection(
                TokioIo::new(stream),
                TowerToHyperService::new(router.clone()),
            ));
            tokio::spawn(async move {
                let _place = place;
                // A caller that goes or says nothing for too long is no news.
                let _ = connection.await;
            });
        }
    };
    tokio::select! {
        () = accepting => {}
        () = stop => {}
    }
    drop(listener);
    connections.shutdown().await;
}
