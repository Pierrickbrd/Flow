//! TMDB searched on the server's behalf, and the posters of what it finds.

use std::io;

use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use super::{About, App, LIBRARY, WAIT, blocking, failure, stored, title_in};
use crate::{
    document::candidates,
    matching::{Candidate, Kind, work_id},
    store::StoreError,
    tmdb::{self, FRENCH},
};

/// Each is a request to TMDB, on a thread of its own: past these, a search is refused rather
/// than queued.
static SEARCHES: Semaphore = Semaphore::const_new(2);
/// A page of results shows twenty posters: past these, the others wait.
static POSTERS: Semaphore = Semaphore::const_new(4);
const TMDB: About = About {
    name: "TMDB",
    failed: |_| "TMDB cannot give this image now",
};

#[derive(Deserialize)]
pub(super) struct Sought {
    #[serde(rename = "type")]
    kind: String,
    q: String,
}

/// The first page of what TMDB finds.
pub(super) async fn search(
    State(app): State<App>,
    sought: Result<Query<Sought>, QueryRejection>,
) -> Response {
    let sought = sought.ok().and_then(|Query(sought)| {
        Kind::parse(&sought.kind).zip(title_in(&sought.q).map(str::to_owned))
    });
    let Some((kind, title)) = sought else {
        return failure(
            StatusCode::BAD_REQUEST,
            "a search is type=movie or type=tv, and q of 1 to 200 characters",
        );
    };
    let Some(tmdb) = app.tmdb.clone() else {
        // Says "TMDB token": the client tells it from an outage by that.
        return failure(
            StatusCode::SERVICE_UNAVAILABLE,
            "the server has no TMDB token: nothing can be searched",
        );
    };
    let Ok(place) = SEARCHES.try_acquire() else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "too many searches at once");
    };
    // The place goes with the request, which ends by itself: TMDB has 30 seconds.
    let asked = tokio::task::spawn_blocking(move || {
        let _place = place;
        let found = candidates(&tmdb.search(kind, &title, None, FRENCH, 1)?);
        tmdb.offer(found.iter().filter_map(|found| found.poster.as_deref()));
        Ok::<_, tmdb::Error>(found)
    });
    let answer = asked
        .await
        .map_err(StoreError::from)
        .and_then(|answer| answer.map_err(StoreError::from));
    match answer {
        Ok(found) => Json(json!({"results": results(kind, found)})).into_response(),
        Err(error) => {
            (app.log)(&format!("the search failed: {error}"));
            failure(
                StatusCode::SERVICE_UNAVAILABLE,
                "TMDB cannot be searched now",
            )
        }
    }
}

fn results(kind: Kind, found: Vec<Candidate>) -> Vec<Value> {
    (found.into_iter())
        .map(|found| {
            json!({
                "work": work_id(kind, found.id),
                "title": found.title,
                "originalTitle": found.original_title,
                "year": found.year,
                "overview": found.overview,
                "poster": found.poster,
            })
        })
        .collect()
}

/// The poster of a recent search, small and not kept. None for any other name, as the server
/// fetches nothing a caller makes up, and for one of the library: the larger image that comes
/// has the same name, and a screen that was given this one would stay with it.
pub(super) async fn relayed(app: &App, name: String) -> Option<Response> {
    let tmdb = app.tmdb.clone().filter(|tmdb| tmdb.offered(&name))?;
    let sought = name.clone();
    match stored(&LIBRARY, app, move |store| store.shows(&sought)).await {
        Ok(false) => {}
        Ok(true) => return None,
        Err(answer) => return Some(answer),
    }
    let fetch = move || {
        let poster = tmdb.poster(&name).map_err(io::Error::other)?;
        let kind = type_of(&poster).ok_or_else(|| io::Error::other("TMDB sent no image"))?;
        Ok((kind, poster))
    };
    let answer = blocking(&POSTERS, &TMDB, WAIT, app.log, fetch).await;
    Some(match answer {
        Ok((kind, poster)) => {
            // Once its work is kept, the same name is a larger image.
            let headers = [
                (header::CONTENT_TYPE, kind),
                (header::CACHE_CONTROL, "no-store"),
            ];
            (headers, poster).into_response()
        }
        Err(answer) => answer,
    })
}

/// By its first bytes, whatever its name or TMDB says: nothing else is relayed.
fn type_of(image: &[u8]) -> Option<&'static str> {
    if image.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if image.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else {
        None
    }
}
