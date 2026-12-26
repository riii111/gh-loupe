use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::error::{ErrorKind, Exit, Result, RuntimeError};
use crate::github;
use crate::model::{CheckDiagnosticsOptions, Target};

use super::actions_log::{LOG_BYTE_LIMIT, LOG_LINE_LIMIT, collect_actions_log};
use super::validation::validate_annotations;
use super::{Annotation, Check, CheckBucket};

const MAX_DIAGNOSTIC_WORKERS: usize = 4;

pub(super) fn collect_diagnostics(
    target: &Target,
    checks: &mut [Check],
    options: CheckDiagnosticsOptions,
    head_oid: &str,
    deadline: Instant,
    timeout_message: &str,
) -> Result<()> {
    let failed = checks
        .iter()
        .enumerate()
        .filter_map(|(index, check)| {
            matches!(check.bucket, CheckBucket::Fail | CheckBucket::Cancel).then_some(index)
        })
        .collect::<Vec<_>>();
    if failed.is_empty() {
        return Ok(());
    }

    if !options.quiet {
        writeln!(
            io::stderr(),
            "gh-loupe: collecting diagnostics for {} failed checks",
            failed.len()
        )
        .ok();
    }
    ensure_before_deadline(deadline, timeout_message)?;

    let context = DiagnosticContext {
        target,
        include_failed_logs: options.include_failed_logs,
        head_oid,
        deadline,
        timeout_message,
    };
    let diagnostic_jobs = failed
        .iter()
        .filter_map(|&index| {
            checks[index]
                .check_run_id
                .map(|check_run_id| DiagnosticJob {
                    index,
                    check_run_id,
                    link: checks[index].link.clone(),
                })
        })
        .collect::<Vec<_>>();

    if diagnostic_worker_count(diagnostic_jobs.len()) == 0 {
        for index in failed {
            ensure_before_deadline(deadline, timeout_message)?;
            let check = &mut checks[index];
            let result =
                collect_one_diagnostic(&context, check.check_run_id, check.link.as_deref())?;
            apply_diagnostic_result(check, result, options.include_failed_logs);
        }
    } else {
        for &index in &failed {
            if checks[index].check_run_id.is_none() {
                let result = collect_one_diagnostic(&context, None, None)?;
                apply_diagnostic_result(&mut checks[index], result, options.include_failed_logs);
            }
        }

        let results = collect_diagnostics_parallel(&context, &diagnostic_jobs);
        for (index, result) in results {
            let result = result?;
            apply_diagnostic_result(&mut checks[index], result, options.include_failed_logs);
        }
    }
    ensure_before_deadline(deadline, timeout_message)?;
    Ok(())
}

struct DiagnosticJob {
    index: usize,
    check_run_id: u64,
    link: Option<String>,
}

struct DiagnosticContext<'a> {
    target: &'a Target,
    include_failed_logs: bool,
    head_oid: &'a str,
    deadline: Instant,
    timeout_message: &'a str,
}

fn diagnostic_worker_count(job_count: usize) -> usize {
    if job_count < 2 {
        0
    } else {
        job_count.min(MAX_DIAGNOSTIC_WORKERS)
    }
}

struct DiagnosticResult {
    annotations: Vec<Annotation>,
    log: Option<Value>,
}

fn collect_one_diagnostic(
    context: &DiagnosticContext<'_>,
    check_run_id: Option<u64>,
    link: Option<&str>,
) -> Result<DiagnosticResult> {
    let annotations = match check_run_id {
        Some(id) => validate_annotations(&github::checks::annotations(
            context.target,
            id,
            context.deadline,
            context.timeout_message,
        )?)?,
        None => Vec::new(),
    };

    let log = if context.include_failed_logs {
        Some(if check_run_id.is_some() {
            collect_actions_log(
                context.target,
                link,
                check_run_id,
                context.head_oid,
                LOG_BYTE_LIMIT,
                LOG_LINE_LIMIT,
                context.deadline,
                context.timeout_message,
            )?
        } else {
            Value::Null
        })
    } else {
        None
    };

    Ok(DiagnosticResult { annotations, log })
}

fn apply_diagnostic_result(check: &mut Check, result: DiagnosticResult, include_failed_logs: bool) {
    check.annotations = Some(result.annotations);
    if include_failed_logs {
        check.log = result.log;
    }
}

fn collect_diagnostics_parallel(
    context: &DiagnosticContext<'_>,
    jobs: &[DiagnosticJob],
) -> Vec<(usize, Result<DiagnosticResult>)> {
    let next_job = Arc::new(Mutex::new(0usize));
    let stop = Arc::new(AtomicBool::new(false));
    let results = Arc::new(Mutex::new(Vec::with_capacity(jobs.len())));
    let worker_count = diagnostic_worker_count(jobs.len());

    thread::scope(|scope| {
        for _ in 0..worker_count {
            let next_job = Arc::clone(&next_job);
            let stop = Arc::clone(&stop);
            let results = Arc::clone(&results);
            scope.spawn(move || {
                while let Some(job_position) =
                    claim_next_diagnostic_job(&next_job, &stop, jobs.len())
                {
                    let job = &jobs[job_position];
                    let result = ensure_before_deadline(context.deadline, context.timeout_message)
                        .and_then(|()| {
                            collect_one_diagnostic(
                                context,
                                Some(job.check_run_id),
                                job.link.as_deref(),
                            )
                        });
                    let failed = result.is_err();
                    if failed {
                        stop.store(true, Ordering::Release);
                    }
                    results
                        .lock()
                        .expect("lock diagnostic results")
                        .push((job.index, result));
                }
            });
        }
    });

    let mut results = {
        let mut shared_results = results.lock().expect("lock diagnostic results");
        std::mem::take(&mut *shared_results)
    };
    results.sort_unstable_by_key(|(index, _)| *index);
    results
}

fn claim_next_diagnostic_job(
    next_job: &Mutex<usize>,
    stop: &AtomicBool,
    job_count: usize,
) -> Option<usize> {
    let mut next_job = next_job.lock().expect("lock next diagnostic job");
    if stop.load(Ordering::Acquire) || *next_job >= job_count {
        return None;
    }
    let job_position = *next_job;
    *next_job += 1;
    Some(job_position)
}

pub(super) fn diagnostic_deadline(timeout_seconds: u64) -> Option<Instant> {
    Instant::now().checked_add(Duration::from_secs(timeout_seconds))
}

fn ensure_before_deadline(deadline: Instant, timeout_message: &str) -> Result<()> {
    if Instant::now() < deadline {
        return Ok(());
    }
    Err(Exit::Runtime(RuntimeError {
        kind: ErrorKind::Timeout,
        message: timeout_message.to_owned(),
        retryable: true,
        retry_after_seconds: None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_with_zero_or_one_job_do_not_create_workers() {
        assert_eq!(diagnostic_worker_count(0), 0);
        assert_eq!(diagnostic_worker_count(1), 0);
        assert_eq!(diagnostic_worker_count(2), 2);
        assert_eq!(diagnostic_worker_count(10), MAX_DIAGNOSTIC_WORKERS);
    }

    #[test]
    fn diagnostic_job_claim_stops_atomically_after_failure() {
        let next_job = Mutex::new(0);
        let stop = AtomicBool::new(false);

        assert_eq!(claim_next_diagnostic_job(&next_job, &stop, 2), Some(0));

        stop.store(true, Ordering::Release);
        assert_eq!(claim_next_diagnostic_job(&next_job, &stop, 2), None);
    }
}
