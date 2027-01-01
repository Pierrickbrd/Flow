//! A wrong match put right by hand: TMDB searched on the server's behalf, and the work it
//! gives written where the background pass never writes over it.

use axum::{
    Json,
    extract::{self, Query, Request, State, rejection::QueryRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use super::{App, BODY_WAIT, failure, find, no_such_video, object_in, stored};
use crate::{
    document::candidates,
    library::is_identifier,
    matching::{Kind, is_work_of, names_of, work_id},
    store::{Store, StoreError},
    tmdb::FRENCH,
};

/// A title is far shorter.
const QUERY_CHARS: usize = 200;
/// Each is a request to TMDB, on a thread of its own: past these, a search is refused rather
/// than queued.
static SEARCHES: Semaphore = Semaphore::const_new(2);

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
        let title = sought.q.trim().to_owned();
        let fits = (1..=QUERY_CHARS).contains(&title.chars().count());
        Kind::parse(&sought.kind).filter(|_| fits).zip(Some(title))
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
        tmdb.search(kind, &title, None, FRENCH, 1)
    });
    let answer = asked
        .await
        .map_err(StoreError::from)
        .and_then(|answer| answer.map_err(StoreError::from));
    match answer {
        Ok(answer) => Json(json!({"results": results(kind, &answer)})).into_response(),
        Err(error) => {
            (app.log)(&format!("the search failed: {error}"));
            failure(
                StatusCode::SERVICE_UNAVAILABLE,
                "TMDB cannot be searched now",
            )
        }
    }
}

fn results(kind: Kind, answer: &Value) -> Vec<Value> {
    candidates(answer)
        .into_iter()
        .map(|found| {
            json!({
                "work": work_id(kind, found.id),
                "title": found.title,
                "originalTitle": found.original_title,
                "year": found.year,
            })
        })
        .collect()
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
