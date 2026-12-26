mod checks;
mod comments;
mod files;
mod for_commit;
mod overview;
mod review_thread;
mod review_threads;
mod reviews;
mod triage;

use serde_json::{Map, Value};

use crate::command::PROGRAM_NAME;
use crate::error::{Exit, Result};
use crate::model::{CheckDiagnosticsOptions, CheckWaitOptions};
use crate::output;
use crate::usecase::pull_request;

pub(super) enum Action {
    Triage {
        numbers: Vec<String>,
        author: Option<String>,
        exclude_drafts: bool,
        compact: bool,
    },
    Checks {
        required: bool,
        diagnostics: CheckDiagnosticsOptions,
        wait: Option<CheckWaitOptions>,
    },
    ForCommit {
        limit: usize,
    },
    Comments {
        include_details: bool,
        limit: Option<usize>,
        since: Option<String>,
    },
    Files {
        limit: usize,
    },
    Head,
    Overview {
        include_body: bool,
        include_details: bool,
    },
    Reviews {
        include_details: bool,
        limit: Option<usize>,
    },
    ReviewThread {
        review_thread_ids: Vec<String>,
        include_diff_hunk: bool,
        include_details: bool,
    },
    ReviewThreads {
        include_resolved: bool,
    },
}

pub(super) fn parse<I>(mut remaining: I) -> Result<super::Args>
where
    I: Iterator<Item = String>,
{
    let Some(subcommand) = remaining.next() else {
        return Err(pr_argument_error(
            "the following arguments are required: subcommand",
        ));
    };
    match subcommand.as_str() {
        "triage" => triage::parse_args(remaining),
        "checks" => checks::parse_args(remaining),
        "for-commit" => for_commit::parse_args(remaining),
        "comments" => comments::parse_args(remaining),
        "files" => files::parse_args(remaining),
        "head" => {
            let (target, repo) = super::parse_target_args(remaining, head_argument_error, || {
                super::write_stdout(&format!(
                    "{}\n\nRead only the current pull request number and head SHA.\n",
                    head_usage()
                ))
            })?;
            Ok(super::Args {
                action: super::Action::Pr(Action::Head),
                target,
                repo,
            })
        }
        "overview" => overview::parse_args(remaining),
        "reviews" => reviews::parse_args(remaining),
        "review-threads" => review_threads::parse_args(remaining),
        "review-thread" => review_thread::parse_args(remaining),
        "-h" | "--help" => {
            print_help()?;
            std::process::exit(0);
        }
        target
            if super::target::is_target_like(
                target,
                super::target::Resource::Pr,
                positive_pr_number,
            ) =>
        {
            Err(missing_subcommand_error(target))
        }
        _ => Err(pr_argument_error(&format!(
            "argument subcommand: invalid choice: '{subcommand}' (choose from 'triage', 'head', 'overview', 'comments', 'files', 'reviews', 'review-threads', 'review-thread', 'checks', 'for-commit')"
        ))),
    }
}

pub(super) fn execute(
    action: Action,
    target_value: &str,
    repo: Option<String>,
) -> Result<serde_json::Value> {
    let argument_error: fn(&str) -> Exit = match &action {
        Action::Triage { .. } => triage::argument_error,
        Action::Checks { .. } => checks::argument_error,
        Action::ForCommit { .. } => for_commit::argument_error,
        Action::Comments { .. } => comments::argument_error,
        Action::Files { .. } => files::argument_error,
        Action::Head => head_argument_error,
        Action::Overview { .. } => overview::argument_error,
        Action::Reviews { .. } => reviews::argument_error,
        Action::ReviewThread { .. } => review_thread::argument_error,
        Action::ReviewThreads { .. } => review_threads::argument_error,
    };
    if let Action::Triage {
        numbers,
        author,
        exclude_drafts,
        compact,
    } = &action
    {
        return triage::execute(numbers, author.as_deref(), *exclude_drafts, *compact, repo);
    }
    if let Action::ForCommit { limit } = &action {
        return for_commit::execute(target_value, repo, *limit);
    }
    let target = super::target::resolve_target(
        target_value,
        repo,
        super::target::Resource::Pr,
        positive_pr_number,
        argument_error,
    )?;
    let data = match action {
        Action::Triage { .. } => unreachable!("triage returns before resolving a PR target"),
        Action::Checks {
            required,
            diagnostics,
            wait,
        } => checks::execute(&target, required, diagnostics, wait)?,
        Action::ForCommit { .. } => unreachable!("for-commit returns before resolving a PR target"),
        Action::Comments {
            include_details,
            limit,
            since,
        } => comments::execute(&target, include_details, limit, since.as_deref())?,
        Action::Files { limit } => files::execute(&target, limit)?,
        Action::Head => pull_request::overview::head(&target)?,
        Action::Overview {
            include_body,
            include_details,
        } => overview::execute(&target, include_body, include_details)?,
        Action::Reviews {
            include_details,
            limit,
        } => reviews::execute(&target, include_details, limit)?,
        Action::ReviewThread {
            review_thread_ids,
            include_diff_hunk,
            include_details,
        } => Value::Object(Map::from_iter([(
            "reviewThreads".to_owned(),
            review_thread::execute(
                &target,
                &review_thread_ids,
                include_diff_hunk,
                include_details,
            )?,
        )])),
        Action::ReviewThreads { include_resolved } => {
            let threads = review_threads::execute(&target, include_resolved)?;
            return Ok(output::success_with_version(
                Value::Object(Map::from_iter([(
                    "reviewThreads".to_owned(),
                    Value::Array(threads),
                )])),
                2,
            ));
        }
    };
    Ok(output::success(data))
}

fn positive_pr_number(value: &str) -> Option<String> {
    let value = super::target::positive_number(value)?;
    value.parse::<i32>().ok().map(|_| value)
}

fn head_usage() -> String {
    format!("usage: {PROGRAM_NAME} pr head [-h] [--repo REPO] target")
}

fn head_argument_error(message: &str) -> Exit {
    super::argument_error(&head_usage(), "pr head", message)
}

fn usage() -> String {
    format!(
        "usage: {PROGRAM_NAME} pr [-h] {{triage,head,overview,comments,files,reviews,review-threads,review-thread,checks,for-commit}} ..."
    )
}

fn pr_argument_error(message: &str) -> Exit {
    super::argument_error(&usage(), "pr", message)
}

fn missing_subcommand_error(target: &str) -> Exit {
    Exit {
        message: format!(
            "{}\n{PROGRAM_NAME} pr: error: a subcommand is required\n\nTry:\n  {PROGRAM_NAME} pr head {target}\n  {PROGRAM_NAME} pr overview {target}\n  {PROGRAM_NAME} pr comments {target}\n  {PROGRAM_NAME} pr files {target}\n  {PROGRAM_NAME} pr reviews {target}\n  {PROGRAM_NAME} pr review-threads {target}\n  {PROGRAM_NAME} pr checks {target}",
            usage()
        ),
        code: 2,
    }
}

fn print_help() -> Result<()> {
    let text = format!(
        "{}\n\npositional arguments:\n  {{triage,head,overview,comments,files,reviews,review-threads,review-thread,checks,for-commit}}\n    triage          read merge decision evidence for multiple pull requests\n    head            read the pull request head SHA\n    overview        read pull request state and summaries\n    comments        read pull request conversation comments\n    files           list pull request changed files\n    reviews         list pull request review submissions\n    review-threads  list review thread summaries\n    review-thread   read review threads\n    checks          read individual checks and optional diagnostics\n    for-commit      find pull requests associated with a commit SHA\n\noptions:\n  -h, --help  show this help message and exit\n",
        usage()
    );
    super::write_stdout(&text)
}
