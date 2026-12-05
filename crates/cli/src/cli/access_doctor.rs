//! `lanpull access doctor` — consistency checks for the access policy.
//!
//! Kept separate from the policy editors so the command surface stays small.

use std::collections::BTreeSet;
use std::path::Path;

use lanpull_core::clients::Clients;
use lanpull_core::config::Config;
use lanpull_core::error::Result;
use lanpull_core::policy::{self, Policy, SharePolicy};
use serde::Serialize;

use crate::cli::Outcome;

/// `access doctor` payload.
#[derive(Debug, Serialize)]
struct AccessDoctor {
    warnings: Vec<String>,
}

/// Check the policy for unknown shares, missing files, and empty accounts.
pub fn run(config_path: &Path) -> Result<Outcome> {
    let config = Config::load(config_path)?;
    let policy = Policy::load(&config.access_path)?;
    let clients = Clients::load(&config.clients_path)?;

    let mut warnings = unknown_share_warnings(&config, &policy);
    warnings.extend(share_warnings(&config, &policy, &clients));
    warnings.extend(membership_warnings(&policy, &clients));
    warnings.extend(account_warnings(&policy, &clients)?);
    finish(warnings)
}

/// Warn about policy shares the configuration no longer serves.
fn unknown_share_warnings(config: &Config, policy: &Policy) -> Vec<String> {
    policy
        .shares
        .keys()
        .filter(|share| !config.shares.contains_key(*share))
        .map(|share| format!("policy references unknown share {share}"))
        .collect()
}

/// Warn about per-share policy entries.
fn share_warnings(config: &Config, policy: &Policy, clients: &Clients) -> Vec<String> {
    let mut warnings = Vec::new();
    for (share, share_policy) in &policy.shares {
        let Some(root) = config.shares.get(share) else {
            continue;
        };
        public_warnings(root, share, &share_policy.public, &mut warnings);
        client_delta_warnings(root, share, share_policy, clients, &mut warnings);
        group_delta_warnings(root, share, share_policy, policy, &mut warnings);
    }
    warnings
}

/// Warn about missing public paths.
fn public_warnings(
    root: &Path,
    share: &str,
    public: &BTreeSet<String>,
    warnings: &mut Vec<String>,
) {
    for path in public {
        check_exists(root, share, path, warnings);
    }
}

/// Warn about per-account deltas.
fn client_delta_warnings(
    root: &Path,
    share: &str,
    share_policy: &SharePolicy,
    clients: &Clients,
    warnings: &mut Vec<String>,
) {
    for (account, deltas) in &share_policy.clients {
        if clients.get(account).is_none() {
            warnings.push(format!("policy references unknown account {account}"));
        }
        for path in &deltas.add {
            check_exists(root, share, path, warnings);
        }
        for path in &deltas.remove {
            if removal_is_inconsistent(share_policy, path) {
                warnings.push(format!(
                    "{account}: removes {share}:{path} which is not in the public set"
                ));
            }
        }
    }
}

/// Warn about per-group deltas.
fn group_delta_warnings(
    root: &Path,
    share: &str,
    share_policy: &SharePolicy,
    policy: &Policy,
    warnings: &mut Vec<String>,
) {
    for (group, deltas) in &share_policy.groups {
        if !policy.groups.contains_key(group) {
            warnings.push(format!("policy references unknown group {group}"));
        }
        for path in &deltas.add {
            check_exists(root, share, path, warnings);
        }
        for path in &deltas.remove {
            if removal_is_inconsistent(share_policy, path) {
                warnings.push(format!(
                    "{group}: removes {share}:{path} which is not in the public set"
                ));
            }
        }
    }
}

/// Warn about group definitions and their members.
fn membership_warnings(policy: &Policy, clients: &Clients) -> Vec<String> {
    let mut warnings = Vec::new();
    for (group, definition) in &policy.groups {
        for member in &definition.members {
            if clients.get(member).is_none() && !policy.groups.contains_key(member) {
                warnings.push(format!("group {group} references unknown member {member}"));
            }
        }
        if definition.members.is_empty() {
            warnings.push(format!("group {group} has no members"));
        }
    }
    warnings
}

/// Warn about accounts that can pull nothing.
fn account_warnings(policy: &Policy, clients: &Clients) -> Result<Vec<String>> {
    let access = policy.expand(clients)?;
    Ok(clients
        .iter()
        .filter(|account| !access.has_rules(&account.name))
        .map(|account| format!("account {} can pull nothing", account.name))
        .collect())
}

/// Build the summary outcome.
fn finish(warnings: Vec<String>) -> Result<Outcome> {
    let summary = if warnings.is_empty() {
        "access policy looks consistent".to_string()
    } else {
        format!("{} warning(s)", warnings.len())
    };
    let mut outcome = Outcome::new().line(summary);
    outcome.set_data(&AccessDoctor {
        warnings: warnings.clone(),
    })?;
    outcome.warnings = warnings;
    Ok(outcome)
}

/// Return `true` when a removal names a path no public rule covers.
fn removal_is_inconsistent(policy: &SharePolicy, path: &str) -> bool {
    !policy.public.contains(path) && !policy.public_covers(path)
}

/// Check that a listed path exists under the share.
fn check_exists(root: &Path, share: &str, path: &str, warnings: &mut Vec<String>) {
    if path.contains('*') {
        return;
    }
    match policy::resolve(root, path) {
        Some(full) if full.is_file() => {}
        _ => warnings.push(format!("{share}: listed path does not exist: {path}")),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::missing_assert_message)]

    use super::*;

    #[test]
    fn a_removal_under_a_public_glob_is_consistent() {
        let mut covered = SharePolicy::default();
        covered.public.insert("**".to_string());
        assert!(!removal_is_inconsistent(&covered, "any/path.pdf"));

        let empty = SharePolicy::default();
        assert!(removal_is_inconsistent(&empty, "any/path.pdf"));
    }
}
