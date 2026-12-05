//! Account preflight checks that do not need the CLI.
//!
//! These live in an integration test so the production account module keeps its
//! structural-load budget.

#![allow(clippy::unwrap_used, clippy::missing_assert_message)]

use std::collections::BTreeMap;

use lanpull_core::account::{self, clients::Clients};
use lanpull_core::config::Config;

fn config(dir: &std::path::Path) -> Config {
    let state = dir.join("state");
    std::fs::create_dir_all(state.join("client")).unwrap();
    std::fs::write(state.join("client").join("pull.py"), b"script").unwrap();
    Config {
        shares: BTreeMap::from([("reports".to_string(), dir.join("share"))]),
        state_dir: state.clone(),
        bind: "127.0.0.1".parse().unwrap(),
        port: 8000,
        server_ip: "127.0.0.1".parse().unwrap(),
        cert_path: state.join("server.crt"),
        key_path: state.join("server.key"),
        clients_path: dir.join("lanpull.clients"),
        access_path: dir.join("lanpull.access.json"),
        networks_path: dir.join("lanpull.networks.json"),
        audit_log: state.join("access.log"),
    }
}

#[test]
fn preflight_rejects_an_account_without_effective_rules() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path());
    let accounts = Clients::new();
    let error = account::preflight(&config, &accounts, "alpha").unwrap_err();
    assert!(
        error.to_string().contains("has no access"),
        "unexpected error: {error}"
    );
}

#[test]
fn preflight_reports_a_missing_client_bundle() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path());
    std::fs::remove_file(config.state_dir.join("client").join("pull.py")).unwrap();
    let accounts = Clients::new();
    let error = account::preflight(&config, &accounts, "alpha").unwrap_err();
    assert!(
        error.to_string().contains("client bundle not staged"),
        "unexpected error: {error}"
    );
}

#[test]
fn preflight_rejects_an_existing_account() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(dir.path());
    let mut accounts = Clients::new();
    accounts.insert(lanpull_core::clients::Account {
        name: "alpha".to_string(),
        hash: "hash".to_string(),
        allowed_ip: None,
        local: false,
    });
    let error = account::preflight(&config, &accounts, "alpha").unwrap_err();
    assert!(
        error.to_string().contains("already exists"),
        "unexpected error: {error}"
    );
}
