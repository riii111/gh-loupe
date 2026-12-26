mod actions_log;
mod diagnostics;
mod validation;

use std::cmp::Ordering;
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use crate::error::{Exit, Result};
use crate::github;
use crate::model::{CheckDiagnosticsOptions, CheckSelection, CheckWaitOptions, Target};

use self::diagnostics::{collect_diagnostics, diagnostic_deadline};
use self::validation::{validate_check, validate_check_contexts};

struct Check {
    name: String,
    state: String,
    bucket: CheckBucket,
    link: Option<String>,
    workflow: Option<String>,
    started_at: Option<String>,
    completed_at: Option<String>,
    check_run_id: Option<u64>,
    annotations: Option<Vec<Annotation>>,
    log: Option<Value>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CheckBucket {
    Pass,
    Fail,
    Pending,
    Skipping,
    Cancel,
}

impl CheckBucket {
    pub(super) fn from_cli(state: &str, value: &str) -> Result<Self> {
        match value {
            "pass" => Ok(Self::Pass),
            "fail" => Ok(Self::Fail),
            "pending" if state == "STARTUP_FAILURE" => Ok(Self::Fail),
            "pending" => Ok(Self::Pending),
            "skipping" => Ok(Self::Skipping),
            "cancel" => Ok(Self::Cancel),
            _ => Err(Exit::invalid_response(
                "GitHub returned an unknown check bucket",
            )),
        }
    }

    fn from_state(state: &str) -> Result<Self> {
        match state {
            "SUCCESS" => Ok(Self::Pass),
            "SKIPPED" | "NEUTRAL" => Ok(Self::Skipping),
            "ERROR" | "FAILURE" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => {
                Ok(Self::Fail)
            }
            "CANCELLED" => Ok(Self::Cancel),
            "EXPECTED" | "REQUESTED" | "WAITING" | "QUEUED" | "PENDING" | "IN_PROGRESS"
            | "STALE" => Ok(Self::Pending),
            _ => Err(Exit::invalid_response(
                "GitHub returned an unknown check state",
            )),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Pending => "pending",
            Self::Skipping => "skipping",
            Self::Cancel => "cancel",
        }
    }
}

#[derive(Debug)]
struct Annotation {
    path: String,
    start_line: u64,
    end_line: u64,
    annotation_level: String,
    title: Option<String>,
    message: String,
}

impl Annotation {
    fn into_value(self) -> Value {
        Value::Object(Map::from_iter([
            ("path".to_owned(), Value::String(self.path)),
            ("startLine".to_owned(), Value::from(self.start_line)),
            ("endLine".to_owned(), Value::from(self.end_line)),
            (
                "annotationLevel".to_owned(),
                Value::String(self.annotation_level),
            ),
            (
                "title".to_owned(),
                self.title.map_or(Value::Null, Value::String),
            ),
            ("message".to_owned(), Value::String(self.message)),
        ]))
    }
}

impl Check {
    fn into_value(self) -> Value {
        let mut value = Map::from_iter([
            ("name".to_owned(), Value::String(self.name)),
            ("state".to_owned(), Value::String(self.state)),
            (
                "bucket".to_owned(),
                Value::String(self.bucket.as_str().to_owned()),
            ),
            (
                "link".to_owned(),
                self.link.map_or(Value::Null, Value::String),
            ),
            (
                "workflow".to_owned(),
                self.workflow.map_or(Value::Null, Value::String),
            ),
            (
                "startedAt".to_owned(),
                self.started_at.map_or(Value::Null, Value::String),
            ),
            (
                "completedAt".to_owned(),
                self.completed_at.map_or(Value::Null, Value::String),
            ),
        ]);

        if let Some(annotations) = self.annotations {
            value.insert(
                "annotations".to_owned(),
                Value::Array(
                    annotations
                        .into_iter()
                        .map(Annotation::into_value)
                        .collect(),
                ),
            );
        }
        if let Some(log) = self.log {
            value.insert("log".to_owned(), log);
        }
        Value::Object(value)
    }
}

fn compare_checks(left: &Check, right: &Check) -> Ordering {
    left.name
        .cmp(&right.name)
        .then_with(|| left.link.cmp(&right.link))
        .then_with(|| right.started_at.cmp(&left.started_at))
        .then_with(|| left.check_run_id.cmp(&right.check_run_id))
}

pub fn wait(
    target: &Target,
    required: bool,
    options: CheckDiagnosticsOptions,
    wait: CheckWaitOptions,
) -> Result<Value> {
    let deadline = Instant::now()
        .checked_add(Duration::from_secs(wait.timeout_seconds))
        .ok_or_else(|| Exit::message("invalid wait deadline"))?;
    let timeout_message = format!(
        "check wait timed out after {} seconds",
        wait.timeout_seconds
    );

    let expected = if wait.head == "current" {
        let head = github::graphql::pull_request_head(target, deadline, &timeout_message);
        if Instant::now() >= deadline {
            return Err(wait_timeout(None, "unknown", &[]));
        }
        head?
    } else {
        wait.head
    };

    let (head, mut checks, failed, required_confirmed) = poll_checks(
        &expected,
        required,
        || github::graphql::wait_check_contexts(target, deadline, &timeout_message, &expected),
        || Instant::now() >= deadline,
        || {
            std::thread::sleep(
                Duration::from_secs(10).min(deadline.saturating_duration_since(Instant::now())),
            );
        },
    )?;

    if options.failed_diagnostics || options.include_failed_logs {
        let diagnostic_deadline = diagnostic_deadline(options.timeout_seconds)
            .ok_or_else(|| Exit::message("invalid diagnostic deadline"))?;
        let diagnostic_message = format!(
            "failed check diagnostics timed out after {} seconds",
            options.timeout_seconds
        );

        let mut quiet_options = options;
        quiet_options.quiet = true;
        collect_diagnostics(
            target,
            &mut checks,
            quiet_options,
            &head,
            diagnostic_deadline,
            &diagnostic_message,
        )?;

        let current_head = github::graphql::diagnostic_head(
            target,
            diagnostic_deadline,
            &diagnostic_message,
            &expected,
        )?;
        if current_head != expected {
            return Err(wait_exit("headChanged", &expected, Some(&current_head), 4));
        }
    }

    let mut data = format_checks(checks, options.selection);
    let status = if failed {
        "failed"
    } else if required && !required_confirmed {
        "unconfirmed"
    } else {
        "passed"
    };

    if let Some(object) = data.as_object_mut() {
        object.insert("head".to_owned(), Value::String(head));
        object.insert("status".to_owned(), Value::String(status.to_owned()));
        object.insert(
            "requiredStatus".to_owned(),
            Value::String(
                if required_confirmed {
                    "confirmed"
                } else {
                    "unconfirmed"
                }
                .to_owned(),
            ),
        );
    }

    if failed || status == "unconfirmed" {
        return Err(Exit::Wait {
            data,
            code: if failed { 3 } else { 6 },
        });
    }
    Ok(data)
}

fn poll_checks(
    expected: &str,
    required: bool,
    mut fetch: impl FnMut() -> Result<(String, Vec<Value>, String)>,
    mut expired: impl FnMut() -> bool,
    mut pause: impl FnMut(),
) -> Result<(String, Vec<Check>, bool, bool)> {
    let mut waiting_for = "unknown";
    let mut last_pending = Vec::new();

    loop {
        if expired() {
            return Err(wait_timeout(Some(expected), waiting_for, &last_pending));
        }

        let snapshot = fetch();
        if expired() {
            return Err(wait_timeout(Some(expected), waiting_for, &last_pending));
        }
        let (head, contexts, merge_state) = snapshot?;
        if head != expected {
            return Err(wait_exit("headChanged", expected, Some(&head), 4));
        }

        let mut checks = validate_check_contexts(&contexts, required)?;
        checks.sort_by(compare_checks);
        let failed = checks
            .iter()
            .any(|check| matches!(check.bucket, CheckBucket::Fail | CheckBucket::Cancel));
        let pending = checks.is_empty()
            || checks
                .iter()
                .any(|check| check.bucket == CheckBucket::Pending);

        if failed || !pending {
            return Ok((head, checks, failed, merge_state == "CLEAN"));
        }
        waiting_for = if checks.is_empty() {
            "checks"
        } else {
            "completion"
        };
        last_pending = checks
            .iter()
            .filter(|check| check.bucket == CheckBucket::Pending)
            .map(|check| serde_json::json!({"name": check.name, "state": check.state}))
            .collect();
        pause();
    }
}

fn wait_timeout(expected: Option<&str>, waiting_for: &str, pending: &[Value]) -> Exit {
    Exit::Wait {
        data: serde_json::json!({"status": "timeout", "head": expected, "waitingFor": waiting_for, "pendingChecks": pending}),
        code: 5,
    }
}

fn wait_exit(status: &str, expected: &str, actual: Option<&str>, code: i32) -> Exit {
    Exit::Wait {
        data: serde_json::json!({"status": status, "head": expected, "actualHead": actual}),
        code,
    }
}

pub fn execute(target: &Target, required: bool, options: CheckDiagnosticsOptions) -> Result<Value> {
    execute_with(
        target,
        required,
        options,
        github::graphql::pull_request_check_contexts,
        collect_diagnostics,
    )
}

fn execute_with(
    target: &Target,
    required: bool,
    options: CheckDiagnosticsOptions,
    list: impl FnOnce(&Target, Instant, &str) -> Result<(String, Vec<Value>)>,
    diagnose: impl FnOnce(
        &Target,
        &mut [Check],
        CheckDiagnosticsOptions,
        &str,
        Instant,
        &str,
    ) -> Result<()>,
) -> Result<Value> {
    let diagnostics_requested = options.failed_diagnostics || options.include_failed_logs;
    let timeout_message = format!(
        "failed check diagnostics timed out after {} seconds",
        options.timeout_seconds
    );
    let deadline = diagnostic_deadline(options.timeout_seconds).ok_or_else(|| {
        Exit::Argument(format!(
            "argument --timeout: {} seconds cannot be represented as a diagnostic deadline",
            options.timeout_seconds
        ))
    })?;

    let checks = if diagnostics_requested {
        let (head_oid, contexts) = list(target, deadline, &timeout_message)?;
        let mut checks = validate_check_contexts(&contexts, required)?;
        checks.sort_by(compare_checks);
        diagnose(
            target,
            &mut checks,
            options,
            &head_oid,
            deadline,
            &timeout_message,
        )?;
        checks
    } else {
        let response = github::checks::checks(target, required)?;

        let values = response
            .as_array()
            .ok_or_else(|| Exit::invalid_response("GitHub returned an invalid checks response"))?;
        let mut checks = values
            .iter()
            .map(validate_check)
            .collect::<Result<Vec<_>>>()?;
        checks.sort_by(compare_checks);
        checks
    };

    Ok(format_checks(checks, options.selection))
}

pub(super) fn triage_contexts(contexts: &[Value]) -> Result<Value> {
    let checks = validate_check_contexts(contexts, false)?;
    let mut passed = 0_u64;
    let mut failed = 0_u64;
    let mut pending = 0_u64;
    let mut problems = Vec::new();

    for (check, source) in checks.iter().zip(contexts) {
        let required = source
            .get("isRequired")
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                Exit::invalid_response("GitHub returned an invalid required check marker")
            })?;
        if required {
            match check.bucket {
                CheckBucket::Pass | CheckBucket::Skipping => passed += 1,
                CheckBucket::Fail | CheckBucket::Cancel => failed += 1,
                CheckBucket::Pending => pending += 1,
            }
        }

        if matches!(
            check.bucket,
            CheckBucket::Fail | CheckBucket::Cancel | CheckBucket::Pending
        ) {
            problems.push(
                serde_json::json!({"name":check.name,"state":check.state,"required":required}),
            );
        }
    }

    Ok(
        serde_json::json!({"required":{"reported":passed + failed + pending,"passed":passed,"failed":failed,"pending":pending,"completeness":"unconfirmed"},"problems":problems}),
    )
}

fn format_checks(mut checks: Vec<Check>, selection: CheckSelection) -> Value {
    let failed_only = matches!(selection, CheckSelection::FailedOnly);
    let summary = failed_only.then(|| summarize_checks(&checks));
    if failed_only {
        checks.retain(|check| matches!(check.bucket, CheckBucket::Fail | CheckBucket::Cancel));
    }

    let mut result = Map::new();
    if let Some(summary) = summary {
        result.insert("summary".to_owned(), summary);
    }
    result.insert(
        "checks".to_owned(),
        Value::Array(checks.into_iter().map(Check::into_value).collect()),
    );
    Value::Object(result)
}

fn summarize_checks(checks: &[Check]) -> Value {
    let mut passed = 0;
    let mut pending = 0;
    let mut failed = 0;
    for check in checks {
        match check.bucket {
            CheckBucket::Pass | CheckBucket::Skipping => passed += 1,
            CheckBucket::Pending => pending += 1,
            CheckBucket::Fail | CheckBucket::Cancel => failed += 1,
        }
    }
    Value::Object(Map::from_iter([
        ("total".to_owned(), Value::from(checks.len())),
        ("passed".to_owned(), Value::from(passed)),
        ("pending".to_owned(), Value::from(pending)),
        ("failed".to_owned(), Value::from(failed)),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_and_diagnostics_share_the_same_deadline() {
        let target = Target {
            repository: "owner/repo".into(),
            number: "42".into(),
        };
        let options = CheckDiagnosticsOptions {
            selection: CheckSelection::All,
            failed_diagnostics: true,
            include_failed_logs: false,
            timeout_seconds: 3,
            quiet: true,
        };
        let mut listed = None;
        let mut diagnosed = None;

        let result = execute_with(
            &target,
            true,
            options,
            |_, deadline, _| {
                listed = Some(deadline);
                let failure = serde_json::json!({
                    "__typename": "StatusContext", "context": "ci", "state": "FAILURE",
                    "isRequired": true, "targetUrl": null
                });
                Ok(("head".into(), vec![failure]))
            },
            |_, _, _, _, deadline, _| {
                diagnosed = Some(deadline);
                Ok(())
            },
        );

        assert!(result.is_ok());
        assert_eq!(
            diagnosed.expect("diagnostic deadline"),
            listed.expect("listing deadline")
        );
    }

    #[test]
    fn check_bucket_maps_all_known_states() {
        assert_eq!(bucket("SUCCESS"), CheckBucket::Pass);
        assert_eq!(bucket("SKIPPED"), CheckBucket::Skipping);
        assert_eq!(bucket("NEUTRAL"), CheckBucket::Skipping);
        assert_eq!(bucket("ERROR"), CheckBucket::Fail);
        assert_eq!(bucket("FAILURE"), CheckBucket::Fail);
        assert_eq!(bucket("TIMED_OUT"), CheckBucket::Fail);
        assert_eq!(bucket("ACTION_REQUIRED"), CheckBucket::Fail);
        assert_eq!(bucket("CANCELLED"), CheckBucket::Cancel);
        assert_eq!(bucket("EXPECTED"), CheckBucket::Pending);
        assert_eq!(bucket("REQUESTED"), CheckBucket::Pending);
        assert_eq!(bucket("WAITING"), CheckBucket::Pending);
        assert_eq!(bucket("QUEUED"), CheckBucket::Pending);
        assert_eq!(bucket("PENDING"), CheckBucket::Pending);
        assert_eq!(bucket("IN_PROGRESS"), CheckBucket::Pending);
        assert_eq!(bucket("STALE"), CheckBucket::Pending);
        assert_eq!(bucket("STARTUP_FAILURE"), CheckBucket::Fail);
        assert!(CheckBucket::from_state("UNKNOWN").is_err());
    }

    fn bucket(state: &str) -> CheckBucket {
        CheckBucket::from_state(state).unwrap_or_else(|_| panic!("known check state: {state}"))
    }
}

#[cfg(test)]
mod wait_tests {
    use super::*;
    use serde_json::json;
    use std::cell::Cell;
    use std::collections::VecDeque;

    fn timeout_data(error: Exit) -> Value {
        let Exit::Wait { data, code: 5 } = error else {
            panic!("expected wait timeout");
        };
        data
    }

    fn context(state: &str, required: bool) -> Value {
        json!({"__typename": "StatusContext", "context": "ci", "state": state, "isRequired": required, "targetUrl": null})
    }

    #[test]
    fn pending_then_passed_returns_fixed_head() {
        let mut snapshots = VecDeque::from([
            (
                "head".to_owned(),
                vec![context("PENDING", true)],
                "BLOCKED".to_owned(),
            ),
            (
                "head".to_owned(),
                vec![context("SUCCESS", true)],
                "CLEAN".to_owned(),
            ),
        ]);
        let mut pauses = 0;

        let (head, checks, failed, confirmed) = poll_checks(
            "head",
            true,
            || Ok(snapshots.pop_front().expect("snapshot")),
            || false,
            || pauses += 1,
        )
        .unwrap_or_else(|_| panic!("poll"));

        assert_eq!(
            (head.as_str(), checks.len(), failed, confirmed, pauses),
            ("head", 1, false, true, 1)
        );
    }

    #[test]
    fn required_failure_stops_waiting_even_with_pending_checks() {
        let (_, _, failed, _) = poll_checks(
            "head",
            true,
            || {
                Ok((
                    "head".into(),
                    vec![context("FAILURE", true), context("PENDING", true)],
                    "BLOCKED".into(),
                ))
            },
            || false,
            || panic!("must stop on failure"),
        )
        .unwrap_or_else(|_| panic!("poll"));

        assert!(failed);
    }

    #[test]
    fn missing_required_checks_time_out() {
        for contexts in [vec![], vec![context("SUCCESS", false)]] {
            let elapsed = Cell::new(false);

            let error = poll_checks(
                "head",
                true,
                || Ok(("head".into(), contexts.clone(), "BLOCKED".into())),
                || elapsed.get(),
                || elapsed.set(true),
            )
            .err()
            .expect("timeout");

            let data = timeout_data(error);
            assert_eq!(data["waitingFor"], "checks");
            assert_eq!(data["pendingChecks"], json!([]));
        }
    }

    #[test]
    fn pending_checks_report_completion_wait_at_deadline() {
        let elapsed = Cell::new(false);

        let error = poll_checks(
            "head",
            false,
            || {
                Ok((
                    "head".into(),
                    vec![context("PENDING", false)],
                    "BLOCKED".into(),
                ))
            },
            || elapsed.get(),
            || elapsed.set(true),
        )
        .err()
        .expect("timeout");

        let data = timeout_data(error);
        assert_eq!(data["waitingFor"], "completion");
        assert_eq!(
            data["pendingChecks"],
            json!([{"name":"ci", "state":"PENDING"}])
        );
    }

    #[test]
    fn timeout_reports_latest_selected_pending_checks_only() {
        let polls = Cell::new(0);
        let mut snapshots = VecDeque::from([
            vec![context("PENDING", true)],
            vec![
                json!({"__typename":"StatusContext", "context":"zeta", "state":"PENDING", "isRequired":true, "targetUrl":null}),
                json!({"__typename":"StatusContext", "context":"done", "state":"SUCCESS", "isRequired":true, "targetUrl":null}),
                json!({"__typename":"StatusContext", "context":"optional", "state":"PENDING", "isRequired":false, "targetUrl":null}),
                json!({"__typename":"StatusContext", "context":"alpha", "state":"EXPECTED", "isRequired":true, "targetUrl":null}),
            ],
        ]);

        let error = poll_checks(
            "head",
            true,
            || {
                Ok((
                    "head".into(),
                    snapshots.pop_front().expect("snapshot"),
                    "BLOCKED".into(),
                ))
            },
            || polls.get() == 2,
            || polls.set(polls.get() + 1),
        )
        .err()
        .expect("timeout");

        let data = timeout_data(error);
        assert_eq!(
            data["pendingChecks"],
            json!([
                {"name":"alpha", "state":"EXPECTED"},
                {"name":"zeta", "state":"PENDING"}
            ])
        );
    }

    #[test]
    fn late_snapshot_times_out_with_the_last_observation_within_deadline() {
        for (head, state) in [
            ("head", "SUCCESS"),
            ("head", "FAILURE"),
            ("other", "SUCCESS"),
        ] {
            let elapsed = Cell::new(false);
            let mut calls = 0;

            let error = poll_checks(
                "head",
                false,
                || {
                    calls += 1;
                    if calls == 1 {
                        Ok((
                            "head".into(),
                            vec![context("PENDING", true)],
                            "BLOCKED".into(),
                        ))
                    } else {
                        elapsed.set(true);
                        Ok((head.into(), vec![context(state, true)], "CLEAN".into()))
                    }
                },
                || elapsed.get(),
                || {},
            )
            .err()
            .expect("timeout");

            let data = timeout_data(error);
            assert_eq!(data["waitingFor"], "completion");
            assert_eq!(
                data["pendingChecks"],
                json!([{"name":"ci", "state":"PENDING"}])
            );
        }
    }
}
