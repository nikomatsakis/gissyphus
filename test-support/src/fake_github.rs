use std::sync::{Arc, Mutex};

use axum::{Router, extract::State, http::HeaderMap, response::IntoResponse, routing::get};
use tokio::net::TcpListener;

const NOTIFICATIONS_FIXTURE: &str = include_str!("../fixtures/notifications.json");
const ISSUE_COMMENTS_FIXTURE: &str = include_str!("../fixtures/issue_comments.json");
const ISSUE_FIXTURE: &str = include_str!("../fixtures/issue.json");
const PULL_REQUEST_FIXTURE: &str = include_str!("../fixtures/pull_request.json");

#[derive(Clone)]
struct AppState {
    calls: Arc<Mutex<Vec<String>>>,
}

pub struct FakeGitHub {
    base_url: String,
    state: AppState,
    _handle: tokio::task::JoinHandle<()>,
}

impl FakeGitHub {
    pub async fn start() -> Self {
        let state = AppState {
            calls: Arc::new(Mutex::new(Vec::new())),
        };

        let app = Router::new()
            .route("/notifications", get(handle_notifications))
            .route("/search/issues", get(handle_search))
            .route(
                "/repos/{owner}/{repo}/issues/{number}/comments",
                get(handle_issue_comments),
            )
            .route(
                "/repos/{owner}/{repo}/issues/comments/{id}",
                get(handle_single_comment),
            )
            .route("/repos/{owner}/{repo}/issues/{number}", get(handle_issue))
            .route(
                "/repos/{owner}/{repo}/pulls/{number}",
                get(handle_pull_request),
            )
            .route(
                "/repos/{owner}/{repo}/pulls/{number}/comments",
                get(handle_pr_review_comments),
            )
            .route(
                "/repos/{owner}/{repo}/pulls/{number}/reviews",
                get(handle_pr_reviews),
            )
            .route(
                "/repos/{owner}/{repo}/pulls/comments/{id}",
                get(handle_single_review_comment),
            )
            .route(
                "/repos/{owner}/{repo}/pulls/{number}/reviews/{id}",
                get(handle_single_review),
            )
            .with_state(state.clone());

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        FakeGitHub {
            base_url: format!("http://{addr}"),
            state,
            _handle: handle,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn was_called(&self, method_and_path: &str) -> bool {
        self.state
            .calls
            .lock()
            .unwrap()
            .iter()
            .any(|c| c == method_and_path)
    }
}

async fn handle_notifications(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    state
        .calls
        .lock()
        .unwrap()
        .push("GET /notifications".to_string());

    // If client sends If-Modified-Since matching our fixture, return 304
    if headers.contains_key("if-modified-since") {
        return (
            axum::http::StatusCode::NOT_MODIFIED,
            [("X-Poll-Interval", "60")],
            String::new(),
        );
    }

    (
        axum::http::StatusCode::OK,
        [("X-Poll-Interval", "60")],
        NOTIFICATIONS_FIXTURE.to_string(),
    )
}

async fn handle_issue_comments(State(state): State<AppState>) -> impl IntoResponse {
    state
        .calls
        .lock()
        .unwrap()
        .push("GET /repos/:owner/:repo/issues/:number/comments".to_string());

    (
        axum::http::StatusCode::OK,
        ISSUE_COMMENTS_FIXTURE.to_string(),
    )
}

async fn handle_single_comment(State(state): State<AppState>) -> impl IntoResponse {
    state
        .calls
        .lock()
        .unwrap()
        .push("GET /repos/:owner/:repo/issues/comments/:id".to_string());

    // Return the first comment from the fixture
    (
        axum::http::StatusCode::OK,
        r#"{"id": 456, "user": {"login": "octocat"}, "body": "This is a great issue, thanks for reporting!", "created_at": "2024-11-07T20:00:00Z"}"#.to_string(),
    )
}

async fn handle_issue(State(state): State<AppState>) -> impl IntoResponse {
    state
        .calls
        .lock()
        .unwrap()
        .push("GET /repos/:owner/:repo/issues/:number".to_string());

    (axum::http::StatusCode::OK, ISSUE_FIXTURE.to_string())
}

async fn handle_pull_request(State(state): State<AppState>) -> impl IntoResponse {
    state
        .calls
        .lock()
        .unwrap()
        .push("GET /repos/:owner/:repo/pulls/:number".to_string());

    (axum::http::StatusCode::OK, PULL_REQUEST_FIXTURE.to_string())
}

async fn handle_pr_review_comments(State(state): State<AppState>) -> impl IntoResponse {
    state
        .calls
        .lock()
        .unwrap()
        .push("GET /repos/:owner/:repo/pulls/:number/comments".to_string());

    (
        axum::http::StatusCode::OK,
        r#"[{"id": 1001, "user": {"login": "reviewer"}, "body": "Nit: rename this variable", "created_at": "2024-11-08T12:00:00Z"}]"#.to_string(),
    )
}

async fn handle_pr_reviews(State(state): State<AppState>) -> impl IntoResponse {
    state
        .calls
        .lock()
        .unwrap()
        .push("GET /repos/:owner/:repo/pulls/:number/reviews".to_string());

    (
        axum::http::StatusCode::OK,
        r#"[{"id": 2001, "user": {"login": "reviewer"}, "body": "LGTM with one nit", "created_at": "2024-11-08T11:00:00Z"}]"#.to_string(),
    )
}

async fn handle_single_review_comment(State(state): State<AppState>) -> impl IntoResponse {
    state
        .calls
        .lock()
        .unwrap()
        .push("GET /repos/:owner/:repo/pulls/comments/:id".to_string());

    (
        axum::http::StatusCode::OK,
        r#"{"id": 1001, "user": {"login": "reviewer"}, "body": "Nit: rename this variable", "created_at": "2024-11-08T12:00:00Z"}"#.to_string(),
    )
}

async fn handle_single_review(State(state): State<AppState>) -> impl IntoResponse {
    state
        .calls
        .lock()
        .unwrap()
        .push("GET /repos/:owner/:repo/pulls/:number/reviews/:id".to_string());

    (
        axum::http::StatusCode::OK,
        r#"{"id": 2001, "user": {"login": "reviewer"}, "body": "LGTM with one nit", "created_at": "2024-11-08T11:00:00Z"}"#.to_string(),
    )
}

async fn handle_search(State(state): State<AppState>) -> impl IntoResponse {
    state
        .calls
        .lock()
        .unwrap()
        .push("GET /search/issues".to_string());

    let body = r#"{
        "total_count": 1,
        "items": [
            {
                "number": 99,
                "title": "Assigned task",
                "state": "open",
                "user": {"login": "boss"},
                "labels": [{"name": "priority"}],
                "updated_at": "2024-11-09T10:00:00Z",
                "repository_url": "https://api.github.com/repos/octocat/Hello-World",
                "pull_request": null
            }
        ]
    }"#;

    (axum::http::StatusCode::OK, body.to_string())
}
