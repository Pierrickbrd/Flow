//! The home page, read as the grids are.

use axum::{
    extract::{Query, State, rejection::QueryRejection},
    response::Response,
};

use super::{
    App,
    works::{Within, present, within},
};
use crate::view::home::home;

pub(super) async fn page(
    State(app): State<App>,
    asked: Result<Query<Within>, QueryRejection>,
) -> Response {
    within(app, asked, |store, category| {
        let (works, alone) = present(store, category)?;
        Ok(home(works, &alone, &store.credits()?, category))
    })
    .await
}
