#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use super::*;
use tempfile::tempdir;

/// RFC 4226 / RFC 6238 use this ASCII seed for their SHA-1 vectors.
const RFC_SEED: &[u8] = b"12345678901234567890";
const KEY: [u8; 32] = [7u8; 32];

fn manager() -> (TotpManager, tempfile::TempDir) {
    let dir = tempdir().unwrap();
    let manager = TotpManager::new(dir.path().join("totp.json"), KEY).unwrap();
    (manager, dir)
}

fn enrolled() -> (TotpManager, tempfile::TempDir, String) {
    let (manager, dir) = manager();
    let secret = BASE32_NOPAD.encode(RFC_SEED);
    let sealed = seal(
        &KEY,
        PendingKind::Enroll,
        ENROLL_TX_TTL_SECS,
        secret.clone(),
    )
    .unwrap();
    // Confirm far in the past so the watermark does not block "now" codes.
    manager
        .confirm_enrollment_at(&sealed, &code_at(0), 0)
        .unwrap();
    (manager, dir, secret)
}

fn code_at(unix_secs: u64) -> String {
    String::from_utf8(format_code(hotp(RFC_SEED, step_at(unix_secs))).to_vec()).unwrap()
}

// -- RFC vectors ------------------------------------------------------------

#[test]
fn rfc4226_hotp_vectors() {
    // RFC 4226 Appendix D, 6-digit values for counters 0..=9.
    let expected = [
        755224, 287082, 359152, 969429, 338314, 254676, 287922, 162583, 399871, 520489,
    ];
    for (counter, want) in expected.iter().enumerate() {
        assert_eq!(hotp(RFC_SEED, counter as u64), *want, "counter {counter}");
    }
}

#[test]
fn rfc6238_totp_vectors() {
    // RFC 6238 Appendix B, SHA-1 rows, truncated to the 6 digits we emit.
    for (time, want) in [
        (59u64, "287082"),
        (1111111109, "081804"),
        (1111111111, "050471"),
        (1234567890, "005924"),
        (2000000000, "279037"),
        (20000000000, "353130"),
    ] {
        assert_eq!(code_at(time), want, "T={time}");
    }
}

#[test]
fn six_digits_are_the_tail_of_the_full_truncation() {
    // Guards the modulus: our 6-digit output must equal the RFC's 8-digit one
    // modulo 10^6 for the published vectors.
    assert_eq!(94287082u32 % 1_000_000, hotp(RFC_SEED, step_at(59)));
    assert_eq!(69279037u32 % 1_000_000, hotp(RFC_SEED, step_at(2000000000)));
}

// -- skew -------------------------------------------------------------------

#[test]
fn accepts_the_current_step() {
    let (manager, _dir, _) = enrolled();
    let now = 1_700_000_000;
    manager.verify_at(&code_at(now), now).unwrap();
}

#[test]
fn accepts_one_step_either_side() {
    let now = 1_700_000_000;

    let (behind, _dir, _) = enrolled();
    behind.verify_at(&code_at(now - STEP_SECS), now).unwrap();

    let (ahead, _dir2, _) = enrolled();
    ahead.verify_at(&code_at(now + STEP_SECS), now).unwrap();
}

#[test]
fn rejects_two_steps_either_side() {
    let now = 1_700_000_000;

    let (behind, _dir, _) = enrolled();
    assert!(matches!(
        behind.verify_at(&code_at(now - 2 * STEP_SECS), now),
        Err(TotpError::InvalidCode)
    ));

    let (ahead, _dir2, _) = enrolled();
    assert!(matches!(
        ahead.verify_at(&code_at(now + 2 * STEP_SECS), now),
        Err(TotpError::InvalidCode)
    ));
}

// -- replay -----------------------------------------------------------------

#[test]
fn the_same_code_is_rejected_the_second_time() {
    let (manager, _dir, _) = enrolled();
    let now = 1_700_000_000;
    let code = code_at(now);

    manager.verify_at(&code, now).unwrap();
    assert!(
        matches!(manager.verify_at(&code, now), Err(TotpError::InvalidCode)),
        "a code must be usable exactly once"
    );
}

#[test]
fn an_earlier_step_is_rejected_after_a_later_one_was_accepted() {
    let (manager, _dir, _) = enrolled();
    let now = 1_700_000_000;

    manager.verify_at(&code_at(now), now).unwrap();
    assert!(matches!(
        manager.verify_at(&code_at(now - STEP_SECS), now),
        Err(TotpError::InvalidCode)
    ));
}

#[test]
fn a_later_step_still_works_after_an_earlier_one_was_accepted() {
    let (manager, _dir, _) = enrolled();
    let now = 1_700_000_000;

    manager.verify_at(&code_at(now - STEP_SECS), now).unwrap();
    manager.verify_at(&code_at(now), now).unwrap();
}

#[test]
fn accepting_a_future_step_locks_out_the_current_one() {
    // An authenticator whose clock runs fast moves the watermark past "now".
    // Refusing the current code is the fail-closed reading of the rule; the
    // next 30-second code works again.
    let (manager, _dir, _) = enrolled();
    let now = 1_700_000_000;

    manager.verify_at(&code_at(now + STEP_SECS), now).unwrap();
    assert!(matches!(
        manager.verify_at(&code_at(now), now),
        Err(TotpError::InvalidCode)
    ));
    let later = now + STEP_SECS * 2;
    manager.verify_at(&code_at(later), later).unwrap();
}

#[test]
fn the_watermark_survives_a_reload() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("totp.json");
    let now = 1_700_000_000;
    let code = code_at(now);

    let first = TotpManager::new(path.clone(), KEY).unwrap();
    let sealed = seal(
        &KEY,
        PendingKind::Enroll,
        ENROLL_TX_TTL_SECS,
        BASE32_NOPAD.encode(RFC_SEED),
    )
    .unwrap();
    first
        .confirm_enrollment_at(&sealed, &code_at(0), 0)
        .unwrap();
    first.verify_at(&code, now).unwrap();

    let reopened = TotpManager::new(path, KEY).unwrap();
    assert!(reopened.is_enrolled());
    assert!(
        matches!(reopened.verify_at(&code, now), Err(TotpError::InvalidCode)),
        "the replay watermark must be persisted, not just cached"
    );
}

// -- enrollment -------------------------------------------------------------

#[test]
fn a_fresh_store_is_not_enrolled() {
    let (manager, _dir) = manager();
    assert!(!manager.is_enrolled());
    assert!(matches!(
        manager.verify_at(&code_at(0), 0),
        Err(TotpError::NotEnrolled)
    ));
    assert!(matches!(manager.start_login(), Err(TotpError::NotEnrolled)));
}

#[test]
fn confirming_with_a_wrong_code_persists_nothing() {
    let (manager, _dir) = manager();
    let (start, sealed) = manager.start_enrollment().unwrap();
    assert!(!start.secret.is_empty());

    assert!(matches!(
        manager.confirm_enrollment_at(&sealed, "000000", 1_700_000_000),
        Err(TotpError::InvalidCode)
    ));
    assert!(!manager.is_enrolled());
    assert!(!manager.status().unwrap().enrolled);
}

#[test]
fn the_confirming_code_cannot_be_reused_to_sign_in() {
    let (manager, _dir) = manager();
    let (start, sealed) = manager.start_enrollment().unwrap();
    let secret = BASE32_NOPAD.decode(start.secret.as_bytes()).unwrap();
    let now = 1_700_000_000;
    let code = String::from_utf8(format_code(hotp(&secret, step_at(now))).to_vec()).unwrap();

    manager.confirm_enrollment_at(&sealed, &code, now).unwrap();
    assert!(manager.is_enrolled());
    assert!(
        matches!(manager.verify_at(&code, now), Err(TotpError::InvalidCode)),
        "enrollment must seed the watermark with the confirming step"
    );
}

#[test]
fn replacing_keeps_the_old_secret_until_the_new_code_verifies() {
    let (manager, _dir, _) = enrolled();
    let now = 1_700_000_000;

    let (_start, sealed) = manager.start_enrollment().unwrap();
    assert!(matches!(
        manager.confirm_enrollment_at(&sealed, "000000", now),
        Err(TotpError::InvalidCode)
    ));

    // The original authenticator still works.
    manager.verify_at(&code_at(now), now).unwrap();
}

#[test]
fn replacing_invalidates_the_previous_authenticator() {
    let (manager, _dir, _) = enrolled();
    let now = 1_700_000_000;

    let (start, sealed) = manager.start_enrollment().unwrap();
    let new_secret = BASE32_NOPAD.decode(start.secret.as_bytes()).unwrap();
    let new_code =
        String::from_utf8(format_code(hotp(&new_secret, step_at(now))).to_vec()).unwrap();
    manager
        .confirm_enrollment_at(&sealed, &new_code, now)
        .unwrap();

    let later = now + STEP_SECS * 2;
    assert!(
        matches!(
            manager.verify_at(&code_at(later), later),
            Err(TotpError::InvalidCode)
        ),
        "the replaced secret must stop working"
    );
    let new_later =
        String::from_utf8(format_code(hotp(&new_secret, step_at(later))).to_vec()).unwrap();
    manager.verify_at(&new_later, later).unwrap();
}

// -- sealed state -----------------------------------------------------------

#[test]
fn a_pending_login_cannot_be_opened_as_an_enrollment() {
    let (manager, _dir, _) = enrolled();
    let login = manager.start_login().unwrap();

    assert!(
        matches!(
            manager.confirm_enrollment_at(&login, &code_at(1_700_000_000), 1_700_000_000),
            Err(TotpError::Invalid(_))
        ),
        "the kind discriminator must keep the two ceremonies apart"
    );
}

#[test]
fn an_enrollment_blob_cannot_be_opened_as_a_pending_login() {
    let (manager, _dir, _) = enrolled();
    let (_start, enroll) = manager.start_enrollment().unwrap();

    assert!(matches!(
        manager.open_login(&enroll),
        Err(TotpError::Invalid(_))
    ));
}

#[test]
fn pending_state_expires_and_tampering_is_rejected() {
    let (manager, _dir, _) = enrolled();

    let stale = seal(&KEY, PendingKind::Login, 0, ()).unwrap();
    assert!(matches!(
        manager.open_login(&stale),
        Err(TotpError::Invalid(_))
    ));

    assert!(matches!(
        manager.open_login("not-a-sealed-value"),
        Err(TotpError::Invalid(_))
    ));

    let other_key = seal(&[9u8; 32], PendingKind::Login, 300, ()).unwrap();
    assert!(matches!(
        manager.open_login(&other_key),
        Err(TotpError::Invalid(_))
    ));
}

// -- input handling ---------------------------------------------------------

#[test]
fn malformed_codes_are_rejected() {
    let (manager, _dir, _) = enrolled();
    let now = 1_700_000_000;
    for bad in ["", "12345", "1234567", "12345a", "abcdef"] {
        assert!(
            matches!(manager.verify_at(bad, now), Err(TotpError::InvalidCode)),
            "{bad:?} must be rejected"
        );
        manager.reset_throttle();
    }
}

#[test]
fn spacing_in_a_typed_code_is_tolerated() {
    let (manager, _dir, _) = enrolled();
    let now = 1_700_000_000;
    let code = code_at(now);
    let spaced = format!("{} {}", &code[..3], &code[3..]);
    manager.verify_at(&spaced, now).unwrap();
}

// -- throttle ---------------------------------------------------------------

#[test]
fn consecutive_failures_trigger_a_cooldown() {
    let (manager, _dir, _) = enrolled();
    let now = 1_700_000_000;

    for _ in 0..(MAX_FAILURES - 1) {
        assert!(matches!(
            manager.verify_at("000000", now),
            Err(TotpError::InvalidCode)
        ));
    }
    assert!(matches!(
        manager.verify_at("000000", now),
        Err(TotpError::Locked)
    ));

    // Even a correct code is refused while the cooldown runs.
    assert!(matches!(
        manager.verify_at(&code_at(now), now),
        Err(TotpError::Locked)
    ));

    // ...and works again once it lapses.
    let after = now + MAX_COOLDOWN_SECS + 1;
    manager.verify_at(&code_at(after), after).unwrap();
}

#[test]
fn a_success_clears_the_failure_count() {
    let (manager, _dir, _) = enrolled();
    let now = 1_700_000_000;

    for _ in 0..(MAX_FAILURES - 1) {
        let _ = manager.verify_at("000000", now);
    }
    manager.verify_at(&code_at(now), now).unwrap();

    // The counter restarted, so the next wrong code is not an immediate lock.
    let later = now + STEP_SECS;
    assert!(matches!(
        manager.verify_at("000000", later),
        Err(TotpError::InvalidCode)
    ));
}

// -- file -------------------------------------------------------------------

#[test]
fn a_file_sealed_with_another_key_reports_clearly() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("totp.json");

    let first = TotpManager::new(path.clone(), KEY).unwrap();
    let (start, sealed) = first.start_enrollment().unwrap();
    let secret = BASE32_NOPAD.decode(start.secret.as_bytes()).unwrap();
    let code = String::from_utf8(format_code(hotp(&secret, step_at(0))).to_vec()).unwrap();
    first.confirm_enrollment_at(&sealed, &code, 0).unwrap();

    let error = match TotpManager::new(path, [1u8; 32]) {
        Ok(_) => panic!("a file sealed with another key must not open"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("WF_SECRET_KEY"), "{error}");
}

#[test]
fn the_file_sits_beside_the_database() {
    assert_eq!(
        totp_file_path("/var/lib/wealthfolio/app.db"),
        Path::new("/var/lib/wealthfolio/totp.json")
    );
    assert_eq!(totp_file_path("app.db"), Path::new("./totp.json"));
}

#[test]
fn the_otpauth_uri_spells_out_every_parameter() {
    let uri = otpauth_uri("JBSWY3DPEHPK3PXP");
    for part in [
        "otpauth://totp/Wealthfolio:wealthfolio",
        "secret=JBSWY3DPEHPK3PXP",
        "issuer=Wealthfolio",
        "algorithm=SHA1",
        "digits=6",
        "period=30",
    ] {
        assert!(uri.contains(part), "{uri} is missing {part}");
    }
}

#[test]
fn the_display_secret_is_grouped_in_fours() {
    assert_eq!(
        format_secret_for_display("JBSWY3DPEHPK3PXP"),
        "JBSW Y3DP EHPK 3PXP"
    );
}
