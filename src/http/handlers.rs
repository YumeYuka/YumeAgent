use crate::api::{Api, StreamEvent};
use crate::http::error::ApiHttpError;
use crate::http::types::{
    AssistantMessage, ChatChoice, ChatCompletionChunk, ChatCompletionRequest, ChatCompletionResponse,
    ChunkChoice, ChunkDelta, ModelItem, ModelListResponse, Usage,
};
use crate::http::AppState;
use axum::{
    extract::State,
    response::{sse::Event, sse::KeepAlive, IntoResponse, Response, Sse},
    Json,
};
use std::convert::Infallible;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

pub async fn health() -> Json<&'static str> {
    Json("ok")
}

pub async fn v1_models(
    State(state): State<Arc<AppState>>,
) -> Result<Json<ModelListResponse>, ApiHttpError> {
    let models = state
        .api
        .list_models()
        .await
        .map_err(|e| ApiHttpError::internal(e.to_string()))?;

    let created = now_unix();
    let data = models
        .into_iter()
        .map(|m| ModelItem {
            id: m.id,
            object: "model".to_string(),
            created,
            owned_by: "github-copilot".to_string(),
        })
        .collect();

    Ok(Json(ModelListResponse {
        object: "list".to_string(),
        data,
    }))
}

pub async fn v1_chat_completions(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ChatCompletionRequest>,
) -> Result<Response, ApiHttpError> {
    if req.messages.is_empty() {
        return Err(ApiHttpError::bad_request("messages must not be empty"));
    }

    let prompt = build_prompt(&req.messages)?;
    let stream = req.stream.unwrap_or(false);
    let selected_model = select_model(state.api.as_ref(), req.model.clone()).await?;
    let model_name = selected_model
        .clone()
        .unwrap_or_else(|| "default".to_string());
    let created = now_unix();
    let completion_id = format!("chatcmpl-{created}");

    if stream {
        let stream_rx = state
            .api
            .ask_stream(prompt, selected_model)
            .await
            .map_err(|e| ApiHttpError::internal(e.to_string()))?;

        return Ok(build_sse_stream(stream_rx, completion_id, model_name, created));
    }

    let response_text = state
        .api
        .ask(prompt, selected_model)
        .await
        .map_err(|e| ApiHttpError::internal(e.to_string()))?;

    let body = ChatCompletionResponse {
        id: completion_id,
        object: "chat.completion".to_string(),
        created,
        model: model_name,
        choices: vec![ChatChoice {
            index: 0,
            message: AssistantMessage {
                role: "assistant".to_string(),
                content: response_text,
            },
            finish_reason: "stop".to_string(),
        }],
        usage: Usage {
            prompt_tokens: 0,
            completion_tokens: 0,
            total_tokens: 0,
        },
    };

    Ok(Json(body).into_response())
}

fn build_sse_stream(
    mut rx: mpsc::Receiver<Result<StreamEvent, String>>,
    completion_id: String,
    model_name: String,
    created: i64,
) -> Response {
    let (out_tx, out_rx) = mpsc::channel::<Result<Event, Infallible>>(128);

    tokio::spawn(async move {
        let first_chunk = ChatCompletionChunk {
            id: completion_id.clone(),
            object: "chat.completion.chunk".to_string(),
            created,
            model: model_name.clone(),
            choices: vec![ChunkChoice {
                index: 0,
                delta: ChunkDelta {
                    role: Some("assistant".to_string()),
                    content: None,
                },
                finish_reason: None,
            }],
        };

        if let Ok(payload) = serde_json::to_string(&first_chunk) {
            let _ = out_tx.send(Ok(Event::default().data(payload))).await;
        }

        while let Some(item) = rx.recv().await {
            match item {
                Ok(StreamEvent::Delta(text)) => {
                    let chunk = ChatCompletionChunk {
                        id: completion_id.clone(),
                        object: "chat.completion.chunk".to_string(),
                        created,
                        model: model_name.clone(),
                        choices: vec![ChunkChoice {
                            index: 0,
                            delta: ChunkDelta {
                                role: None,
                                content: Some(text),
                            },
                            finish_reason: None,
                        }],
                    };
                    if let Ok(payload) = serde_json::to_string(&chunk) {
                        let _ = out_tx.send(Ok(Event::default().data(payload))).await;
                    }
                }
                Ok(StreamEvent::Done) => {
                    let final_chunk = ChatCompletionChunk {
                        id: completion_id.clone(),
                        object: "chat.completion.chunk".to_string(),
                        created,
                        model: model_name.clone(),
                        choices: vec![ChunkChoice {
                            index: 0,
                            delta: ChunkDelta::default(),
                            finish_reason: Some("stop".to_string()),
                        }],
                    };
                    if let Ok(payload) = serde_json::to_string(&final_chunk) {
                        let _ = out_tx.send(Ok(Event::default().data(payload))).await;
                    }
                    let _ = out_tx.send(Ok(Event::default().data("[DONE]"))).await;
                    break;
                }
                Err(err) => {
                    let err_chunk = serde_json::json!({
                        "error": {
                            "message": err,
                            "type": "server_error",
                            "param": null,
                            "code": null
                        }
                    });
                    let _ = out_tx
                        .send(Ok(Event::default().data(err_chunk.to_string())))
                        .await;
                    let _ = out_tx.send(Ok(Event::default().data("[DONE]"))).await;
                    break;
                }
            }
        }
    });

    Sse::new(ReceiverStream::new(out_rx))
        .keep_alive(KeepAlive::default())
        .into_response()
}

async fn select_model(api: &Api, requested_model: Option<String>) -> Result<Option<String>, ApiHttpError> {
    if requested_model.is_some() {
        // Custom model is passed through as-is.
        return Ok(requested_model);
    }

    let models = api
        .list_models()
        .await
        .map_err(|e| ApiHttpError::internal(e.to_string()))?;

    Ok(models.into_iter().next().map(|m| m.id))
}

fn build_prompt(messages: &[crate::http::types::ChatMessage]) -> Result<String, ApiHttpError> {
    let mut out = String::new();

    for msg in messages {
        if msg.role.trim().is_empty() {
            return Err(ApiHttpError::bad_request("message.role must not be empty"));
        }

        let content = extract_text_content(&msg.content)?;
        out.push_str(&msg.role);
        out.push_str(": ");
        out.push_str(&content);
        out.push('\n');
    }
    out.push_str("assistant: ");
    Ok(out)
}

fn extract_text_content(content: &serde_json::Value) -> Result<String, ApiHttpError> {
    if let Some(text) = content.as_str() {
        return Ok(text.to_string());
    }

    if let Some(items) = content.as_array() {
        let mut merged = String::new();
        for item in items {
            let is_text = item
                .get("type")
                .and_then(|v| v.as_str())
                .map(|t| t == "text")
                .unwrap_or(false);
            if !is_text {
                continue;
            }

            if let Some(text) = item.get("text").and_then(|v| v.as_str()) {
                if !merged.is_empty() {
                    merged.push('\n');
                }
                merged.push_str(text);
            }
        }

        if merged.is_empty() {
            return Err(ApiHttpError::bad_request(
                "message.content array must contain at least one text item",
            ));
        }
        return Ok(merged);
    }

    Err(ApiHttpError::bad_request(
        "message.content must be a string or text-parts array",
    ))
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
