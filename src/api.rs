//! Provides an asynchronous API client for interacting with the Copilot service, supporting both standard and streaming chat requests.
//!
//! # Overview
//! The `Api` struct manages session configuration, client instantiation, and thread-safe startup logic. It exposes methods to list available models, send prompts for completion, and receive streamed responses. Logging is integrated for debugging and error tracking.
//!
//! # Methods
//! - `new(config: ApiConfig)`: Constructs a new API client with the given configuration.
//! - `list_models(&self)`: Asynchronously retrieves a list of available models.
//! - `ask(&self, prompt, model)`: Sends a prompt and returns the full response as a string.
//! - `ask_stream(&self, prompt, model)`: Sends a prompt and returns a channel receiver for streamed response events.
//! - `ensure_started(&self)`: Ensures the client is initialized before making requests (internal use).
//!
//! # Types
//! - `ApiConfig`: Holds client and session configuration.
//! - `StreamEvent`: Represents streaming response events (delta or done).
//! - `StreamItem`: Result type for streaming events, with error as a string.
//!
use copilot_sdk::{
    Client, ClientOptions, ConnectionState, ModelInfo, SessionConfig, SessionEventData,
};
use log::{debug, error, info, warn};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, Mutex};

const STREAM_EVENT_TIMEOUT: Duration = Duration::from_secs(60);
const LOG_PREVIEW_MAX_CHARS: usize = 240;

#[derive(Clone, Debug)]
pub struct ApiConfig {
    pub client_options: ClientOptions,
    pub session_config: SessionConfig,
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            client_options: ClientOptions::default(),
            session_config: SessionConfig::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum StreamEvent {
    Delta(String),
    Done,
}

pub type StreamItem = Result<StreamEvent, String>;

/// Represents the main API interface for interacting with the service.
///
/// # Fields
/// - `client`: Shared HTTP client instance used for making requests.
/// - `default_session_config`: Default configuration for new sessions.
/// - `start_lock`: Mutex to ensure thread-safe startup operations.
pub struct Api {
    client: Arc<Client>,
    default_session_config: SessionConfig,
    start_lock: Mutex<()>,
}

impl Api {
    pub fn new(config: ApiConfig) -> copilot_sdk::Result<Self> {
        let client = Client::new(config.client_options)?;
        Ok(Self {
            client: Arc::new(client),
            default_session_config: config.session_config,
            start_lock: Mutex::new(()),
        })
    }

    pub async fn list_models(&self) -> copilot_sdk::Result<Vec<ModelInfo>> {
        self.ensure_started().await?;
        self.client.list_models().await
    }

    pub async fn ask(
        &self,
        prompt: impl Into<String>,
        model: Option<String>,
    ) -> copilot_sdk::Result<String> {
        let prompt = prompt.into();
        self.ensure_started().await?;
        let config = self.session_config_for(model.clone());

        debug!(
            "chat.send stream=false model={} prompt={}",
            model.as_deref().unwrap_or("default"),
            preview(&prompt)
        );

        let session = self.client.create_session(config).await?;
        let result = session.send_and_collect(prompt, None).await;
        match &result {
            Ok(content) => info!("chat.recv stream=false content={}", preview(content)),
            Err(copilot_sdk::CopilotError::Timeout(d)) => {
                error!("chat.timeout stream=false timeout_secs={}", d.as_secs())
            }
            Err(e) => error!("chat.error stream=false err={}", e),
        }
        let _ = session.destroy().await;
        result
    }

    pub async fn ask_stream(
        &self,
        prompt: impl Into<String>,
        model: Option<String>,
    ) -> copilot_sdk::Result<mpsc::Receiver<StreamItem>> {
        let prompt = prompt.into();
        self.ensure_started().await?;
        let config = self.session_config_for(model.clone());

        debug!(
            "chat.send stream=true model={} prompt={}",
            model.as_deref().unwrap_or("default"),
            preview(&prompt)
        );

        let session = self.client.create_session(config).await?;
        let mut subscription = session.subscribe();
        session.send(prompt).await?;

        let (tx, rx) = mpsc::channel::<StreamItem>(64);

        tokio::spawn(async move {
            let mut emitted_non_empty_delta = false;
            let mut full_text = String::new();

            loop {
                match tokio::time::timeout(STREAM_EVENT_TIMEOUT, subscription.recv()).await {
                    Err(_) => {
                        error!(
                            "chat.timeout stream=true timeout_secs={}",
                            STREAM_EVENT_TIMEOUT.as_secs()
                        );
                        let _ = tx
                            .send(Err(format!(
                                "model timeout after {}s",
                                STREAM_EVENT_TIMEOUT.as_secs()
                            )))
                            .await;
                        break;
                    }
                    Ok(recv_result) => match recv_result {
                    Ok(event) => match event.data {
                        SessionEventData::AssistantMessageDelta(delta) => {
                            let delta_text = delta.delta_content;
                            if delta_text.is_empty() {
                                continue;
                            }
                            emitted_non_empty_delta = true;
                            full_text.push_str(&delta_text);
                            debug!("chat.recv.delta content={}", preview(&delta_text));
                            if tx.send(Ok(StreamEvent::Delta(delta_text))).await.is_err() {
                                break;
                            }
                        }
                        SessionEventData::AssistantMessage(msg) => {
                            // Fallback for runtimes that don't emit non-empty deltas.
                            if !emitted_non_empty_delta
                                && {
                                    let fallback = msg.content;
                                    if fallback.is_empty() {
                                        false
                                    } else {
                                    full_text.push_str(&fallback);
                                    debug!("chat.recv.delta content={}", preview(&fallback));
                                    tx.send(Ok(StreamEvent::Delta(fallback))).await.is_err()
                                    }
                                }
                            {
                                break;
                            }
                        }
                        SessionEventData::SessionError(err) => {
                            error!("chat.error stream=true err={}", err.message);
                            let _ = tx
                                .send(Err(format!("session error: {}", err.message)))
                                .await;
                            break;
                        }
                        SessionEventData::SessionIdle(_) => {
                            if full_text.is_empty() {
                                if let Ok(events) = session.get_messages().await {
                                    if let Some(recovered) = events.iter().rev().find_map(|e| {
                                        if let SessionEventData::AssistantMessage(msg) = &e.data {
                                            if !msg.content.is_empty() {
                                                return Some(msg.content.clone());
                                            }
                                        }
                                        None
                                    }) {
                                        full_text.push_str(&recovered);
                                        debug!("chat.recv.recover content={}", preview(&recovered));
                                        let _ = tx.send(Ok(StreamEvent::Delta(recovered))).await;
                                    }
                                }
                            }
                            if full_text.is_empty() {
                                warn!("chat.recv stream=true empty assistant content");
                            }
                            info!("chat.recv stream=true content={}", preview(&full_text));
                            let _ = tx.send(Ok(StreamEvent::Done)).await;
                            break;
                        }
                        _ => {}
                    },
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                        error!("chat.error stream=true err=event channel closed");
                        let _ = tx.send(Err("event channel closed".to_string())).await;
                        break;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    },
                }
            }

            let _ = session.destroy().await;
        });

        Ok(rx)
    }

    async fn ensure_started(&self) -> copilot_sdk::Result<()> {
        if self.client.state().await == ConnectionState::Connected {
            return Ok(());
        }

        let _guard = self.start_lock.lock().await;
        if self.client.state().await != ConnectionState::Connected {
            self.client.start().await?;
        }
        Ok(())
    }

    fn session_config_for(&self, model: Option<String>) -> SessionConfig {
        let mut config = self.default_session_config.clone();
        config.session_id = None;
        config.model = model;
        config
    }
}

fn preview(input: &str) -> String {
    let mut out = String::new();
    for (i, ch) in input.chars().enumerate() {
        if i >= LOG_PREVIEW_MAX_CHARS {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
    out
}
