//! `lanpull service` — thin wrappers over systemctl and journalctl.

use std::io::IsTerminal as _;
use std::process::{Command, Stdio};

use clap::Subcommand;
use lanpull_core::error::{Error, Result};
use lanpull_core::timeutil;
use serde::Serialize;

use crate::cli::Outcome;

/// `service start|stop|restart` payload.
#[derive(Debug, Serialize)]
struct ServiceAction {
    service: &'static str,
    action: String,
}

/// `service status|logs` payload.
#[derive(Debug, Serialize)]
struct ServiceInfo {
    service: &'static str,
}

/// The systemd unit name.
const SERVICE: &str = "lanpull.service";
/// The group whose members may read the system journal.
const JOURNAL_GROUP: &str = "systemd-journal";

/// Service operations.
#[derive(Debug, Subcommand)]
pub enum ServiceCommand {
    /// Start the service.
    Start,
    /// Stop the service.
    Stop,
    /// Restart the service.
    Restart,
    /// Show the service status.
    Status,
    /// Follow the service log.
    Logs(LogsArgs),
}

impl ServiceCommand {
    /// The canonical dotted path of this command.
    pub const fn path(&self) -> &'static str {
        match self {
            Self::Start => "service start",
            Self::Stop => "service stop",
            Self::Restart => "service restart",
            Self::Status => "service status",
            Self::Logs(_) => "service logs",
        }
    }
}

/// Arguments for `service logs`.
#[derive(Debug, clap::Args)]
pub struct LogsArgs {
    /// Number of most recent journal entries to show.
    #[arg(long, short = 'n', value_name = "N")]
    pub lines: Option<usize>,
    /// Only show entries newer than this duration (for example `1h`) or timestamp.
    #[arg(long)]
    pub since: Option<String>,
    /// Follow the log. It is followed by default only on a terminal; a
    /// non-interactive caller gets a finite snapshot.
    #[arg(long, conflicts_with = "no_follow")]
    pub follow: bool,
    /// Do not follow the log.
    #[arg(long)]
    pub no_follow: bool,
    /// Minimum priority, for example `err`, `warning`, or `info`.
    #[arg(long)]
    pub priority: Option<String>,
}

/// Dispatch a service operation.
pub fn run(command: ServiceCommand) -> Result<Outcome> {
    match command {
        ServiceCommand::Start => control("start", "started"),
        ServiceCommand::Stop => control("stop", "stopped"),
        ServiceCommand::Restart => control("restart", "restarted"),
        ServiceCommand::Status => systemctl_stream(&[
            "--no-pager".to_string(),
            "status".to_string(),
            SERVICE.to_string(),
        ]),
        ServiceCommand::Logs(args) => {
            let follow = args.follow || (!args.no_follow && std::io::stdout().is_terminal());
            journal(&journal_args(&args, follow))
        }
    }
}

/// Build the `journalctl` argument list for `service logs`.
///
/// A `--since` value that parses as a duration becomes an absolute `@<epoch>`,
/// so it does not depend on `journalctl`'s English time parser; any other value
/// is passed through unchanged.
fn journal_args(args: &LogsArgs, follow: bool) -> Vec<String> {
    let mut out = vec![
        "--no-pager".to_string(),
        "-u".to_string(),
        SERVICE.to_string(),
    ];
    if let Some(lines) = args.lines {
        out.push("-n".to_string());
        out.push(lines.to_string());
    }
    if let Some(since) = &args.since {
        out.push("--since".to_string());
        out.push(journal_since(since));
    }
    if let Some(priority) = &args.priority {
        out.push("-p".to_string());
        out.push(priority.clone());
    }
    if follow {
        out.push("-f".to_string());
    }
    out
}

/// Translate a duration into a journalctl `@<epoch>` filter, or pass it through.
fn journal_since(value: &str) -> String {
    timeutil::parse_duration_secs(value).map_or_else(
        |_| value.to_string(),
        |seconds| format!("@{}", timeutil::now_unix().saturating_sub(seconds)),
    )
}

/// Run a mutating systemctl verb, capturing its output and reporting one line.
#[allow(clippy::disallowed_methods)] // the CLI is the one crate that may spawn `systemctl`
fn control(verb: &str, past: &str) -> Result<Outcome> {
    let output = Command::new("systemctl")
        .arg(verb)
        .arg(SERVICE)
        .output()
        .map_err(|e| Error::Server(format!("could not run systemctl: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        if detail.contains("Interactive authentication required")
            || detail.contains("Access denied")
        {
            return Err(Error::Server(format!(
                "systemctl {verb} {SERVICE} needs authorization: {detail}; \
                 install the lanpull polkit rule with 'make install'"
            )));
        }
        return Err(Error::Server(format!(
            "systemctl {verb} {SERVICE} failed: {detail}"
        )));
    }
    Ok(Outcome::new()
        .line(format!("service {SERVICE} {past}"))
        .with_data(&ServiceAction {
            service: SERVICE,
            action: verb.to_string(),
        }))
}

/// Run a read-only systemctl verb, forwarding its output to the terminal.
///
/// `status` is a pass-through: its human output *is* the result, so it writes
/// straight to the inherited stdio and returns an empty outcome instead of
/// buffering it. This is the documented exception to the `--json` envelope
/// contract.
#[allow(clippy::disallowed_methods)] // the CLI is the one crate that may spawn `systemctl`
fn systemctl_stream(args: &[String]) -> Result<Outcome> {
    let status = Command::new("systemctl")
        .args(args)
        .status()
        .map_err(|e| Error::Server(format!("could not run systemctl: {e}")))?;
    if !status.success() {
        // `systemctl status` exits non-zero for an inactive unit; that is a
        // useful result, not a failure.
        tracing::debug!("systemctl {} exited with {status}", args.join(" "));
    }
    Ok(Outcome::new().with_data(&ServiceInfo { service: SERVICE }))
}

/// Stream the system journal for the unit.
///
/// `journalctl` is tried first. When the current session does not have the
/// `systemd-journal` group yet (a fresh `make install` adds the operator but the
/// process still carries the old group set), retry through `sg` so an agent can
/// read logs without logging in again. The retry only runs when the operator is
/// actually listed as a member, so `sg` never prompts for a password.
#[allow(clippy::disallowed_methods)] // the CLI is the one crate that may spawn `journalctl`
fn journal(args: &[String]) -> Result<Outcome> {
    let status = Command::new("journalctl")
        .args(args)
        .stdin(Stdio::null())
        .status()
        .map_err(|e| Error::Server(format!("could not run journalctl: {e}")))?;
    if status.success() {
        return Ok(Outcome::new().with_data(&ServiceInfo { service: SERVICE }));
    }

    if group_member(JOURNAL_GROUP) {
        let command = journal_command(args);
        let retried = Command::new("sg")
            .arg(JOURNAL_GROUP)
            .arg("-c")
            .arg(&command)
            .stdin(Stdio::null())
            .status()
            .map_err(|e| Error::Server(format!("could not run sg: {e}")))?;
        if retried.success() {
            return Ok(Outcome::new().with_data(&ServiceInfo { service: SERVICE }));
        }
    }

    Err(Error::Server(format!(
        "journalctl -u {SERVICE} failed; join the '{JOURNAL_GROUP}' group \
         (for example with 'make install') and retry"
    )))
}

/// Build a shell command line for the `sg` retry.
fn journal_command(args: &[String]) -> String {
    let mut command = String::from("journalctl");
    for arg in args {
        command.push(' ');
        command.push_str(&shell_quote(arg));
    }
    command
}

/// Quote one argument for a POSIX shell command string.
fn shell_quote(value: &str) -> String {
    let mut quoted = String::from("'");
    for character in value.chars() {
        if character == '\'' {
            quoted.push_str("'\\''");
        } else {
            quoted.push(character);
        }
    }
    quoted.push('\'');
    quoted
}

/// Return whether the current user is root or is listed in `group`.
fn group_member(group: &str) -> bool {
    let Some(uid) = effective_uid() else {
        return false;
    };
    if uid == 0 {
        return true;
    }
    let user = std::fs::read_to_string("/etc/passwd")
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                let mut fields = line.split(':');
                let name = fields.next()?;
                let _password = fields.next()?;
                let entry_uid = fields.next()?.parse::<u32>().ok()?;
                (entry_uid == uid).then(|| name.to_string())
            })
        });
    let Some(user) = user else {
        return false;
    };
    let Ok(text) = std::fs::read_to_string("/etc/group") else {
        return false;
    };
    text.lines().any(|line| {
        let mut fields = line.split(':');
        let name = fields.next().unwrap_or_default();
        if name != group {
            return false;
        }
        let _password = fields.next();
        let _gid = fields.next();
        fields
            .next()
            .is_some_and(|members| members.split(',').any(|member| member == user))
    })
}

/// The process's effective UID, read from `/proc/self/status`.
fn effective_uid() -> Option<u32> {
    std::fs::read_to_string("/proc/self/status")
        .ok()?
        .lines()
        .find_map(|line| {
            line.strip_prefix("Uid:")?
                .split_whitespace()
                .nth(1)?
                .parse::<u32>()
                .ok()
        })
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::missing_assert_message
    )]

    use super::*;

    fn args() -> LogsArgs {
        LogsArgs {
            lines: None,
            since: None,
            follow: false,
            no_follow: false,
            priority: None,
        }
    }

    #[test]
    fn default_follows_the_unit() {
        assert_eq!(
            journal_args(&args(), true),
            vec![
                "--no-pager".to_string(),
                "-u".to_string(),
                SERVICE.to_string(),
                "-f".to_string()
            ]
        );
    }

    #[test]
    fn no_follow_omits_the_follow_flag() {
        let mut value = args();
        value.no_follow = true;
        assert_eq!(
            journal_args(&value, false),
            vec![
                "--no-pager".to_string(),
                "-u".to_string(),
                SERVICE.to_string()
            ]
        );
    }

    #[test]
    fn lines_priority_and_since_are_mapped() {
        let value = LogsArgs {
            lines: Some(100),
            since: Some("3600s".to_string()),
            follow: false,
            no_follow: true,
            priority: Some("err".to_string()),
        };
        let built = journal_args(&value, false);
        assert_eq!(built[0], "--no-pager");
        assert_eq!(built[1], "-u");
        assert_eq!(built[2], SERVICE);
        assert!(built.contains(&"-n".to_string()));
        assert!(built.contains(&"100".to_string()));
        assert!(built.contains(&"-p".to_string()));
        assert!(built.contains(&"err".to_string()));
        assert!(built.iter().any(|arg| arg.starts_with('@')));
        assert!(!built.contains(&"-f".to_string()));
    }

    #[test]
    fn journal_command_quotes_arguments() {
        let command = journal_command(&[
            "-u".to_string(),
            "some unit".to_string(),
            "it's".to_string(),
        ]);
        assert_eq!(command, "journalctl '-u' 'some unit' 'it'\\''s'");
    }
}
