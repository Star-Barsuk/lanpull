//! `lanpull account passwd` — password rotation and staged-auth refresh.

use std::path::Path;

use lanpull_core::clients::{self, Clients};
use lanpull_core::config::Config;
use lanpull_core::error::Result;
use serde::Serialize;

use crate::cli::Outcome;
use crate::cli::names;

/// `account passwd` payload (never carries the password).
#[derive(Debug, Serialize)]
struct AccountPasswd {
    account: String,
    staged: bool,
}

/// Rotate an account password and refresh its staged auth file.
///
/// When the staging folder is missing and `--output <dir>` is given, the whole
/// folder is rebuilt from the current configuration; otherwise the rotated
/// password is only written when the folder already exists.
pub fn run(config_path: &Path, name: &str, output: Option<&Path>) -> Result<Outcome> {
    names::account(name)?;
    let config = Config::load(config_path)?;
    let mut accounts = Clients::load(&config.clients_path)?;
    let Some(account) = accounts.get(name) else {
        return Err(lanpull_core::error::Error::Account(format!(
            "no such account: {name}"
        )));
    };
    let old_hash = account.hash.clone();
    let password = clients::generate_password();
    let hash = clients::hash_password(&password)?;
    // The password is a secret: it goes to stderr (diagnostics) so it never
    // lands in stdout data or the JSON envelope. Print it before the fallible
    // staging work so a later failure cannot lose the only copy.
    eprintln!("password for {name}: {password}");

    let new_auth = format!("{name}:{password}\n");
    let staging = config.state_dir.join("client-ready").join(name);
    let staged = staging.join("auth");
    let staged_present = staged.is_file();

    if staged_present {
        rotate_staged(&config, &mut accounts, name, &old_hash, hash, &new_auth)?;
    } else if let Some(output) = output {
        rotate_restaged(
            &config,
            &mut accounts,
            name,
            &old_hash,
            hash,
            output,
            &new_auth,
        )?;
    } else {
        accounts.set_hash(name, hash);
        accounts.save(&config.clients_path)?;
    }
    finish(name, staged_present, staged.is_file())
}

/// Apply a rotation when the staging folder already has an auth file.
fn rotate_staged(
    config: &Config,
    accounts: &mut Clients,
    name: &str,
    old_hash: &str,
    hash: String,
    new_auth: &str,
) -> Result<()> {
    let staged = config
        .state_dir
        .join("client-ready")
        .join(name)
        .join("auth");
    // Refresh generated files first; this keeps the old auth and hash
    // consistent until the new password is fully applied.
    lanpull_core::account::refresh_staging(config, name)?;
    let old_auth = std::fs::read(&staged).ok();
    accounts.set_hash(name, hash);
    accounts.save(&config.clients_path)?;
    if let Err(e) = lanpull_core::atomic::write_private(&staged, new_auth.as_bytes()) {
        restore_hash(accounts, config, name, old_hash);
        if let Some(old) = old_auth {
            let _ = lanpull_core::atomic::write_private(&staged, &old);
        }
        return Err(e);
    }
    Ok(())
}

/// Rebuild a missing staging folder while applying a rotation.
fn rotate_restaged(
    config: &Config,
    accounts: &mut Clients,
    name: &str,
    old_hash: &str,
    hash: String,
    output: &Path,
    new_auth: &str,
) -> Result<()> {
    accounts.set_hash(name, hash);
    accounts.save(&config.clients_path)?;
    if let Err(e) = lanpull_core::account::restage(config, name, output, new_auth) {
        restore_hash(accounts, config, name, old_hash);
        // The folder did not have a valid auth before; never leave the new
        // plaintext credential behind after a failed rotation.
        let _ = std::fs::remove_dir_all(config.state_dir.join("client-ready").join(name));
        return Err(e);
    }
    Ok(())
}

/// Build the `account passwd` result.
fn finish(name: &str, staged_before: bool, staged_after: bool) -> Result<Outcome> {
    let mut outcome = Outcome::new().line(if staged_before || staged_after {
        format!("rotated password for {name} (auth file updated)")
    } else {
        format!("rotated password for {name}")
    });
    if !staged_before && !staged_after {
        outcome = outcome.warn(format!(
            "no staged folder for {name}; pass --output <dir> to rebuild it"
        ));
    }
    outcome.set_data(&AccountPasswd {
        account: name.to_string(),
        staged: staged_after,
    })?;
    Ok(outcome)
}

/// Best-effort restore of the previous password hash after a failed rotation.
fn restore_hash(accounts: &mut Clients, config: &Config, name: &str, old_hash: &str) {
    accounts.set_hash(name, old_hash.to_string());
    if let Err(e) = accounts.save(&config.clients_path) {
        tracing::warn!(account = name, error = %e, "could not restore the previous password hash");
    }
}
