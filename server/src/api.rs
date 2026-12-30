//! The routes of `contract/openapi.yaml`.

use std::{io, sync::Arc};

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::json;
use tokio::sync::Semaphore;

use crate::library::Library;

#[derive(Clone)]
pub struct App {
    pub library: Arc<Library>,
    /// Writes what the caller is not told. Given by `main`, the only one that prints.
    pub log: fn(&str),
}

/// A reading of the folder holds every name of it in memory: however many ask, only so many
/// go on at once, the others wait.
const WALKS_AT_ONCE: usize = 2;
static WALKS: Semaphore = Semaphore::const_new(WALKS_AT_ONCE);

pub fn router(app: App) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/videos", get(videos))
        .with_state(app)
}

async fn health() -> impl IntoResponse {
    Json(json!({"status": "ok", "version": crate::VERSION}))
}

async fn videos(State(app): State<App>) -> Response {
    match blocking(&WALKS, app.log, move || app.library.videos()).await {
        Ok(listing) => Json(listing).into_response(),
        Err(answer) => answer,
    }
}

/// Runs a reading of the disk off the asynchronous threads. The error is the answer to give:
/// 503 when the disk cannot be read, 500 when the reading itself broke down.
async fn blocking<T: Send + 'static>(
    places: &'static Semaphore,
    log: fn(&str),
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<T, Response> {
    let place = places.acquire().await.expect("never closed");
    // The place goes with the reading: a caller that leaves does not stop it.
    let reading = tokio::task::spawn_blocking(move || {
        let _place = place;
        work()
    });
    let (status, sentence, cause) = match reading.await {
        Ok(Ok(value)) => return Ok(value),
        Ok(Err(error)) => (
            StatusCode::SERVICE_UNAVAILABLE,
            unreadable(error.kind()),
            error.to_string(),
        ),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "the server failed while reading",
            error.to_string(),
        ),
    };
    log(&cause);
    Err(failure(status, sentence))
}

/// What the caller is told: a sentence of ours, never the system's.
fn unreadable(kind: io::ErrorKind) -> &'static str {
    match kind {
        io::ErrorKind::NotFound => "the media folder was not found or is empty",
        io::ErrorKind::PermissionDenied => "permission to read the media folder was denied",
        _ => "the media folder cannot be read",
    }
}

fn failure(status: StatusCode, error: &str) -> Response {
    (status, Json(json!({"error": error}))).into_response()
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            atomic::{AtomicUsize, Ordering},
            mpsc,
        },
        thread,
        time::Duration,
    };

    use axum::body::to_bytes;
    use tokio::sync::oneshot;

    use super::*;

    // Here and not in tests/: no request can make the library panic, nor be sure of being
    // denied, as root reads everything.
    #[tokio::test]
    async fn a_reading_that_panics_answers_500() {
        let answer = blocking(
            &WALKS,
            |_| {},
            || -> io::Result<()> { panic!("on purpose") },
        )
        .await
        .unwrap_err();

        assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let body = to_bytes(answer.into_body(), 1024).await.unwrap();
        assert_eq!(
            body,
            r#"{"error":"the server failed while reading"}"#.as_bytes()
        );
    }

    #[tokio::test]
    async fn no_more_than_two_readings_go_on_at_once() {
        static TWO: Semaphore = Semaphore::const_new(WALKS_AT_ONCE);
        static NOW: AtomicUsize = AtomicUsize::new(0);
        static MOST: AtomicUsize = AtomicUsize::new(0);
        let read = || {
            MOST.fetch_max(NOW.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(50));
            NOW.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        };

        let readings: Vec<_> = (0..6)
            .map(|_| tokio::spawn(blocking(&TWO, |_| {}, read)))
            .collect();
        for reading in readings {
            reading.await.unwrap().unwrap();
        }

        assert_eq!(MOST.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_caller_gone_leaves_its_place_taken_until_the_reading_ends() {
        static ONE: Semaphore = Semaphore::const_new(1);
        let (started, has_started) = oneshot::channel();
        let (end, ended) = mpsc::channel::<()>();
        let caller = tokio::spawn(blocking(
            &ONE,
            |_| {},
            move || {
                started.send(()).unwrap();
                ended.recv().unwrap();
                Ok(())
            },
        ));
        has_started.await.unwrap();

        caller.abort();
        assert!(caller.await.unwrap_err().is_cancelled());

        assert_eq!(ONE.available_permits(), 0);
        end.send(()).unwrap();
        let _free_again = ONE.acquire().await.unwrap();
    }

    #[test]
    fn each_reason_has_its_sentence() {
        assert_eq!(
            unreadable(io::ErrorKind::PermissionDenied),
            "permission to read the media folder was denied"
        );
        assert_eq!(
            unreadable(io::ErrorKind::NotADirectory),
            "the media folder cannot be read"
        );
    }
}
