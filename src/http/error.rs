use axum::{http::StatusCode, response::IntoResponse, response::Response, Json};
use serde::Serialize;

#[derive(Serialize)]
pub struct ErrorPayload {
    pub message: String,
    pub r#type: String,
    pub param: Option<String>,
    pub code: Option<String>,
}

#[derive(Serialize)]
pub struct ErrorEnvelope {
    pub error: ErrorPayload,
}

pub struct ApiHttpError {
    pub status: StatusCode,
    pub message: String,
    pub err_type: String,
}

impl ApiHttpError {
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
            err_type: "invalid_request_error".to_string(),
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: message.into(),
            err_type: "server_error".to_string(),
        }
    }
}

impl IntoResponse for ApiHttpError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(ErrorEnvelope {
                error: ErrorPayload {
                    message: self.message,
                    r#type: self.err_type,
                    param: None,
                    code: None,
                },
            }),
        )
            .into_response()
    }
}
