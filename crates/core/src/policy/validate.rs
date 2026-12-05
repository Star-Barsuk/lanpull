//! Structural validation for the access policy.
//!
//! Kept in its own module so the policy model in `mod.rs` stays small; the
//! rules here are the same ones `Policy::validate` documents.

use std::collections::{BTreeMap, BTreeSet};

use crate::clients::valid_account_name;
use crate::config::valid_share_name;
use crate::error::{Error, Result};
use crate::glob::Glob;

use super::{Deltas, Group, Policy};

/// Validate group definitions, member names, and membership cycles.
pub(super) fn groups(policy: &Policy) -> Result<()> {
    for (name, definition) in &policy.groups {
        if !valid_share_name(name) {
            return Err(Error::Config(format!(
                "invalid group name '{name}' in access policy"
            )));
        }
        validate_members(name, definition)?;
    }
    let mut visiting = BTreeSet::new();
    let mut visited = BTreeSet::new();
    for name in policy.groups.keys() {
        detect_cycle(name, &policy.groups, &mut visiting, &mut visited)?;
    }
    Ok(())
}

/// Validate group member names.
fn validate_members(name: &str, definition: &Group) -> Result<()> {
    for member in &definition.members {
        if !valid_account_name(member) {
            return Err(Error::Config(format!(
                "invalid member '{member}' in group '{name}'"
            )));
        }
    }
    Ok(())
}

/// Depth-first cycle detection over group membership.
fn detect_cycle(
    name: &str,
    groups: &BTreeMap<String, Group>,
    visiting: &mut BTreeSet<String>,
    visited: &mut BTreeSet<String>,
) -> Result<()> {
    if visited.contains(name) || !groups.contains_key(name) {
        return Ok(());
    }
    if !visiting.insert(name.to_string()) {
        return Err(Error::Config(format!(
            "cyclic group membership at '{name}'"
        )));
    }
    if let Some(group) = groups.get(name) {
        for member in &group.members {
            if groups.contains_key(member) {
                detect_cycle(member, groups, visiting, visited)?;
            }
        }
    }
    visiting.remove(name);
    visited.insert(name.to_string());
    Ok(())
}

/// Validate every share policy and its deltas.
pub(super) fn shares(policy: &Policy) -> Result<()> {
    for (share, share_policy) in &policy.shares {
        if !valid_share_name(share) {
            return Err(Error::Config(format!(
                "invalid share name '{share}' in access policy"
            )));
        }
        for path in &share_policy.public {
            validate_path(share, path)?;
        }
        for (account, deltas) in &share_policy.clients {
            validate_deltas(share, account, deltas, false)?;
        }
        for (group, deltas) in &share_policy.groups {
            validate_deltas(share, group, deltas, true)?;
        }
    }
    Ok(())
}

/// Validate one share-relative path using the glob grammar.
fn validate_path(share: &str, path: &str) -> Result<()> {
    Glob::parse(path)
        .map_err(|e| Error::Config(format!("invalid path '{path}' in share '{share}': {e}")))?;
    Ok(())
}

/// Validate a principal name and every path in its deltas.
fn validate_deltas(share: &str, principal: &str, deltas: &Deltas, group: bool) -> Result<()> {
    let valid = if group {
        valid_share_name(principal)
    } else {
        valid_account_name(principal)
    };
    if !valid {
        let kind = if group { "group" } else { "account" };
        return Err(Error::Config(format!(
            "invalid {kind} name '{principal}' in share '{share}'"
        )));
    }
    for path in deltas.add.iter().chain(&deltas.remove) {
        validate_path(share, path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::missing_assert_message)]

    use super::*;
    use crate::policy::{Policy, SharePolicy};

    #[test]
    fn a_valid_policy_passes() {
        let mut policy = Policy::new();
        let share = policy.share_mut("reports").unwrap();
        share.public.insert("**".to_string());
        share.clients.insert("alpha".to_string(), Deltas::default());
        share.groups.insert("staff".to_string(), Deltas::default());
        policy.group_mut("staff").unwrap();
        assert!(groups(&policy).is_ok());
        assert!(shares(&policy).is_ok());
    }

    #[test]
    fn invalid_group_names_and_members_are_rejected() {
        let mut bad_name = Policy::new();
        bad_name.groups.insert("Bad".to_string(), Group::default());
        assert!(groups(&bad_name).is_err());

        let mut bad_member = Policy::new();
        bad_member
            .group_mut("staff")
            .unwrap()
            .members
            .insert("../escape".to_string());
        assert!(groups(&bad_member).is_err());
    }

    #[test]
    fn cyclic_groups_are_rejected() {
        let mut policy = Policy::new();
        policy
            .group_mut("a")
            .unwrap()
            .members
            .insert("b".to_string());
        policy
            .group_mut("b")
            .unwrap()
            .members
            .insert("a".to_string());
        assert!(groups(&policy).is_err());
    }

    #[test]
    fn invalid_share_and_principal_names_are_rejected() {
        let mut bad_share = Policy::new();
        bad_share
            .shares
            .insert("Bad".to_string(), SharePolicy::default());
        assert!(shares(&bad_share).is_err());

        let mut bad_account = Policy::new();
        bad_account
            .share_mut("reports")
            .unwrap()
            .clients
            .insert("../escape".to_string(), Deltas::default());
        assert!(shares(&bad_account).is_err());

        let mut bad_group = Policy::new();
        bad_group
            .share_mut("reports")
            .unwrap()
            .groups
            .insert("Bad".to_string(), Deltas::default());
        assert!(shares(&bad_group).is_err());
    }

    #[test]
    fn invalid_paths_in_deltas_are_rejected() {
        let mut policy = Policy::new();
        let share = policy.share_mut("reports").unwrap();
        share.public.insert("_lanpull/leak".to_string());
        assert!(shares(&policy).is_err());
    }
}
