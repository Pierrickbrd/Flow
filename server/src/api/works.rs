//! The works and their images: read from the database and the images folder, TMDB is never
//! asked from here.

use std::collections::BTreeSet;

use axum::{
    Json,
    extract::{self, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::{Value, json};

use super::{App, WAIT, no_such, send, stored};
use crate::{
    document::{Category, Document},
    matching::{folded, names_of},
    store::{Store, StoreError, Stored},
};

#[derive(Serialize)]
struct Work {
    id: String,
    category: &'static str,
    #[serde(flatten)]
    document: Document,
}

/// The works of the videos there are, sorted by title.
pub(super) async fn list(State(app): State<App>) -> Response {
    match stored(&app, of_the_videos).await {
        Ok(works) => Json(json!({"works": works})).into_response(),
        Err(answer) => answer,
    }
}

fn of_the_videos(store: &Store) -> Result<Vec<Value>, StoreError> {
    let classified = store.classified()?;
    let paths = store.present_paths()?;
    let names = names_of(paths.iter().map(|path| path.as_path()));
    let ids: BTreeSet<&str> = names
        .iter()
        .flatten()
        .filter_map(|name| Some(classified.get(name)?.0.as_str()))
        .collect();
    let mut works = Vec::new();
    for id in ids {
        if let Some(Stored {
            category, document, ..
        }) = store.work(id)?
        {
            works.push((id.to_owned(), category, document));
        }
    }
    works.sort_by_cached_key(|(id, _, document)| (folded(&document.title), id.clone()));
    Ok(works.into_iter().map(summary).collect())
}

fn summary((id, category, document): (String, Category, Document)) -> Value {
    json!({
        "id": id,
        "category": category.as_str(),
        "title": document.title,
        "originalTitle": document.original_title,
        "originalLanguage": document.original_language,
        "year": document.year,
        "poster": document.poster,
    })
}

pub(super) async fn one(
    State(app): State<App>,
    extract::Path(id): extract::Path<String>,
) -> Response {
    let sought = id.clone();
    match stored(&app, move |store| store.work(&sought)).await {
        Ok(Some(Stored {
            category, document, ..
        })) => Json(Work {
            id,
            category: category.as_str(),
            document,
        })
        .into_response(),
        Ok(None) => no_such("work"),
        Err(answer) => answer,
    }
}

/// One that is missing is fetched by the next pass, which is asked for.
pub(super) async fn image(
    State(app): State<App>,
    extract::Path(name): extract::Path<String>,
    request: Request,
) -> Response {
    let Some(path) = app.images.path(&name) else {
        return no_such("image");
    };
    let answer = send(app.log, WAIT, "image", &path, request).await;
    if answer.status() == StatusCode::NOT_FOUND
        && let Some(wake) = &app.wake
    {
        let _ = wake.try_send(());
    }
    answer
}
