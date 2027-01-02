//! A wrong match put right by hand, written where the background pass never writes over it.

use axum::{
    extract::{self, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::Value;
use tokio::sync::Semaphore;

use super::{App, BODY_WAIT, STORE, apart, failure, find, no_such_video, object_in, stored};
use crate::{
    library::is_identifier,
    matching::{is_work_of, names_of},
    store::{Store, StoreError},
};

/// Corrections go one at a time, in the order they came: one held up by a slow disk would
/// otherwise be written over a later one.
static IN_TURN: Semaphore = Semaphore::const_new(1);
/// Those under way or waiting their turn, in tasks of their own: apart from the positions, which
/// they would otherwise have refused.
static CORRECTIONS: Semaphore = Semaphore::const_new(8);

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
    apart(&CORRECTIONS, find_and_correct(app, id, work)).await
}

async fn find_and_correct(app: App, id: String, work: Option<String>) -> Response {
    let _turn = IN_TURN.acquire().await.expect("never closed");
    match find(&app, id.clone()).await {
        Ok(Some(_)) => {}
        Ok(None) => return no_such_video(),
        Err(answer) => return answer,
    }
    let corrected = move |store: &Store| correct(store, &id, work.as_deref());
    match stored(&STORE, &app, corrected).await {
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
