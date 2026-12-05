//! Shared validation for account and group names used by the CLI.

use lanpull_core::clients::{ACCOUNT_NAME_PATTERN, valid_account_name};
use lanpull_core::config::valid_share_name;
use lanpull_core::error::{Error, Result};

/// Refuse an account name that is unsafe as a path or record field.
pub fn account(name: &str) -> Result<()> {
    if valid_account_name(name) {
        Ok(())
    } else {
        Err(Error::Config(format!(
            "invalid account name '{name}': must match {ACCOUNT_NAME_PATTERN}"
        )))
    }
}

/// Refuse a group name that does not match the shared identifier grammar.
pub fn group(name: &str) -> Result<()> {
    if valid_share_name(name) {
        Ok(())
    } else {
        Err(Error::Config(format!("invalid group name: {name}")))
    }
}
