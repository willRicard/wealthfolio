use std::io::{IsTerminal, Write};

use super::{format_secret_for_display, totp_file_path, TotpError, TotpManager, DIGITS, STEP_SECS};

const USAGE: &str = "Usage: totp enroll [--replace] | totp status";

pub fn run(args: &[String]) -> anyhow::Result<()> {
    match args.first().map(String::as_str) {
        Some("enroll") => enroll(&args[1..]),
        Some("status") => status(),
        Some(other) => anyhow::bail!("Unknown TOTP command 'totp {other}'. {USAGE}"),
        None => anyhow::bail!("Missing TOTP command. {USAGE}"),
    }
}

fn manager() -> anyhow::Result<(TotpManager, std::path::PathBuf)> {
    dotenvy::dotenv().ok();
    let raw_secret_key = crate::config::load_secret_key(
        std::env::var_os("WF_SECRET_KEY"),
        std::env::var_os("WF_SECRET_KEY_FILE"),
    )
    .map_err(|e| anyhow::anyhow!("Failed to load the server secret key: {e}"))?;
    let (_, secrets_encryption_key) = crate::auth::derive_keys(&raw_secret_key);

    let db_path = crate::config::database_path_from_env()?;
    let path = totp_file_path(&db_path);

    if let Some(parent) = path.parent() {
        anyhow::ensure!(
            parent.as_os_str().is_empty() || parent.is_dir(),
            "The database directory {} does not exist. Check WF_DB_PATH / WF_DATA_DIR.",
            parent.display()
        );
    }

    let manager = TotpManager::new(path.clone(), secrets_encryption_key)?;
    Ok((manager, path))
}

fn status() -> anyhow::Result<()> {
    let (manager, path) = manager()?;
    let status = manager.status().map_err(|e| anyhow::anyhow!("{e}"))?;
    match status.created_at {
        Some(created_at) => println!(
            "Authenticator enrolled on {created_at} ({})",
            path.display()
        ),
        None => println!(
            "No authenticator is enrolled, so password sign-in is disabled.\n\
             Run `wealthfolio-server totp enroll` to enrol one."
        ),
    }
    Ok(())
}

fn enroll(options: &[String]) -> anyhow::Result<()> {
    let mut replace = false;
    for option in options {
        match option.as_str() {
            "--replace" if !replace => replace = true,
            other => anyhow::bail!("Unknown or repeated enroll option: {other}. {USAGE}"),
        }
    }

    let (manager, path) = manager()?;

    if manager.is_enrolled() && !replace {
        anyhow::bail!(
            "An authenticator is already enrolled ({}).\n\
             Replace it from Settings → Two-factor authentication, or re-run with --replace.",
            path.display()
        );
    }

    let (start, sealed) = manager
        .start_enrollment()
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    println!("\nScan this with your authenticator app:\n");
    println!("  {}\n", start.otpauth_uri);
    println!(
        "  Secret (manual entry): {}",
        format_secret_for_display(&start.secret)
    );
    println!("  Algorithm SHA1 · {DIGITS} digits · {STEP_SECS}s period\n");
    std::io::stdout().flush()?;

    if std::io::stdin().is_terminal() {
        eprint!("Enter the {DIGITS}-digit code to confirm: ");
        std::io::stderr().flush()?;
    }
    let mut code = String::new();
    std::io::stdin().read_line(&mut code)?;

    match manager.confirm_enrollment(&sealed, code.trim()) {
        Ok(_) => {}
        Err(TotpError::InvalidCode) => anyhow::bail!(
            "That code did not match. Nothing was changed — check the clock on \
             your device and run the command again."
        ),
        Err(other) => anyhow::bail!("{other}"),
    }

    println!("\n✓ Enrolled. Password sign-in now requires a code from this authenticator.");
    println!("  Wait for the next code before signing in: the one you just entered is spent.");
    println!("  Restart the server if it is running, so it picks up the new enrollment.");
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use super::run;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn a_missing_subcommand_is_an_error() {
        let error = run(&args(&[])).unwrap_err().to_string();
        assert!(error.contains("Missing TOTP command"), "{error}");
    }

    #[test]
    fn an_unknown_subcommand_is_an_error() {
        let error = run(&args(&["rotate"])).unwrap_err().to_string();
        assert!(error.contains("totp rotate"), "{error}");
    }

    #[test]
    fn an_unknown_enroll_option_is_an_error() {
        let error = run(&args(&["enroll", "--force"])).unwrap_err().to_string();
        assert!(error.contains("--force"), "{error}");
    }
}
