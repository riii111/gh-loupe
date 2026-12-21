use std::io::{self, IsTerminal, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::error::{Exit, Result};
use crate::{output, usecase};

pub(super) fn parse_args<I>(program: &str, values: I) -> Result<super::super::Args>
where
    I: Iterator<Item = String>,
{
    let mut author = None;
    let mut exclude_drafts = false;
    let mut compact = false;
    let parsed = super::super::parse_subcommand_args(
        program,
        values,
        usize::MAX,
        argument_error,
        print_help,
        |option, values| {
            if option == "--exclude-drafts" {
                exclude_drafts = true;
                return Ok(true);
            }
            if option == "--compact" {
                compact = true;
                return Ok(true);
            }
            let value = if option == "--author" {
                Some(
                    values
                        .next()
                        .filter(|value| !value.starts_with('-'))
                        .ok_or_else(|| {
                            argument_error(program, "argument --author: expected one argument")
                        })?,
                )
            } else {
                super::super::exact_long_option_value(option, "--author").map(str::to_owned)
            };
            if let Some(value) = value {
                if author.replace(value).is_some() {
                    return Err(argument_error(
                        program,
                        "argument --author: specified more than once",
                    ));
                }
                Ok(true)
            } else {
                Ok(false)
            }
        },
    )?;
    super::super::unrecognized_args(program, argument_error, &parsed.unrecognized)?;
    let numbers = parsed
        .positionals
        .iter()
        .map(|value| {
            super::positive_pr_number(value).ok_or_else(|| {
                argument_error(
                    program,
                    "PR numbers must be positive integers within GitHub GraphQL Int range",
                )
            })
        })
        .collect::<Result<Vec<_>>>()?;
    if author.is_some() != numbers.is_empty() {
        return Err(argument_error(
            program,
            "provide either --author or one or more PR numbers",
        ));
    }
    if exclude_drafts && author.is_none() {
        return Err(argument_error(
            program,
            "--exclude-drafts requires --author",
        ));
    }
    if let Some(value) = &author
        && value != "@me"
        && (value.is_empty()
            || value.starts_with('-')
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    {
        return Err(argument_error(
            program,
            "author must be @me or a GitHub login",
        ));
    }
    Ok(super::super::Args {
        action: super::super::Action::Pr(super::Action::Triage {
            numbers,
            author,
            exclude_drafts,
            compact,
        }),
        target: String::new(),
        repo: parsed.repo,
        program: program.to_owned(),
    })
}

pub(super) fn execute(
    numbers: &[String],
    author: Option<&str>,
    exclude_drafts: bool,
    compact: bool,
    repo: Option<String>,
    program: &str,
) -> Result<serde_json::Value> {
    let repository = super::super::target::resolve_repo(repo, argument_error, program)?;
    let mut data = std::thread::scope(|scope| {
        let (sender, receiver) = mpsc::channel();
        if io::stderr().is_terminal() {
            scope.spawn(move || report_progress(&receiver));
        }
        usecase::pull_request::triage::execute(
            &repository,
            numbers,
            author,
            exclude_drafts,
            move |done, total| {
                let _ = sender.send((done, total));
            },
        )
    })?;
    if compact {
        compact_results(&mut data, &repository);
    }
    Ok(output::success(data))
}

fn report_progress(receiver: &mpsc::Receiver<(usize, usize)>) {
    let interval = Duration::from_secs(2);
    let mut next = Instant::now() + interval;
    let mut status = String::from("searching");
    loop {
        match receiver.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok((done, total)) => status = format!("{done}/{total} complete"),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                next = Instant::now() + interval;
                let _ = writeln!(io::stderr(), "pr triage: {status}");
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn compact_results(data: &mut Value, repository: &str) {
    let prs = data["pullRequests"]
        .as_array_mut()
        .expect("triage returns a PR array");
    let common = prs
        .first()
        .map(|pr| &pr["checks"]["required"]["completeness"])
        .filter(|value| {
            value.is_string()
                && prs
                    .iter()
                    .all(|pr| pr["checks"]["required"]["completeness"] == **value)
        })
        .cloned();
    for pr in prs {
        let fields = pr.as_object_mut().expect("validated PR");
        for key in ["autoMergeRequest", "mergeQueueEntry", "reviewDecision"] {
            if fields.get(key).is_some_and(Value::is_null) {
                fields.shift_remove(key);
            }
        }
        if fields["approvals"].as_array().is_some_and(Vec::is_empty) {
            fields.shift_remove("approvals");
        }
        if fields["url"] == format!("https://github.com/{repository}/pull/{}", fields["number"]) {
            fields.shift_remove("url");
        }
        let checks = fields["checks"]
            .as_object_mut()
            .expect("triage checks object");
        if checks["problems"].as_array().is_some_and(Vec::is_empty) {
            checks.shift_remove("problems");
        }
        if common.is_some() {
            checks["required"]
                .as_object_mut()
                .expect("required checks object")
                .shift_remove("completeness");
        }
    }
    if let Some(value) = common {
        data["checks"]["required"]["completeness"] = value;
    }
}

pub(super) fn argument_error(program: &str, message: &str) -> Exit {
    super::super::argument_error(
        program,
        &format!(
            "usage: {program} pr triage [--repo REPO] [--compact] (--author LOGIN [--exclude-drafts] | NUMBER...)"
        ),
        "pr triage",
        message,
    )
}

fn print_help(program: &str) -> Result<()> {
    super::super::write_stdout(&format!(
        "usage: {program} pr triage [--repo REPO] [--compact] (--author LOGIN [--exclude-drafts] | NUMBER...)\n\nRead merge decision evidence for pull requests.\n"
    ))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn mixed_completeness_stays_on_each_pr() {
        let prs = ["confirmed", "unconfirmed"].map(|value| {
            json!({
                "url":"custom", "number":1, "approvals":[],
                "checks":{"problems":[], "required":{"completeness":value}}
            })
        });
        let mut data = json!({"pullRequests": prs});

        super::compact_results(&mut data, "owner/repo");

        assert!(data.get("checks").is_none());
        assert_eq!(
            data["pullRequests"][0]["checks"]["required"]["completeness"],
            "confirmed"
        );
        assert_eq!(
            data["pullRequests"][1]["checks"]["required"]["completeness"],
            "unconfirmed"
        );
    }
}
