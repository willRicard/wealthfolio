#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]
use std::net::SocketAddr;

use argon2::{Argon2, PasswordHasher};
use axum::{
    body::{to_bytes, Body},
    extract::ConnectInfo,
    http::{header, Method, Request},
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use tempfile::tempdir;
use tower::ServiceExt;
use wealthfolio_server::{api::app_router, build_state, config::Config};

mod support;

async fn build_test_router(password: &str) -> (axum::Router, String, tempfile::TempDir) {
    let tmp = tempdir().unwrap();
    let db_path = tmp.path().join("test.db");
    std::env::set_var("WF_DATA_DIR", "");
    std::env::set_var("WF_DB_PATH", &db_path);

    let password_hash = Argon2::default()
        .hash_password(password.as_bytes())
        .unwrap()
        .to_string();
    std::env::set_var("WF_AUTH_PASSWORD_HASH", password_hash);

    let mut secret_bytes = [0u8; 32];
    rand::fill(&mut secret_bytes);
    let secret_b64 = BASE64.encode(secret_bytes);
    std::env::set_var("WF_SECRET_KEY", &secret_b64);
    std::env::set_var("WF_CORS_ALLOW_ORIGINS", "http://localhost:3000");

    let secret = support::enroll_totp(&db_path, &secret_b64);

    let config = Config::from_env().unwrap();
    let state = build_state(&config).await.unwrap();
    (app_router(state, &config).unwrap(), secret, tmp)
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

#[tokio::test]
async fn login_and_access_protected_route() {
    let password = "super-secret";
    let (app, secret, _tmp) = build_test_router(password).await;

    // Unauthorized request should fail
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/accounts")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 401);

    // Auth status reflects requirement
    let status_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/auth/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(status_response.status(), 200);
    let status_body = to_bytes(status_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let status_json: serde_json::Value = serde_json::from_slice(&status_body).unwrap();
    assert_eq!(status_json["requiresPassword"], true);
    assert_eq!(status_json["totpEnrolled"], true);

    let login_body = serde_json::json!({ "password": password });
    let mut login_req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(login_body.to_string()))
        .unwrap();
    // Governor rate-limiter needs peer IP via ConnectInfo
    login_req
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))));
    let login_response = app.clone().oneshot(login_req).await.unwrap();
    assert_eq!(login_response.status(), 200);

    let cookies: Vec<String> = login_response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .map(str::to_owned)
        .collect();
    assert!(
        support::cookie_value(&cookies, "wf_session").is_none(),
        "a password alone must not mint a session"
    );
    let pending = support::cookie_value(&cookies, "wf_totp")
        .expect("the challenge must set a pending cookie");
    let pending_cookie = cookies
        .iter()
        .find(|cookie| cookie.starts_with("wf_totp="))
        .unwrap();
    assert!(pending_cookie.contains("HttpOnly"), "{pending_cookie}");
    assert!(
        pending_cookie.contains("Path=/api/v1/auth/login/totp"),
        "the pending cookie must not be sent to other auth routes: {pending_cookie}"
    );

    let login_bytes = to_bytes(login_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let login_json: serde_json::Value = serde_json::from_slice(&login_bytes).unwrap();
    assert_eq!(login_json["authenticated"], false);
    assert_eq!(login_json["totpRequired"], true);

    let mut totp_req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/auth/login/totp")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("wf_totp={pending}"))
        .body(Body::from(
            serde_json::json!({ "code": support::current_code(&secret) }).to_string(),
        ))
        .unwrap();
    totp_req
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))));
    let totp_response = app.clone().oneshot(totp_req).await.unwrap();
    assert_eq!(totp_response.status(), 200);

    let cookies: Vec<String> = totp_response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .map(str::to_owned)
        .collect();
    let session_cookie = cookies
        .iter()
        .find(|cookie| cookie.starts_with("wf_session="))
        .expect("the code should set a session cookie");
    assert!(session_cookie.contains("HttpOnly"), "{session_cookie}");

    let totp_bytes = to_bytes(totp_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let totp_json: serde_json::Value = serde_json::from_slice(&totp_bytes).unwrap();
    assert_eq!(totp_json["authenticated"], true);
    assert!(totp_json["expiresIn"].as_u64().unwrap() > 0);
    assert!(
        totp_json.get("accessToken").is_none(),
        "login should not expose accessToken"
    );

    let cookie_token = support::cookie_value(&cookies, "wf_session").unwrap();

    // Access with cookie succeeds
    let authed_response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/accounts")
                .header(header::COOKIE, format!("wf_session={cookie_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(authed_response.status(), 200);

    cleanup_env();
}
