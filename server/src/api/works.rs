//! The works and their images, read from the database and the images folder.

use std::{collections::BTreeMap, sync::Arc};

use axum::{
    Json,
    extract::{self, Query, Request, State, rejection::QueryRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};

use super::{App, LIBRARY, WAIT, failure, no_such, search::relayed, send, stored, title_in};
use crate::{
    document::Category,
    matching::name_as,
    store::{Store, StoreError, Stored},
    view::{
        self, File, Page,
        grid::{self, Asked, Found, Summary, Work},
    },
};

#[derive(Serialize)]
struct Shown {
    works: Vec<Summary>,
    /// Only when a title is sought.
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<Vec<Found>>,
}

/// The works of the videos there are, those asked for; then, when a title is sought, the
/// videos without a work that have it.
pub(super) async fn list(
    State(app): State<App>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Response {
    let is_title = |asked: &Asked| (asked.q.as_deref()).is_none_or(|q| title_in(q).is_some());
    let Some(asked) = asked.ok().map(|Query(asked)| asked).filter(is_title) else {
        return failure(
            StatusCode::BAD_REQUEST,
            "works are asked by q of 1 to 200 characters, category, genre, year, unseen=true \
             and sort=title, added or year",
        );
    };
    let shown = move |store: &Store| {
        let (works, alone) = present(store, asked.category)?;
        Ok(Shown {
            works: grid::grid(works, &store.credits()?, &asked),
            files: grid::files(&alone, &asked),
        })
    };
    match stored(&LIBRARY, &app, shown).await {
        Ok(shown) => Json(shown).into_response(),
        Err(answer) => answer,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Within {
    category: Option<Category>,
}

pub(super) async fn filters(
    State(app): State<App>,
    asked: Result<Query<Within>, QueryRejection>,
) -> Response {
    within(app, asked, |store, category| {
        let (works, _) = present(store, category)?;
        Ok(grid::filters(works))
    })
    .await
}

/// What `read` finds in the category asked for, or in all.
pub(super) async fn within<T: Serialize + Send + 'static>(
    app: App,
    asked: Result<Query<Within>, QueryRejection>,
    read: fn(&Store, Option<Category>) -> Result<T, StoreError>,
) -> Response {
    let Ok(Query(Within { category })) = asked else {
        return failure(
            StatusCode::BAD_REQUEST,
            "this is asked by category=films, series or animes, or for all",
        );
    };
    match stored(&LIBRARY, &app, move |store| read(store, category)).await {
        Ok(found) => Json(found).into_response(),
        Err(answer) => answer,
    }
}

/// The works of the videos there are, each read once, those of another category left out; then
/// the videos that belong to no work, or to one that cannot be read back.
pub(super) fn present(
    store: &Store,
    asked: Option<Category>,
) -> Result<(Vec<Work>, Vec<File>), StoreError> {
    let suits = |_: &str, category| asked.is_none_or(|asked| asked == category);
    let (by_work, mut alone) = files_by_work(store, suits)?;
    let mut works = Vec::new();
    for (id, files) in by_work {
        if let Some(Stored {
            category, document, ..
        }) = store.work(&id)?
        {
            works.push(Work {
                id,
                category,
                document,
                files,
            });
        } else {
            alone.extend(files);
        }
    }
    Ok((works, alone))
}

type ByWork = BTreeMap<String, Vec<File>>;

/// The videos there are, by work, of the works that suit; then those of no work.
fn files_by_work(
    store: &Store,
    suits: impl Fn(&str, Category) -> bool,
) -> Result<(ByWork, Vec<File>), StoreError> {
    let files = store.files()?;
    let names = files.iter().map(|file| name_as(&file.path, &file.what));
    let works = store.works_of(names)?;
    let mut by_work = ByWork::new();
    let mut alone = Vec::new();
    for (file, work) in files.into_iter().zip(works) {
        match work {
            Some((id, category)) if suits(&id, category) => {
                by_work.entry(id).or_default().push(file);
            }
            Some(_) => {}
            None => alone.push(file),
        }
    }
    Ok((by_work, alone))
}

pub(super) async fn one(
    State(app): State<App>,
    extract::Path(id): extract::Path<String>,
) -> Response {
    match stored(&LIBRARY, &app, move |store| whole(store, id)).await {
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
    let (mut files, _) = files_by_work(store, |work, _| work == id)?;
    let files = files.remove(&id).unwrap_or_default();
    let credits = store.credits()?;
    let document = Arc::unwrap_or_clone(document);
    Ok(Some(view::page(id, category, document, &files, &credits)))
}

/// One that is missing is relayed when a search gave it, else fetched by the next pass, which
/// is asked for.
pub(super) async fn image(
    State(app): State<App>,
    extract::Path(name): extract::Path<String>,
    request: Request,
) -> Response {
    let Some(path) = app.images.path(&name) else {
        return no_such("image");
    };
    let answer = send(app.log, WAIT, "image", &path, request).await;
    if answer.status() != StatusCode::NOT_FOUND {
        return answer;
    }
    if let Some(poster) = relayed(&app, name).await {
        return poster;
    }
    app.wake();
    answer
}
