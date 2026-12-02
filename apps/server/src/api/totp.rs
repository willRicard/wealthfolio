use axum::{
    extract::State,
    http::{
        header::{CACHE_CONTROL, SET_COOKIE},
        HeaderMap, HeaderValue,
    },
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::AuthState,
    error::{ApiError, ApiResult},
    passkeys,
    totp::{self, EnrollmentStart, TotpError, TotpManager, TotpStatus},
};

impl From<TotpError> for ApiError {
    fn from(error: TotpError) -> Self {
        match error {
            TotpError::NotConfigured => {
                ApiError::NotImplemented(TotpError::NotConfigured.to_string())
            }
            TotpError::NotEnrolled => ApiError::BadRequest(TotpError::NotEnrolled.to_string()),
            TotpError::InvalidCode => ApiError::BadRequest(TotpError::InvalidCode.to_string()),
            TotpError::Locked => ApiError::BadRequest(TotpError::Locked.to_string()),
            TotpError::Invalid(message) => ApiError::BadRequest(message),
            TotpError::Internal(message) => ApiError::Internal(message),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TotpStatusResponse {
    configured: bool,
    #[serde(flatten)]
    status: TotpStatus,
}

fn manager(state: &AuthState) -> ApiResult<&std::sync::Arc<TotpManager>> {
    state
        .totp
        .as_ref()
        .ok_or_else(|| ApiError::from(TotpError::NotConfigured))
}

fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn status(State(state): State<AuthState>) -> ApiResult<Response> {
    let Some(totp) = state.totp.as_ref() else {
        return Ok(Json(TotpStatusResponse {
            configured: false,
            status: TotpStatus {
                enrolled: false,
                created_at: None,
                otpauth_uri: None,
                secret: None,
            },
        })
        .into_response());
    };
    Ok(no_store(
        Json(TotpStatusResponse {
            configured: true,
            status: totp.status()?,
        })
        .into_response(),
    ))
}

async fn enroll_start(State(state): State<AuthState>, headers: HeaderMap) -> ApiResult<Response> {
    let (start, sealed) = manager(&state)?.start_enrollment()?;

    let secure = state
        .auth
        .as_ref()
        .is_some_and(|auth| auth.should_secure_cookie(&headers));
    let cookie = totp::build_tx_cookie(
        totp::ENROLL_TX_COOKIE,
        totp::ENROLL_TX_PATH,
        &sealed,
        totp::ENROLL_TX_TTL_SECS,
        secure,
    );

    let mut response = no_store(Json::<EnrollmentStart>(start).into_response());
    response.headers_mut().insert(
        SET_COOKIE,
        HeaderValue::from_str(&cookie)
            .map_err(|e| ApiError::Internal(format!("Failed to set cookie: {e}")))?,
    );
    Ok(response)
}

#[derive(Deserialize)]
struct ConfirmRequest {
    code: String,
}

async fn enroll_confirm(
    State(state): State<AuthState>,
    headers: HeaderMap,
    Json(payload): Json<ConfirmRequest>,
) -> ApiResult<Response> {
    let totp = manager(&state)?;

    let sealed = passkeys::read_cookie(&headers, totp::ENROLL_TX_COOKIE).ok_or_else(|| {
        ApiError::BadRequest("This enrollment expired. Please start again.".into())
    })?;

    let clear = passkeys::clear_tx_cookie(totp::ENROLL_TX_COOKIE, totp::ENROLL_TX_PATH);
    let confirmed = totp.confirm_enrollment(&sealed, &payload.code);

    let mut response = match confirmed {
        Ok(status) => no_store(
            Json(TotpStatusResponse {
                configured: true,
                status,
            })
            .into_response(),
        ),
        Err(error) => ApiError::from(error).into_response(),
    };
    if let Ok(value) = HeaderValue::from_str(&clear) {
        response.headers_mut().append(SET_COOKIE, value);
    }
    Ok(response)
}

pub fn router<S: Clone + Send + Sync + 'static>(state: AuthState) -> Router<S> {
    Router::new()
        .route("/totp", get(status))
        .route("/totp/enroll/start", post(enroll_start))
        .route("/totp/enroll/confirm", post(enroll_confirm))
        .with_state(state)
}
