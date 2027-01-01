//! A wrong match put right by hand: TMDB searched on the server's behalf, and the work it
//! gives written where the background pass never writes over it.

use std::io;

use axum::{
    Json,
    extract::{self, Query, Request, State, rejection::QueryRejection},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use super::{
    About, App, BODY_WAIT, WAIT, blocking, failure, find, no_such_video, object_in, stored,
};
use crate::{
    document::candidates,
    library::is_identifier,
    matching::{Candidate, Kind, is_work_of, names_of, work_id},
    store::{Store, StoreError},
    tmdb::{self, FRENCH},
};

/// A title is far shorter.
const QUERY_CHARS: usize = 200;
/// Each is a request to TMDB, on a thread of its own: past these, a search is refused rather
/// than queued.
static SEARCHES: Semaphore = Semaphore::const_new(2);

/// A page of results shows twenty posters: past these, the others wait.
static POSTERS: Semaphore = Semaphore::const_new(4);
const TMDB: About = About {
    name: "TMDB",
    failed: |_| "TMDB cannot give this image now",
};

/// The title sought, unless there is none or it is too long.
pub(super) fn title_in(q: &str) -> Option<&str> {
    Some(q.trim()).filter(|title| (1..=QUERY_CHARS).contains(&title.chars().count()))
}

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

/// The poster of a recent search, small and not kept. None for any other name: the server
/// fetches nothing a caller makes up.
pub(super) async fn relayed(app: &App, name: String) -> Option<Response> {
    let tmdb = app.tmdb.clone().filter(|tmdb| tmdb.offered(&name))?;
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

/// What came of a correction.
enum Corrected {
    Done,
    /// The video left the list meanwhile.
    Gone,
    Unrecognised,
    WrongWork,
}

/// `{"work": "tv-123"}`, or `{"work": null}` for none: for the film, or for every episode of
/// the series.
pub(super) async fn work(
    State(app): State<App>,
    extract::Path(id): extract::Path<String>,
    request: Request,
) -> Response {
    const NOT_ONE: &str = "a correction is {\"work\": \"movie-<id>\" or \"tv-<id>\" or null}";
    let object = match object_in(BODY_WAIT, request, NOT_ONE).await {
        Ok(object) => object,
        Err(answer) => return answer,
    };
    // Absent is not null: a misspelt field must not erase a match.
    let work = match object.get("work") {
        Some(Value::Null) => None,
        Some(Value::String(work)) => Some(work.clone()),
        _ => return failure(StatusCode::BAD_REQUEST, NOT_ONE),
    };
    if !is_identifier(&id) {
        return no_such_video();
    }
    match find(&app, id.clone()).await {
        Ok(Some(_)) => {}
        Ok(None) => return no_such_video(),
        Err(answer) => return answer,
    }
    match stored(&app, move |store| correct(store, &id, work.as_deref())).await {
        Ok(Corrected::Done) => {
            // The work is fetched now.
            app.wake();
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(Corrected::Gone) => no_such_video(),
        Ok(Corrected::Unrecognised) => failure(
            StatusCode::CONFLICT,
            "the name of this video was not recognised: rename the file first",
        ),
        Ok(Corrected::WrongWork) => failure(
            StatusCode::BAD_REQUEST,
            "a film takes movie-<id>, an episode tv-<id>",
        ),
        Err(answer) => answer,
    }
}

fn correct(store: &Store, id: &str, work: Option<&str>) -> Result<Corrected, StoreError> {
    let Some(path) = store.path(id)? else {
        return Ok(Corrected::Gone);
    };
    // Among all the paths: an episode without an identifier takes its series' one.
    let paths = store.present_paths()?;
    let names = names_of(paths.iter().map(|path| path.as_path()));
    let mine = paths.iter().position(|other| *other == path);
    let Some(name) = mine.and_then(|mine| names[mine].as_ref()) else {
        return Ok(Corrected::Unrecognised);
    };
    if work.is_some_and(|work| !is_work_of(name.kind, work)) {
        return Ok(Corrected::WrongWork);
    }
    store.correct(name, work, &names)?;
    Ok(Corrected::Done)
}
