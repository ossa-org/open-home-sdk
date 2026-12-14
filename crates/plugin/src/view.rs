//! The view of a plugin: its own pages, served through the portal.
//!
//! The portal shows it in a frame without cookies, without `localStorage` and without a way to the
//! portal. Every request carries a [`Caller`], which says what the person may do.

use std::path::Path;

use axum::Router;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use open_home_protocol::{Caller, Failure, FailureCode};
use tower_http::services::ServeDir;

pub use axum;

const LOOK: &str = include_str!("open-home.js");

/// Serves the files of a built interface, with `index.html` at the root.
///
/// It also has `open-home.js`. A page that loads it first, as a plain script in its head, looks like
/// the portal from the first moment and changes with it.
pub fn files(directory: impl AsRef<Path>) -> Router {
    Router::new()
        .route("/open-home.js", get(look))
        .fallback_service(ServeDir::new(directory))
}

async fn look() -> impl IntoResponse {
    let kind = (header::CONTENT_TYPE, "text/javascript; charset=utf-8");
    ([kind, (header::CACHE_CONTROL, "no-cache")], LOOK)
}

/// The person behind a request. Without the header of the portal there is no answer.
#[derive(Debug, Clone)]
pub struct Person(pub Caller);

impl<S: Send + Sync> FromRequestParts<S> for Person {
    type Rejection = StatusCode;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .headers
            .get(Caller::HEADER)
            .and_then(|header| serde_json::from_slice(header.as_bytes()).ok())
            .map(Self)
            .ok_or(StatusCode::UNAUTHORIZED)
    }
}

/// A failure as an answer over HTTP, with its code and its words.
#[derive(Debug, Clone)]
pub struct Problem(pub Failure);

impl From<Failure> for Problem {
    fn from(failure: Failure) -> Self {
        Self(failure)
    }
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let status = match self.0.code {
            FailureCode::Unknown | FailureCode::NotFound => StatusCode::NOT_FOUND,
            FailureCode::Invalid => StatusCode::UNPROCESSABLE_ENTITY,
            FailureCode::Refused => StatusCode::FORBIDDEN,
            FailureCode::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            FailureCode::TimedOut => StatusCode::GATEWAY_TIMEOUT,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let body = serde_json::json!({ "code": self.0.code.name(), "message": self.0.message });
        (status, axum::Json(body)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::Request;
    use open_home_protocol::Level;
    use tower::ServiceExt;

    use super::*;

    #[tokio::test]
    async fn the_look_of_the_portal_comes_with_the_files() {
        let request = Request::get("/open-home.js").body(Body::empty());
        let answer = files("nowhere")
            .oneshot(request.expect("request"))
            .await
            .expect("answer");
        assert_eq!(answer.status(), StatusCode::OK);
        let kind = &answer.headers()[header::CONTENT_TYPE];
        assert!(kind.to_str().expect("text").starts_with("text/javascript"));
    }

    #[tokio::test]
    async fn nobody_is_served_without_a_name() {
        let router = Router::new().route(
            "/",
            get(|Person(caller): Person| async move { caller.may("a", Level::View).to_string() }),
        );
        let ask = |header: Option<&'static str>| {
            let mut request = Request::builder().uri("/");
            if let Some(header) = header {
                request = request.header(Caller::HEADER, header);
            }
            let router = router.clone();
            async move {
                let request = request.body(Body::empty()).expect("request");
                router.oneshot(request).await.expect("answer").status()
            }
        };
        assert_eq!(ask(None).await, StatusCode::UNAUTHORIZED);
        assert_eq!(ask(Some("everything")).await, StatusCode::UNAUTHORIZED);
        assert_eq!(ask(Some(r#"{"person":"Ala"}"#)).await, StatusCode::OK);
    }
}
