//! The works and their images: read from the database and the images folder, TMDB is never
//! asked from here.

use std::collections::BTreeSet;

use axum::{
    Json,
    extract::{self, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use super::{App, WAIT, no_such, send, stored};
use crate::{
    document::{Category, Document},
    matching::folded,
    store::{Store, StoreError, Stored},
    view::{self, File, Page},
};

/// The works of the videos there are, sorted by title.
pub(super) async fn list(State(app): State<App>) -> Response {
    match stored(&app, of_the_videos).await {
        Ok(works) => Json(json!({"works": works})).into_response(),
        Err(answer) => answer,
    }
}

fn of_the_videos(store: &Store) -> Result<Vec<Value>, StoreError> {
    let paths = store.present_paths()?;
    let videos = store.works_of(paths.iter().map(|path| path.as_path()))?;
    let ids: BTreeSet<String> = videos.into_iter().flatten().map(|(id, _)| id).collect();
    let mut works = Vec::new();
    for id in ids {
        if let Some(Stored {
            category, document, ..
        }) = store.work(&id)?
        {
            works.push((id, category, document));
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
    match stored(&app, move |store| whole(store, id)).await {
        Ok(Some(page)) => Json(page).into_response(),
        Ok(None) => no_such("work"),
        Err(answer) => answer,
    }
}

fn whole(store: &Store, id: String) -> Result<Option<Page>, StoreError> {
    let Some(Stored {
        category, document, ..
    }) = store.work(&id)?
    else {
        return Ok(None);
    };
    let files = store.files()?;
    let works = store.works_of(files.iter().map(|file| file.path.as_path()))?;
    let files: Vec<File> = files
        .into_iter()
        .zip(works)
        .filter(|(_, work)| work.as_ref().is_some_and(|(work, _)| *work == id))
        .map(|(file, _)| file)
        .collect();
    let credits = store.credits()?;
    Ok(Some(view::page(id, category, document, &files, &credits)))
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
    if answer.status() == StatusCode::NOT_FOUND {
        app.wake();
    }
    answer
}
