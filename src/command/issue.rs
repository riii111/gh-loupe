use crate::command::PROGRAM_NAME;
use crate::error::{Exit, Result};
use crate::output;

#[derive(Clone)]
pub(super) enum Action {
    Overview,
    Comments {
        include_details: bool,
        limit: Option<usize>,
        since: Option<String>,
    },
    Relations {
        limit: i32,
    },
}

pub(super) fn parse<I>(mut remaining: I) -> Result<super::Args>
where
    I: Iterator<Item = String>,
{
    let Some(subcommand) = remaining.next() else {
        return Err(issue_argument_error(
            "the following arguments are required: subcommand",
        ));
    };
    match subcommand.as_str() {
        "overview" => overview::parse_args(remaining),
        "comments" => comments::parse_args(remaining),
        "relations" => relations::parse_args(remaining),
        "-h" | "--help" => {
            print_help()?;
            std::process::exit(0);
        }
        target
            if super::target::is_target_like(
                target,
                super::target::Resource::Issue,
                super::target::positive_number,
            ) =>
        {
            Err(missing_subcommand_error(target))
        }
        _ => Err(issue_argument_error(&format!(
            "argument subcommand: invalid choice: '{subcommand}' (choose from 'overview', 'comments', 'relations')"
        ))),
    }
}

pub(super) fn execute(
    action: Action,
    target_value: &str,
    repo: Option<String>,
) -> Result<serde_json::Value> {
    let argument_error: fn(&str) -> Exit = match &action {
        Action::Overview => overview::argument_error,
        Action::Comments { .. } => comments::argument_error,
        Action::Relations { .. } => relations::argument_error,
    };
    let validate_number = match &action {
        Action::Relations { .. } => positive_graphql_number,
        Action::Overview | Action::Comments { .. } => super::target::positive_number,
    };
    let target = super::target::resolve_target(
        target_value,
        repo,
        super::target::Resource::Issue,
        validate_number,
        argument_error,
    )?;
    let data = match action {
        Action::Overview => overview::execute(&target)?,
        Action::Comments {
            include_details,
            limit,
            since,
        } => comments::execute(&target, include_details, limit, since.as_deref())?,
        Action::Relations { limit } => relations::execute(&target, limit)?,
    };
    Ok(output::success(data))
}

fn usage() -> String {
    format!("usage: {PROGRAM_NAME} issue [-h] {{overview,comments,relations}} ...")
}

fn issue_argument_error(message: &str) -> Exit {
    super::argument_error(&usage(), "issue", message)
}

fn missing_subcommand_error(target: &str) -> Exit {
    Exit {
        message: format!(
            "{}\n{PROGRAM_NAME} issue: error: a subcommand is required\n\nTry:\n  {PROGRAM_NAME} issue overview {target}\n  {PROGRAM_NAME} issue comments {target}\n  {PROGRAM_NAME} issue relations {target}",
            usage()
        ),
        code: 2,
    }
}

fn print_help() -> Result<()> {
    let text = format!(
        "{}\n\npositional arguments:\n  {{overview,comments,relations}}\n    overview   read Issue metadata and count summaries\n    comments   read Issue conversation comments\n    relations  read parent, sub-Issues, and dependencies\n\noptions:\n  -h, --help  show this help and exit\n",
        usage()
    );
    super::write_stdout(&text)
}

fn positive_graphql_number(value: &str) -> Option<String> {
    let value = super::target::positive_number(value)?;
    value.parse::<i32>().ok().map(|_| value)
}

fn target_usage(command: &str) -> String {
    format!("usage: {PROGRAM_NAME} issue {command} [-h] [--repo REPO] target")
}

fn target_help(command: &str, description: &str) -> String {
    format!(
        "{}\n\npositional arguments:\n  target       Issue number or GitHub issue URL\n\noptions:\n  -h, --help   show this help and exit\n  --repo REPO  OWNER/REPO; inferred from cwd when omitted\n\n{}\n",
        target_usage(command),
        description
    )
}

mod comments;
mod overview;
mod relations;
