#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::net::SocketAddr;

use argon2::{Argon2, PasswordHasher};
use axum::{
    body::{to_bytes, Body},
    extract::ConnectInfo,
    http::{header, Method, Request, Response, StatusCode},
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use tempfile::tempdir;
use tower::ServiceExt;
use wealthfolio_server::{api::app_router, build_state, config::Config};

mod support;

const PASSWORD: &str = "correct horse battery staple";

static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Harness {
    app: axum::Router,
    secret: String,
    _tmp: tempfile::TempDir,
    _env: tokio::sync::MutexGuard<'static, ()>,
}

async fn build(enrol: bool) -> Harness {
    let env = ENV_LOCK.lock().await;
    let tmp = tempdir().unwrap();
    let db_path = tmp.path().join("test.db");
    std::env::set_var("WF_DATA_DIR", "");
    std::env::set_var("WF_DB_PATH", &db_path);
    std::env::set_var(
        "WF_AUTH_PASSWORD_HASH",
        Argon2::default()
            .hash_password(PASSWORD.as_bytes())
            .unwrap()
            .to_string(),
    );
    let mut secret_bytes = [0u8; 32];
    rand::fill(&mut secret_bytes);
    let secret_b64 = BASE64.encode(secret_bytes);
    std::env::set_var("WF_SECRET_KEY", &secret_b64);
    std::env::set_var("WF_CORS_ALLOW_ORIGINS", "http://localhost:3000");

    let secret = if enrol {
        support::enroll_totp(&db_path, &secret_b64)
    } else {
        String::new()
    };

    let config = Config::from_env().unwrap();
    let state = build_state(&config).await.unwrap();
    let app = app_router(state, &config).unwrap();
    Harness {
        app,
        secret,
        _tmp: tmp,
        _env: env,
    }
}

fn cleanup_env() {
    for key in [
        "WF_DB_PATH",
        "WF_AUTH_PASSWORD_HASH",
        "WF_SECRET_KEY",
        "WF_CORS_ALLOW_ORIGINS",
    ] {
        std::env::remove_var(key);
    }
}

fn post(uri: &str, body: serde_json::Value, cookie: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let mut request = builder.body(Body::from(body.to_string())).unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))));
    request
}

fn cookies(response: &Response<Body>) -> Vec<String> {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .map(str::to_owned)
        .collect()
}

async fn json(response: Response<Body>) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
}

async fn password_leg(app: &axum::Router) -> String {
    let response = app
        .clone()
        .oneshot(post(
            "/api/v1/auth/login",
            serde_json::json!({ "password": PASSWORD }),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    support::cookie_value(&cookies(&response), "wf_totp").expect("expected a pending cookie")
}

async fn code_leg(app: &axum::Router, pending: &str, code: &str) -> Response<Body> {
    app.clone()
        .oneshot(post(
            "/api/v1/auth/login/totp",
            serde_json::json!({ "code": code }),
            Some(&format!("wf_totp={pending}")),
        ))
        .await
        .unwrap()
}

#[tokio::test]
async fn a_password_alone_never_mints_a_session() {
    let harness = build(true).await;
    let response = harness
        .app
        .clone()
        .oneshot(post(
            "/api/v1/auth/login",
            serde_json::json!({ "password": PASSWORD }),
            None,
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let set = cookies(&response);
    assert!(
        support::cookie_value(&set, "wf_session").is_none(),
        "the password leg must not set a session cookie"
    );
    assert!(support::cookie_value(&set, "wf_totp").is_some());

    let body = json(response).await;
    assert_eq!(body["authenticated"], false);
    assert_eq!(body["totpRequired"], true);
    cleanup_env();
}

#[tokio::test]
async fn the_wrong_password_is_still_rejected() {
    let harness = build(true).await;
    let response = harness
        .app
        .clone()
        .oneshot(post(
            "/api/v1/auth/login",
            serde_json::json!({ "password": "not the password" }),
            None,
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(support::cookie_value(&cookies(&response), "wf_totp").is_none());
    cleanup_env();
}

#[tokio::test]
async fn a_code_completes_the_sign_in_and_reaches_a_protected_route() {
    let harness = build(true).await;
    let pending = password_leg(&harness.app).await;

    let response = code_leg(
        &harness.app,
        &pending,
        &support::current_code(&harness.secret),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let set = cookies(&response);
    let session = support::cookie_value(&set, "wf_session").expect("expected a session cookie");
    assert!(
        set.iter()
            .any(|c| c.starts_with("wf_totp=") && c.contains("Max-Age=0")),
        "the pending cookie must be cleared: {set:?}"
    );

    let authed = harness
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/accounts")
                .header(header::COOKIE, format!("wf_session={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(authed.status(), StatusCode::OK);
    cleanup_env();
}

#[tokio::test]
async fn a_wrong_code_is_refused_but_keeps_the_pending_cookie() {
    let harness = build(true).await;
    let pending = password_leg(&harness.app).await;

    let response = code_leg(&harness.app, &pending, "000000").await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let set = cookies(&response);
    assert!(support::cookie_value(&set, "wf_session").is_none());
    assert!(
        !set.iter().any(|c| c.starts_with("wf_totp=")),
        "a typo must not spend the pending token: {set:?}"
    );

    let response = code_leg(
        &harness.app,
        &pending,
        &support::current_code(&harness.secret),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    cleanup_env();
}

#[tokio::test]
async fn a_code_cannot_be_replayed() {
    let harness = build(true).await;
    let code = support::current_code(&harness.secret);

    let pending = password_leg(&harness.app).await;
    assert_eq!(
        code_leg(&harness.app, &pending, &code).await.status(),
        StatusCode::OK
    );

    let pending = password_leg(&harness.app).await;
    let response = code_leg(&harness.app, &pending, &code).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(support::cookie_value(&cookies(&response), "wf_session").is_none());
    cleanup_env();
}

#[tokio::test]
async fn the_code_leg_needs_a_pending_token() {
    let harness = build(true).await;
    let code = support::current_code(&harness.secret);

    let response = harness
        .app
        .clone()
        .oneshot(post(
            "/api/v1/auth/login/totp",
            serde_json::json!({ "code": code }),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let response = code_leg(&harness.app, "not-a-real-token", &code).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(support::cookie_value(&cookies(&response), "wf_session").is_none());
    cleanup_env();
}

#[tokio::test]
async fn password_login_is_refused_entirely_without_an_authenticator() {
    let harness = build(false).await;

    let response = harness
        .app
        .clone()
        .oneshot(post(
            "/api/v1/auth/login",
            serde_json::json!({ "password": PASSWORD }),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let set = cookies(&response);
    assert!(support::cookie_value(&set, "wf_session").is_none());
    assert!(support::cookie_value(&set, "wf_totp").is_none());

    let wrong = harness
        .app
        .clone()
        .oneshot(post(
            "/api/v1/auth/login",
            serde_json::json!({ "password": "nope" }),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(wrong.status(), StatusCode::SERVICE_UNAVAILABLE);
    cleanup_env();
}

#[tokio::test]
async fn auth_status_reports_whether_an_authenticator_is_enrolled() {
    let enrolled = build(true).await;
    let body = json(
        enrolled
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/auth/status")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(body["requiresPassword"], true);
    assert_eq!(body["totpEnrolled"], true);
    cleanup_env();
    drop(enrolled);

    let bare = build(false).await;
    let body = json(
        bare.app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/auth/status")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(body["totpEnrolled"], false);
    cleanup_env();
}

#[tokio::test]
async fn the_management_api_requires_a_session() {
    let harness = build(true).await;

    let response = harness
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/totp")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = harness
        .app
        .clone()
        .oneshot(post(
            "/api/v1/totp/enroll/start",
            serde_json::json!({}),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    cleanup_env();
}

#[tokio::test]
async fn an_authenticated_session_can_replace_the_authenticator() {
    let harness = build(true).await;
    let pending = password_leg(&harness.app).await;
    let response = code_leg(
        &harness.app,
        &pending,
        &support::current_code(&harness.secret),
    )
    .await;
    let session = support::cookie_value(&cookies(&response), "wf_session").unwrap();
    let auth = format!("wf_session={session}");

    let response = harness
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/totp")
                .header(header::COOKIE, &auth)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CACHE_CONTROL).unwrap(),
        "no-store",
        "the response carries the shared secret"
    );
    let body = json(response).await;
    assert_eq!(body["configured"], true);
    assert_eq!(body["enrolled"], true);
    assert!(body["otpauthUri"]
        .as_str()
        .unwrap()
        .starts_with("otpauth://totp/"));

    let response = harness
        .app
        .clone()
        .oneshot(post(
            "/api/v1/totp/enroll/start",
            serde_json::json!({}),
            Some(&auth),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let enroll_cookie =
        support::cookie_value(&cookies(&response), "wf_totp_enroll").expect("enroll cookie");
    let body = json(response).await;
    let new_secret = body["secret"].as_str().unwrap().to_string();
    assert_ne!(new_secret, harness.secret);

    let response = harness
        .app
        .clone()
        .oneshot(post(
            "/api/v1/totp/enroll/confirm",
            serde_json::json!({ "code": "000000" }),
            Some(&format!("{auth}; wf_totp_enroll={enroll_cookie}")),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let response = harness
        .app
        .clone()
        .oneshot(post(
            "/api/v1/totp/enroll/confirm",
            serde_json::json!({ "code": support::current_code(&new_secret) }),
            Some(&format!("{auth}; wf_totp_enroll={enroll_cookie}")),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json(response).await["enrolled"], true);
    cleanup_env();
}

#[tokio::test]
async fn a_pending_login_token_is_not_an_enrollment_token() {
    let harness = build(true).await;
    let pending = password_leg(&harness.app).await;
    let response = code_leg(
        &harness.app,
        &pending,
        &support::current_code(&harness.secret),
    )
    .await;
    let session = support::cookie_value(&cookies(&response), "wf_session").unwrap();

    let response = harness
        .app
        .clone()
        .oneshot(post(
            "/api/v1/totp/enroll/confirm",
            serde_json::json!({ "code": support::current_code(&harness.secret) }),
            Some(&format!("wf_session={session}; wf_totp_enroll={pending}")),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    cleanup_env();
}
