use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as BASE64URL, Engine as _};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    ChaCha20Poly1305, Key, Nonce,
};
use chrono::{SecondsFormat, Utc};
use data_encoding::BASE32_NOPAD;
use hmac::{Hmac, Mac};
use rand::{rand_core::UnwrapErr, rngs::SysRng, Rng};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha1::Sha1;
use subtle::ConstantTimeEq;

pub const STEP_SECS: u64 = 30;
pub const DIGITS: u32 = 6;

const SKEW_STEPS: u64 = 1;

const SECRET_BYTES: usize = 20;

pub const LOGIN_TX_COOKIE: &str = "wf_totp";
pub const LOGIN_TX_PATH: &str = "/api/v1/auth/login/totp";
pub const LOGIN_TX_TTL_SECS: u64 = 180;

pub const ENROLL_TX_COOKIE: &str = "wf_totp_enroll";
pub const ENROLL_TX_PATH: &str = "/api/v1/totp";
pub const ENROLL_TX_TTL_SECS: u64 = 300;

const CURRENT_VERSION: u32 = 1;

const MAX_FAILURES: u32 = 5;
const BASE_COOLDOWN_SECS: u64 = 60;
const MAX_COOLDOWN_SECS: u64 = 900;

#[derive(Debug, thiserror::Error)]
pub enum TotpError {
    #[error("Two-factor authentication is not configured on this server")]
    NotConfigured,
    #[error(
        "No authenticator is enrolled, so password sign-in is disabled. \
         Run `wealthfolio-server totp enroll` on the server to enrol one."
    )]
    NotEnrolled,
    #[error("That code is not valid")]
    InvalidCode,
    #[error("Too many incorrect codes. Try again in a minute.")]
    Locked,
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Internal(String),
}

fn internal<E: std::fmt::Display>(error: E) -> TotpError {
    TotpError::Internal(error.to_string())
}

fn hotp(secret: &[u8], counter: u64) -> u32 {
    let mut mac = <Hmac<Sha1> as hmac::KeyInit>::new_from_slice(secret)
        .expect("HMAC accepts a key of any length");
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();

    let offset = (digest[digest.len() - 1] & 0x0f) as usize;
    let binary = u32::from_be_bytes([
        digest[offset] & 0x7f,
        digest[offset + 1],
        digest[offset + 2],
        digest[offset + 3],
    ]);
    binary % 10u32.pow(DIGITS)
}

fn step_at(unix_secs: u64) -> u64 {
    unix_secs / STEP_SECS
}

fn format_code(value: u32) -> [u8; 6] {
    let mut out = [b'0'; 6];
    let mut value = value;
    for slot in out.iter_mut().rev() {
        *slot = b'0' + (value % 10) as u8;
        value /= 10;
    }
    out
}

fn normalize_code(code: &str) -> Result<[u8; 6], TotpError> {
    let digits: Vec<u8> = code
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace() && *byte != b'-')
        .collect();
    if digits.len() != DIGITS as usize || !digits.iter().all(u8::is_ascii_digit) {
        return Err(TotpError::InvalidCode);
    }
    let mut out = [0u8; 6];
    out.copy_from_slice(&digits);
    Ok(out)
}

fn matching_step(secret: &[u8], candidate: &[u8; 6], now: u64) -> Option<u64> {
    let current = step_at(now);
    let mut matched: Option<u64> = None;
    for step in current.saturating_sub(SKEW_STEPS)..=current.saturating_add(SKEW_STEPS) {
        let hit = format_code(hotp(secret, step)).ct_eq(candidate).unwrap_u8() == 1;
        if hit {
            matched = Some(matched.map_or(step, |best: u64| best.max(step)));
        }
    }
    matched
}

fn generate_secret() -> String {
    let mut bytes = [0u8; SECRET_BYTES];
    UnwrapErr(SysRng).fill_bytes(&mut bytes);
    BASE32_NOPAD.encode(&bytes)
}

fn decode_secret(secret: &str) -> Result<Vec<u8>, TotpError> {
    BASE32_NOPAD
        .decode(secret.as_bytes())
        .map_err(|_| TotpError::Internal("The stored TOTP secret is not valid base32".into()))
}

pub fn otpauth_uri(secret: &str) -> String {
    let issuer = urlencoding::encode("Wealthfolio");
    let account = urlencoding::encode("wealthfolio");
    format!(
        "otpauth://totp/{issuer}:{account}?secret={secret}&issuer={issuer}\
         &algorithm=SHA1&digits={DIGITS}&period={STEP_SECS}"
    )
}

pub fn code_at(secret: &str, unix_secs: u64) -> Result<String, TotpError> {
    let bytes = decode_secret(secret)?;
    let code = format_code(hotp(&bytes, step_at(unix_secs)));
    String::from_utf8(code.to_vec())
        .map_err(|_| TotpError::Internal("Generated a non-ASCII code".into()))
}

pub fn format_secret_for_display(secret: &str) -> String {
    secret
        .as_bytes()
        .chunks(4)
        .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    version: u32,
    nonce: String,
    ciphertext: String,
}

#[derive(Serialize, Deserialize, Default)]
struct TotpFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    secret: Option<EnrolledSecret>,
}

#[derive(Clone, Serialize, Deserialize)]
struct EnrolledSecret {
    secret: String,
    created_at: String,
    #[serde(default)]
    last_accepted_step: Option<u64>,
}

struct TotpStore {
    path: PathBuf,
    key: [u8; 32],
    lock: Mutex<()>,
}

impl TotpStore {
    fn new(path: PathBuf, key: [u8; 32]) -> Self {
        Self {
            path,
            key,
            lock: Mutex::new(()),
        }
    }

    fn read(&self) -> anyhow::Result<TotpFile> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| anyhow::anyhow!("TOTP store lock poisoned"))?;
        self.load_locked()
    }

    fn with_file<T, F>(&self, op: F) -> anyhow::Result<T>
    where
        F: FnOnce(&mut TotpFile) -> anyhow::Result<(T, bool)>,
    {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| anyhow::anyhow!("TOTP store lock poisoned"))?;
        let mut file = self.load_locked()?;
        let (result, dirty) = op(&mut file)?;
        if dirty {
            self.persist_locked(&file)?;
        }
        Ok(result)
    }

    fn load_locked(&self) -> anyhow::Result<TotpFile> {
        if !self.path.exists() {
            return Ok(TotpFile::default());
        }
        let raw = fs::read(&self.path)?;
        if raw.is_empty() {
            return Ok(TotpFile::default());
        }
        let envelope: Envelope = serde_json::from_slice(&raw).map_err(|e| {
            anyhow::anyhow!("The TOTP file at {} is malformed: {e}", self.path.display())
        })?;
        let nonce_bytes = BASE64URL.decode(&envelope.nonce)?;
        let ciphertext = BASE64URL.decode(&envelope.ciphertext)?;
        if nonce_bytes.len() != 12 {
            anyhow::bail!("Invalid nonce length in the TOTP file");
        }
        let plaintext = ChaCha20Poly1305::new(&Key::from(self.key))
            .decrypt(
                &Nonce::try_from(nonce_bytes.as_slice())?,
                ciphertext.as_ref(),
            )
            .map_err(|_| {
                anyhow::anyhow!(
                    "Cannot decrypt {}: it was sealed with a different WF_SECRET_KEY. \
                     Restore the original key, or delete the file and run \
                     `wealthfolio-server totp enroll` to enrol again.",
                    self.path.display()
                )
            })?;
        Ok(serde_json::from_slice(&plaintext)?)
    }

    fn persist_locked(&self, file: &TotpFile) -> anyhow::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let serialized = serde_json::to_vec(file)?;
        let mut nonce_bytes = [0u8; 12];
        UnwrapErr(SysRng).fill_bytes(&mut nonce_bytes);
        let ciphertext = ChaCha20Poly1305::new(&Key::from(self.key))
            .encrypt(&Nonce::from(nonce_bytes), serialized.as_ref())
            .map_err(|_| anyhow::anyhow!("Failed to encrypt the TOTP file"))?;
        let envelope = Envelope {
            version: CURRENT_VERSION,
            nonce: BASE64URL.encode(nonce_bytes),
            ciphertext: BASE64URL.encode(ciphertext),
        };
        write_private(
            &self.path,
            serde_json::to_string_pretty(&envelope)?.as_bytes(),
        )
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn totp_file_path(db_path: &str) -> PathBuf {
    Path::new(db_path)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("totp.json")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum PendingKind {
    Login,
    Enroll,
}

#[derive(Serialize, Deserialize)]
struct Sealed<T> {
    kind: PendingKind,
    exp: u64,
    state: T,
}

fn seal<T: Serialize>(
    key: &[u8; 32],
    kind: PendingKind,
    ttl_secs: u64,
    state: T,
) -> Result<String, TotpError> {
    let payload = Sealed {
        kind,
        exp: now_secs().saturating_add(ttl_secs),
        state,
    };
    let plaintext = serde_json::to_vec(&payload).map_err(internal)?;
    let mut nonce_bytes = [0u8; 12];
    UnwrapErr(SysRng).fill_bytes(&mut nonce_bytes);
    let ciphertext = ChaCha20Poly1305::new(&Key::from(*key))
        .encrypt(&Nonce::from(nonce_bytes), plaintext.as_ref())
        .map_err(|_| TotpError::Internal("Failed to seal pending state".into()))?;
    let mut out = Vec::with_capacity(12 + ciphertext.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(BASE64URL.encode(out))
}

fn open<T: DeserializeOwned>(
    key: &[u8; 32],
    kind: PendingKind,
    value: &str,
) -> Result<T, TotpError> {
    let expired = || TotpError::Invalid("This sign-in attempt expired. Please try again.".into());

    let raw = BASE64URL.decode(value).map_err(|_| expired())?;
    if raw.len() < 12 {
        return Err(expired());
    }
    let (nonce_bytes, ciphertext) = raw.split_at(12);
    let plaintext = ChaCha20Poly1305::new(&Key::from(*key))
        .decrypt(
            &Nonce::try_from(nonce_bytes).map_err(|_| expired())?,
            ciphertext,
        )
        .map_err(|_| expired())?;
    let payload: Sealed<T> = serde_json::from_slice(&plaintext).map_err(|_| expired())?;
    if payload.kind != kind || payload.exp <= now_secs() {
        return Err(expired());
    }
    Ok(payload.state)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn timestamp() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[derive(Default)]
struct Throttle {
    failures: u32,
    lockouts: u32,
    locked_until: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TotpStatus {
    pub enrolled: bool,
    pub created_at: Option<String>,
    pub otpauth_uri: Option<String>,
    pub secret: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnrollmentStart {
    pub secret: String,
    pub otpauth_uri: String,
}

pub struct TotpManager {
    store: TotpStore,
    seal_key: [u8; 32],
    enrolled: AtomicBool,
    throttle: Mutex<Throttle>,
}

impl TotpManager {
    pub fn new(path: PathBuf, seal_key: [u8; 32]) -> anyhow::Result<Self> {
        let store = TotpStore::new(path, seal_key);
        let existing = store
            .read()
            .map_err(|e| anyhow::anyhow!("Cannot open the TOTP file: {e}"))?;
        Ok(Self {
            enrolled: AtomicBool::new(existing.secret.is_some()),
            seal_key,
            store,
            throttle: Mutex::new(Throttle::default()),
        })
    }

    pub fn is_enrolled(&self) -> bool {
        self.enrolled.load(Ordering::Relaxed)
    }

    pub fn status(&self) -> Result<TotpStatus, TotpError> {
        let file = self.store.read().map_err(internal)?;
        Ok(match file.secret {
            Some(enrolled) => TotpStatus {
                enrolled: true,
                created_at: Some(enrolled.created_at),
                otpauth_uri: Some(otpauth_uri(&enrolled.secret)),
                secret: Some(enrolled.secret),
            },
            None => TotpStatus {
                enrolled: false,
                created_at: None,
                otpauth_uri: None,
                secret: None,
            },
        })
    }

    pub fn start_enrollment(&self) -> Result<(EnrollmentStart, String), TotpError> {
        let secret = generate_secret();
        let sealed = seal(
            &self.seal_key,
            PendingKind::Enroll,
            ENROLL_TX_TTL_SECS,
            secret.clone(),
        )?;
        Ok((
            EnrollmentStart {
                otpauth_uri: otpauth_uri(&secret),
                secret,
            },
            sealed,
        ))
    }

    pub fn confirm_enrollment(&self, sealed: &str, code: &str) -> Result<TotpStatus, TotpError> {
        self.confirm_enrollment_at(sealed, code, now_secs())
    }

    fn confirm_enrollment_at(
        &self,
        sealed: &str,
        code: &str,
        now: u64,
    ) -> Result<TotpStatus, TotpError> {
        let candidate = normalize_code(code)?;
        let pending: String = open(&self.seal_key, PendingKind::Enroll, sealed)?;
        let secret_bytes = decode_secret(&pending)?;

        let step = matching_step(&secret_bytes, &candidate, now).ok_or(TotpError::InvalidCode)?;

        let created_at = timestamp();
        let record = EnrolledSecret {
            secret: pending.clone(),
            created_at: created_at.clone(),
            last_accepted_step: Some(step),
        };

        self.store
            .with_file(|file| {
                file.version = CURRENT_VERSION;
                file.secret = Some(record);
                Ok(((), true))
            })
            .map_err(internal)?;
        self.enrolled.store(true, Ordering::Relaxed);
        self.reset_throttle();

        Ok(TotpStatus {
            enrolled: true,
            created_at: Some(created_at),
            otpauth_uri: Some(otpauth_uri(&pending)),
            secret: Some(pending),
        })
    }

    pub fn start_login(&self) -> Result<String, TotpError> {
        if !self.is_enrolled() {
            return Err(TotpError::NotEnrolled);
        }
        seal(&self.seal_key, PendingKind::Login, LOGIN_TX_TTL_SECS, ())
    }

    pub fn open_login(&self, sealed: &str) -> Result<(), TotpError> {
        open::<()>(&self.seal_key, PendingKind::Login, sealed)
    }

    pub fn verify(&self, code: &str) -> Result<(), TotpError> {
        self.verify_at(code, now_secs())
    }

    fn verify_at(&self, code: &str, now: u64) -> Result<(), TotpError> {
        self.check_throttle(now)?;

        let outcome = (|| -> Result<bool, TotpError> {
            let candidate = normalize_code(code)?;
            self.store
                .with_file(|file| {
                    let Some(enrolled) = file.secret.as_mut() else {
                        return Ok((None, false));
                    };
                    let secret = decode_secret(&enrolled.secret)
                        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
                    let matched = matching_step(&secret, &candidate, now);
                    let accept = matched
                        .is_some_and(|step| enrolled.last_accepted_step.is_none_or(|l| step > l));
                    if accept {
                        enrolled.last_accepted_step = matched;
                    }
                    Ok((Some(accept), accept))
                })
                .map_err(internal)?
                .ok_or(TotpError::NotEnrolled)
        })();

        match outcome {
            Ok(true) => {
                self.reset_throttle();
                Ok(())
            }
            Ok(false) => Err(self.record_failure(now)),
            Err(TotpError::InvalidCode) => Err(self.record_failure(now)),
            Err(other) => Err(other),
        }
    }

    fn check_throttle(&self, now: u64) -> Result<(), TotpError> {
        let Ok(throttle) = self.throttle.lock() else {
            return Err(TotpError::Locked);
        };
        if now < throttle.locked_until {
            return Err(TotpError::Locked);
        }
        Ok(())
    }

    fn record_failure(&self, now: u64) -> TotpError {
        let Ok(mut throttle) = self.throttle.lock() else {
            return TotpError::Locked;
        };
        throttle.failures = throttle.failures.saturating_add(1);
        if throttle.failures >= MAX_FAILURES {
            throttle.failures = 0;
            throttle.lockouts = throttle.lockouts.saturating_add(1);
            let cooldown = BASE_COOLDOWN_SECS
                .saturating_mul(1u64 << throttle.lockouts.min(4).saturating_sub(1))
                .min(MAX_COOLDOWN_SECS);
            throttle.locked_until = now.saturating_add(cooldown);
            return TotpError::Locked;
        }
        TotpError::InvalidCode
    }

    fn reset_throttle(&self) {
        if let Ok(mut throttle) = self.throttle.lock() {
            *throttle = Throttle::default();
        }
    }
}

pub fn build_tx_cookie(name: &str, path: &str, value: &str, ttl: u64, secure: bool) -> String {
    let secure_attr = if secure { "; Secure" } else { "" };
    format!("{name}={value}; HttpOnly; SameSite=Lax; Path={path}; Max-Age={ttl}{secure_attr}")
}

pub mod cli;

#[cfg(test)]
mod tests;
