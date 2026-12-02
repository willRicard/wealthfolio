#![allow(dead_code, clippy::unwrap_used, reason = "shared test support")]

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use wealthfolio_server::{
    auth::{decode_secret_key, derive_keys},
    totp::{self, TotpManager},
};

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

pub fn enroll_totp(db_path: &Path, secret_key_b64: &str) -> String {
    let raw = decode_secret_key(secret_key_b64).unwrap();
    let (_, secrets_key) = derive_keys(&raw);
    let manager =
        TotpManager::new(totp::totp_file_path(db_path.to_str().unwrap()), secrets_key).unwrap();

    let (start, sealed) = manager.start_enrollment().unwrap();
    let code = totp::code_at(&start.secret, now_secs() - totp::STEP_SECS).unwrap();
    manager.confirm_enrollment(&sealed, &code).unwrap();
    start.secret
}

pub fn current_code(secret: &str) -> String {
    totp::code_at(secret, now_secs()).unwrap()
}

pub fn cookie_value(cookies: &[String], name: &str) -> Option<String> {
    cookies.iter().find_map(|cookie| {
        cookie
            .split(';')
            .next()?
            .trim()
            .strip_prefix(&format!("{name}="))
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    })
}
