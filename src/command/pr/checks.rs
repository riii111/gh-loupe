use std::time::{Duration, Instant};

use crate::error::{Exit, Result};
use crate::model::{CheckDiagnosticsOptions, CheckSelection, CheckWaitOptions, Target};
use crate::usecase;

pub(super) fn parse_args<I>(program: &str, values: I) -> Result<super::super::Args>
where
    I: Iterator<Item = String>,
{
    let mut failed_only = false;
    let mut required = false;
    let mut failed_diagnostics = false;
    let mut include_failed_logs = false;
    let mut timeout_seconds = 90;
    let mut quiet = false;
    let mut wait = false;
    let mut head = None;
    let mut wait_timeout_seconds = 600;
    let mut wait_timeout_set = false;
    let parsed = super::super::parse_subcommand_args(
        program,
        values,
        1,
        argument_error,
        print_help,
        |option, values| {
            if let Some(value) = super::super::exact_long_option_value(option, "--timeout") {
                timeout_seconds = parse_timeout(program, value)?;
                return Ok(true);
            }
            if let Some(value) = super::super::exact_long_option_value(option, "--head") {
                head = Some(value.to_owned());
                return Ok(true);
            }
            if let Some(value) = super::super::exact_long_option_value(option, "--wait-timeout") {
                wait_timeout_seconds = parse_wait_timeout(program, value)?;
                wait_timeout_set = true;
                return Ok(true);
            }
            match option {
                "--wait" => wait = true,
                "--head" | "--wait-timeout" => {
                    let Some(value) = values.next().filter(|value| !value.starts_with('-')) else {
                        return Err(argument_error(
                            program,
                            &format!("argument {option}: expected one argument"),
                        ));
                    };
                    if option == "--head" {
                        head = Some(value);
                    } else {
                        wait_timeout_seconds = parse_wait_timeout(program, &value)?;
                        wait_timeout_set = true;
                    }
                }
                "--failed-only" => failed_only = true,
                "--required" => required = true,
                "--failed-diagnostics" => failed_diagnostics = true,
                "--include-failed-logs" => {
                    include_failed_logs = true;
                    failed_diagnostics = true;
                }
                "--timeout" => {
                    timeout_seconds = next_timeout(program, values)?;
                }
                "--quiet" => quiet = true,
                _ => return Ok(false),
            }
            Ok(true)
        },
    )?;
    let mut positionals = parsed.positionals.into_iter();
    let Some(target) = positionals.next() else {
        return Err(argument_error(
            program,
            "the following arguments are required: target",
        ));
    };
    super::super::unrecognized_args(program, argument_error, &parsed.unrecognized)?;
    validate_wait(program, wait, head.as_deref(), wait_timeout_set)?;
    Ok(super::super::Args {
        action: super::super::Action::Pr(super::Action::Checks {
            required,
            wait: head.map(|head| CheckWaitOptions {
                head: head.to_ascii_lowercase(),
                timeout_seconds: wait_timeout_seconds,
            }),
            diagnostics: CheckDiagnosticsOptions {
                selection: if failed_only {
                    CheckSelection::FailedOnly
                } else {
                    CheckSelection::All
                },
                failed_diagnostics,
                include_failed_logs,
                timeout_seconds,
                quiet,
            },
        }),
        target,
        repo: parsed.repo,
        program: program.to_owned(),
    })
}

pub(super) fn execute(
    target: &Target,
    required: bool,
    diagnostics: CheckDiagnosticsOptions,
    wait: Option<CheckWaitOptions>,
) -> Result<serde_json::Value> {
    wait.map_or_else(
        || usecase::pull_request::checks::execute(target, required, diagnostics),
        |wait| usecase::pull_request::checks::wait(target, required, diagnostics, wait),
    )
}

fn next_timeout(program: &str, values: &mut impl Iterator<Item = String>) -> Result<u64> {
    let value = values
        .next()
        .filter(|value| !value.starts_with('-'))
        .ok_or_else(|| argument_error(program, "argument --timeout: expected one argument"))?;
    parse_timeout(program, &value)
}

fn validate_wait(
    program: &str,
    wait: bool,
    head: Option<&str>,
    wait_timeout_set: bool,
) -> Result<()> {
    if wait != head.is_some() {
        return Err(argument_error(
            program,
            "--wait and --head must be used together",
        ));
    }
    if wait_timeout_set && !wait {
        return Err(argument_error(program, "--wait-timeout requires --wait"));
    }
    if head.is_some_and(|value| {
        value != "current" && (value.len() != 40 || !value.bytes().all(|b| b.is_ascii_hexdigit()))
    }) {
        return Err(argument_error(
            program,
            "argument --head: expected current or a full 40-character SHA",
        ));
    }
    Ok(())
}

fn parse_timeout(program: &str, value: &str) -> Result<u64> {
    let seconds = value
        .parse::<u64>()
        .ok()
        .filter(|seconds| *seconds > 0)
        .ok_or_else(|| {
            argument_error(program, "argument --timeout: expected a positive integer")
        })?;
    if Instant::now()
        .checked_add(Duration::from_secs(seconds))
        .is_none()
    {
        return Err(argument_error(
            program,
            "argument --timeout: value cannot be represented as a diagnostic deadline",
        ));
    }
    Ok(seconds)
}

fn parse_wait_timeout(program: &str, value: &str) -> Result<u64> {
    parse_timeout(program, value).map_err(|mut error| {
        error.message = error
            .message
            .replace("argument --timeout:", "argument --wait-timeout:")
            .replace("diagnostic deadline", "wait deadline");
        error
    })
}

fn usage(program: &str) -> String {
    format!(
        "usage: {program} pr checks [-h] [--repo REPO] [--failed-only] [--required] [--failed-diagnostics] [--include-failed-logs] [--timeout SECONDS] [--quiet] [--wait --head SHA|current] [--wait-timeout SECONDS] target"
    )
}

pub(super) fn argument_error(program: &str, message: &str) -> Exit {
    super::super::argument_error(program, &usage(program), "pr checks", message)
}

fn print_help(program: &str) -> Result<()> {
    let text = format!(
        "{}\n\npositional arguments:\n  target                 PR number or GitHub pull request URL\n\noptions:\n  -h, --help             show this help message and exit\n  --repo REPO            OWNER/REPO; inferred from cwd when omitted\n  --failed-only          return the check summary and failed checks only\n  --required             only return required checks\n  --failed-diagnostics   include annotations for failed checks\n  --include-failed-logs  include annotations and bounded logs for failed checks\n  --timeout SECONDS      diagnostic timeout (default: 90)\n  --quiet                suppress diagnostic progress\n  --wait                 wait for checks on a fixed head\n  --head SHA|current     expected full head SHA, or fix the current head\n  --wait-timeout SECONDS wait timeout (default: 600)\n",
        usage(program)
    );
    super::super::write_stdout(&text)
}

#[cfg(test)]
mod tests {
    use super::super::super::{Action as RootAction, Args};
    use super::super::Action;
    use super::*;

    fn values(values: &[&str]) -> std::iter::Peekable<impl Iterator<Item = String>> {
        values.iter().map(|value| (*value).to_owned()).peekable()
    }

    #[test]
    fn parser_keeps_common_and_specific_options() {
        let args = parse_args(
            "gh-loupe",
            values(&[
                "--repo=owner/repo",
                "--failed-only",
                "--required",
                "--include-failed-logs",
                "--timeout=12",
                "--quiet",
                "42",
            ]),
        )
        .unwrap_or_else(|_| panic!("parse checks arguments"));
        let Args {
            action:
                RootAction::Pr(Action::Checks {
                    required,
                    diagnostics,
                    ..
                }),
            target,
            repo,
            program,
        } = args
        else {
            panic!("unexpected action");
        };

        assert!(required);
        assert!(matches!(diagnostics.selection, CheckSelection::FailedOnly));
        assert!(diagnostics.failed_diagnostics);
        assert!(diagnostics.include_failed_logs);
        assert_eq!(diagnostics.timeout_seconds, 12);
        assert!(diagnostics.quiet);
        assert_eq!(target, "42");
        assert_eq!(repo.as_deref(), Some("owner/repo"));
        assert_eq!(program, "gh-loupe");
    }

    #[test]
    fn diagnostics_default_to_ninety_seconds() {
        let args = parse_args("gh-loupe", values(&["42", "--failed-diagnostics"]))
            .unwrap_or_else(|error| panic!("parse diagnostics arguments: {}", error.stderr_line()));
        let RootAction::Pr(Action::Checks { diagnostics, .. }) = args.action else {
            panic!("expected PR checks");
        };

        assert_eq!(diagnostics.timeout_seconds, 90);
    }

    #[test]
    fn parser_rejects_unrepresentable_timeout() {
        let error = parse_timeout("gh-loupe", &u64::MAX.to_string())
            .expect_err("unrepresentable timeout must be rejected");

        assert_eq!(error.code, 2);
        assert!(
            error
                .stderr_line()
                .contains("cannot be represented as a diagnostic deadline")
        );
    }
}
