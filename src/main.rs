mod api;
mod http;
mod util;

use api::{Api, ApiConfig};
use http::AppState;
use log::info;
use std::sync::Arc;

/// Asynchronous entry point for the application.
///
/// Initializes logging, application state, and API configuration, then starts an HTTP server
/// listening on 127.0.0.1:4612 using Axum. Returns a Result indicating success or any error encountered during startup.
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    util::init();

    let state = Arc::new(AppState {
        api: Arc::new(Api::new(ApiConfig::default())?),
    });
    let app = http::router(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:4612").await?;
    info!("api.server listening=127.0.0.1:4612");
    axum::serve(listener, app).await?;
    Ok(())
}
