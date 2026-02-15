//! This module defines the main application state and router for the API server.
//! It organizes error handling, request handlers, and shared types, and provides
//! a function to construct the Axum router with all API routes and shared state.
//!
//! Shared application state containing the API instance.
//! #[derive(Clone)]
//! pub struct AppState {
//!     pub api: Arc<Api>,
//! }
//!
//! Constructs the Axum router with all API routes and shared application state.
//!
//! # Arguments
//! * `state` - An `Arc<AppState>` containing shared resources for request handlers.
//!
//! # Returns
//! A configured `Router` with health check, model listing, and chat completion endpoints.
//! pub fn router(state: Arc<AppState>) -> Router { ... }
pub mod error;
pub mod handlers;
pub mod types;

use crate::api::Api;
use axum::{routing::get, routing::post, Router};
use std::sync::Arc;

/// Shared application state containing a reference-counted API instance.
///
/// The `AppState` struct is used to store global state for the application,
/// specifically an `Arc`-wrapped `Api` object, allowing safe concurrent access
/// across threads or async tasks.
///
/// # Fields
/// - `api`: A thread-safe, reference-counted pointer to the application's `Api` instance.
/// #[derive(Clone)]
/// pub struct AppState {
///     pub api: Arc<Api>,
/// }
#[derive(Clone)]
pub struct AppState {
    pub api: Arc<Api>,
}

/// Creates and configures the application's HTTP router with the provided shared application state.
///
/// The router defines the following routes:
/// - `GET /health`: Health check endpoint.
/// - `GET /v1/models`: Retrieves available models.
/// - `POST /v1/chat/completions`: Handles chat completion requests.
/// The shared `AppState` is attached to all routes.
///
/// # Arguments
/// * `state` - An `Arc<AppState>` containing shared application state.
///
/// # Returns
/// A configured `Router` instance.
pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(handlers::health))
        .route("/v1/models", get(handlers::v1_models))
        .route("/v1/chat/completions", post(handlers::v1_chat_completions))
        .with_state(state)
}
