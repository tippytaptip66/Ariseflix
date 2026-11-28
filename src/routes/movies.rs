use crate::services::movie_service;
use crate::state::AppState;
use crate::views_engine::render_ejs_file;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{Html, Json};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct ListParams {
    pub category: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Deserialize)]
pub struct SearchParams {
    pub q: Option<String>,
}

pub async fn page_home(State(state): State<AppState>) -> Result<Html<String>, StatusCode> {
    let movies = movie_service::list_movies(&state.db, None, 24, 0, true)
        .await
        .unwrap_or_default();
    let categories = movie_service::list_categories(&state.db)
        .await
        .unwrap_or_default();
    let featured = movies.first().cloned();
    let html = render_ejs_file(
        "home.ejs",
        &json!({
            "pageTitle": "AriseFlix — Private Cloud Streaming",
            "featured": featured,
            "hasFeatured": featured.is_some(),
            "movies": movies,
            "categories": categories,
        }),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Html(html))
}

pub async fn page_movies(
    State(state): State<AppState>,
    Query(params): Query<ListParams>,
) -> Result<Html<String>, StatusCode> {
    let movies = movie_service::list_movies(
        &state.db,
        params.category.as_deref(),
        params.limit.unwrap_or(60),
        params.offset.unwrap_or(0),
        true,
    )
    .await
    .unwrap_or_default();
    let categories = movie_service::list_categories(&state.db)
        .await
        .unwrap_or_default();
    let html = render_ejs_file(
        "movies.ejs",
        &json!({
            "pageTitle": "AriseFlix — Browse Movies",
            "selectedCategory": params.category.unwrap_or_else(|| "All".to_string()),
            "movies": movies,
            "categories": categories,
        }),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Html(html))
}

pub async fn page_movie_details(
    Path(id): Path<i64>,
    State(state): State<AppState>,
) -> Result<Html<String>, StatusCode> {
    let movie = movie_service::get_published_movie_by_id(&state.db, id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let size_gb = format!("{:.2} GB", movie.file_size as f64 / (1024.0 * 1024.0 * 1024.0));
    let html = render_ejs_file(
        "movie-details.ejs",
        &json!({
            "pageTitle": format!("{} — AriseFlix", movie.title),
            "movie": movie,
            "sizeGb": size_gb,
        }),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Html(html))
}

pub async fn page_watch(
    Path(id): Path<i64>,
    State(state): State<AppState>,
) -> Result<Html<String>, StatusCode> {
    let movie = movie_service::get_published_movie_by_id(&state.db, id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let html = render_ejs_file(
        "watch.ejs",
        &json!({
            "pageTitle": format!("Watch {} — AriseFlix", movie.title),
            "movie": movie,
        }),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Html(html))
}

pub async fn api_list_movies(
    State(state): State<AppState>,
    Query(params): Query<ListParams>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let movies = movie_service::list_movies(
        &state.db,
        params.category.as_deref(),
        params.limit.unwrap_or(50).min(200),
        params.offset.unwrap_or(0).max(0),
        true,
    )
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "movies": movies })))
}

pub async fn api_get_movie(
    Path(id): Path<i64>,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let movie = movie_service::get_published_movie_by_id(&state.db, id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(json!({ "movie": movie })))
}

pub async fn api_search_movies(
    State(state): State<AppState>,
    Query(params): Query<SearchParams>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let q = params.q.unwrap_or_default();
    let movies = movie_service::search_movies(&state.db, &q)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "movies": movies })))
}

pub async fn api_list_categories(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let categories = movie_service::list_categories(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "categories": categories })))
}
