use std::io::IsTerminal;

/// Sentinel error type for commands that require explicit confirmation.
///
/// When a destructive command runs without a TTY and without --yes, this error
/// is returned. The classifier recognises it by downcasting, emits the
/// `confirmation_required` kind, and exits with code 2.
#[derive(Debug)]
pub struct ConfirmationRequired {
    pub resource: String,
}

impl std::fmt::Display for ConfirmationRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Deleting {} requires confirmation", self.resource)
    }
}

impl std::error::Error for ConfirmationRequired {}

/// A name that refers to more than one cached device.
///
/// Commands switch physical hardware, so none of the candidates is chosen.
#[derive(Debug)]
pub struct AmbiguousDevice {
    pub name: String,
    pub candidates: Vec<String>,
}

impl std::fmt::Display for AmbiguousDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "device name '{}' is ambiguous, nothing was changed. It matches: {}",
            self.name,
            self.candidates.join("; ")
        )
    }
}

impl std::error::Error for AmbiguousDevice {}

/// Flags or values a command cannot honour as given, on any device or on the
/// one they were aimed at.
#[derive(Debug)]
pub struct InvalidInput(pub String);

impl std::fmt::Display for InvalidInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for InvalidInput {}

/// A change over several devices that did not take on all of them.
#[derive(Debug)]
pub struct FailedMembers {
    /// How many devices the command tried.
    pub total: usize,
    /// Each device that failed, by name, and why.
    pub failed: Vec<(String, anyhow::Error)>,
}

impl std::fmt::Display for FailedMembers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let failed: Vec<String> = self
            .failed
            .iter()
            .map(|(device, error)| format!("{device} ({error:#})"))
            .collect();
        write!(
            f,
            "{} of {} devices failed: {}",
            self.failed.len(),
            self.total,
            failed.join(", ")
        )
    }
}

impl std::error::Error for FailedMembers {}

/// A restore in which at least one part of the backup could not be written.
#[derive(Debug)]
pub struct IncompleteRestore {
    pub device: String,
    pub report: shelly_core::RestoreReport,
}

impl std::fmt::Display for IncompleteRestore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let failed: Vec<String> = self
            .report
            .failed
            .iter()
            .map(|(part, reason)| format!("{part} ({reason})"))
            .collect();
        write!(
            f,
            "{}: config restore incomplete. failed: {}",
            self.device,
            failed.join(", ")
        )?;
        for (label, parts) in [
            ("restored", &self.report.restored),
            ("not restored", &self.report.not_restored),
        ] {
            if !parts.is_empty() {
                write!(f, "; {label}: {}", parts.join(", "))?;
            }
        }
        Ok(())
    }
}

impl std::error::Error for IncompleteRestore {}

/// Check whether the caller passed `--yes` or is running interactively.
///
/// Destructive commands call this before any network side-effects. Without a TTY
/// and without `--yes` the function returns a `ConfirmationRequired` error, which
/// `classify_error` maps to the `confirmation_required` kind (exit 2).
pub fn check_confirmation(yes: bool, resource: &str) -> anyhow::Result<()> {
    if yes || std::io::stdin().is_terminal() {
        return Ok(());
    }
    Err(ConfirmationRequired {
        resource: resource.to_string(),
    }
    .into())
}

/// Structured error emitted on stderr and used for non-zero exits.
#[derive(Debug, Clone)]
pub struct CliError {
    /// Stable snake_case identifier declared in the schema's `errors` array.
    pub kind: &'static str,
    /// Human-readable description of what went wrong.
    pub message: String,
    /// Optional actionable remediation message.
    pub hint: Option<String>,
    /// Process exit code mapped from the kind.
    pub exit_code: i32,
}

/// Classify a typed `shelly_core::Error` into a structured `CliError`.
///
/// `shelly-core` transport paths already distinguish network failures from
/// authentication failures, device-side rejections, unparseable responses,
/// and unsupported operations, so this maps each variant directly onto the
/// closest existing schema `kind` instead of re-deriving it from message
/// text.
fn classify_core_error(err: &shelly_core::Error) -> CliError {
    let message = err.to_string();
    match err {
        shelly_core::Error::Network { .. } => CliError {
            kind: "network_error",
            message,
            hint: None,
            exit_code: 2,
        },
        shelly_core::Error::Auth { .. } => CliError {
            kind: "auth_required",
            message,
            hint: Some("Use --password or set [auth] password in config.toml.".to_string()),
            exit_code: 3,
        },
        shelly_core::Error::Rejected { .. } => CliError {
            kind: "invalid_input",
            message,
            hint: None,
            exit_code: 1,
        },
        shelly_core::Error::Parse { .. } => CliError {
            kind: "invalid_input",
            message,
            hint: None,
            exit_code: 1,
        },
        shelly_core::Error::Unsupported { .. } => CliError {
            kind: "invalid_input",
            message,
            hint: None,
            exit_code: 1,
        },
        // `shelly_core::Error` is `#[non_exhaustive]`: any variant added
        // later that isn't explicitly classified above falls back to the
        // same treatment as `Rejected`/`Parse`/`Unsupported` rather than
        // failing to compile.
        _ => CliError {
            kind: "invalid_input",
            message,
            hint: None,
            exit_code: 1,
        },
    }
}

/// Classify an anyhow error into a structured `CliError`.
///
/// Checks for sentinel types first (via downcasting), then for a typed
/// `shelly_core::Error`, then falls back to string-matching on the error
/// message.
pub fn classify_error(err: &anyhow::Error) -> CliError {
    // Sentinel: confirmation_required (exit 2)
    if let Some(cr) = err.downcast_ref::<ConfirmationRequired>() {
        return CliError {
            kind: "confirmation_required",
            message: format!("Running {} requires confirmation", cr.resource),
            hint: Some("Re-run with --yes to confirm.".to_string()),
            exit_code: 2,
        };
    }

    if let Some(ambiguous) = err.downcast_ref::<AmbiguousDevice>() {
        return CliError {
            kind: "invalid_input",
            message: ambiguous.to_string(),
            hint: Some("Use the full device name or its id.".to_string()),
            exit_code: 1,
        };
    }

    if let Some(invalid) = err.downcast_ref::<InvalidInput>() {
        return CliError {
            kind: "invalid_input",
            message: invalid.to_string(),
            hint: None,
            exit_code: 1,
        };
    }

    if let Some(members) = err.downcast_ref::<FailedMembers>() {
        let message = members.to_string();
        // With no device changed this is not a partial failure: report the
        // kind of the first one.
        return match members.failed.first() {
            Some((_, first)) if members.failed.len() == members.total => CliError {
                message,
                ..classify_error(first)
            },
            _ => CliError {
                kind: "partial_failure",
                message,
                hint: None,
                exit_code: 4,
            },
        };
    }

    if let Some(incomplete) = err.downcast_ref::<IncompleteRestore>() {
        return CliError {
            kind: "partial_failure",
            message: incomplete.to_string(),
            hint: None,
            exit_code: 4,
        };
    }

    // Typed shelly-core transport/protocol errors take priority over string
    // matching: they already carry the right classification.
    if let Some(core_err) = err.downcast_ref::<shelly_core::Error>() {
        return classify_core_error(core_err);
    }

    let message = format!("{err:#}");
    let lower = message.to_lowercase();

    // Clap parse errors (unrecognized subcommand, missing arg, etc.)
    let (kind, exit_code, hint) = if lower.starts_with("clap_error:") {
        let cleaned = message.trim_start_matches("clap_error:").trim().to_string();
        return CliError {
            kind: "invalid_input",
            message: cleaned,
            hint: Some("Run with --help to see usage.".to_string()),
            exit_code: 2,
        };
    } else if lower.contains("not found in cache") || lower.contains("did you mean") {
        ("device_not_found", 1, None)
    } else if lower.contains("no cached devices") || lower.contains("no devices discovered") {
        (
            "no_cached_devices",
            1,
            Some("Run 'shelly discover --subnet YOUR_SUBNET/24' first.".to_string()),
        )
    } else if lower.contains("group") && lower.contains("not found") {
        ("group_not_found", 1, None)
    } else if lower.contains("auth") || lower.contains("unauthorized") || lower.contains("401") {
        (
            "auth_required",
            3,
            Some("Use --password or set [auth] password in config.toml.".to_string()),
        )
    } else if lower.contains("timed out") || lower.contains("connect") {
        ("device_unreachable", 2, None)
    } else if lower.contains("partial") || lower.contains("some devices") {
        ("partial_failure", 4, None)
    } else if lower.contains("already exists") || lower.contains("conflict") {
        ("conflict", 6, None)
    } else if lower.contains("invalid") || lower.contains("parse") || lower.contains("specify") {
        ("invalid_input", 1, None)
    } else {
        ("network_error", 2, None)
    };

    CliError {
        kind,
        message,
        hint,
        exit_code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_network_error_maps_to_network_error_exit_2() {
        let core_err = shelly_core::Error::Network {
            message: "connection refused".to_string(),
        };
        let err: anyhow::Error = core_err.into();
        let classified = classify_error(&err);
        assert_eq!(classified.kind, "network_error");
        assert_eq!(classified.exit_code, 2);
    }

    #[test]
    fn core_auth_error_maps_to_auth_required_exit_3() {
        let core_err = shelly_core::Error::Auth {
            message: "HTTP 401".to_string(),
        };
        let err: anyhow::Error = core_err.into();
        let classified = classify_error(&err);
        assert_eq!(classified.kind, "auth_required");
        assert_eq!(classified.exit_code, 3);
        assert!(classified.hint.is_some());
    }

    #[test]
    fn core_rejected_error_maps_to_invalid_input_exit_1() {
        let core_err = shelly_core::Error::Rejected {
            message: "code -32000: bad params".to_string(),
        };
        let err: anyhow::Error = core_err.into();
        let classified = classify_error(&err);
        assert_eq!(classified.kind, "invalid_input");
        assert_eq!(classified.exit_code, 1);
    }

    #[test]
    fn core_parse_error_maps_to_invalid_input_exit_1() {
        let core_err = shelly_core::Error::Parse {
            message: "not a shelly device".to_string(),
        };
        let err: anyhow::Error = core_err.into();
        let classified = classify_error(&err);
        assert_eq!(classified.kind, "invalid_input");
        assert_eq!(classified.exit_code, 1);
    }

    #[test]
    fn core_unsupported_error_maps_to_invalid_input_exit_1() {
        let core_err = shelly_core::Error::Unsupported {
            message: "schedules are not supported on Gen1 devices".to_string(),
        };
        let err: anyhow::Error = core_err.into();
        let classified = classify_error(&err);
        assert_eq!(classified.kind, "invalid_input");
        assert_eq!(classified.exit_code, 1);
    }

    #[test]
    fn core_error_message_includes_display_prefix() {
        let core_err = shelly_core::Error::Network {
            message: "connection refused".to_string(),
        };
        let err: anyhow::Error = core_err.into();
        let classified = classify_error(&err);
        assert!(classified.message.contains("network error:"));
        assert!(classified.message.contains("connection refused"));
    }
}
