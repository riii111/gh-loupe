use crate::command::{PROGRAM_NAME, limit_option};
use crate::error::{Exit, Result};
use crate::model::Target;
use crate::usecase;

const DEFAULT_LIMIT: usize = 20;

pub(super) fn parse_args<I>(values: I) -> Result<super::super::Args>
where
    I: Iterator<Item = String>,
{
    let mut limit = DEFAULT_LIMIT;
    let parsed = super::super::parse_subcommand_args(
        values,
        1,
        argument_error,
        print_help,
        |option, values| {
            if let Some(value) = limit_option(option, values).map_err(argument_error)? {
                limit = usize::from(value);
                return Ok(true);
            }
            Ok(false)
        },
    )?;

    let mut positionals = parsed.positionals.into_iter();
    let Some(target) = positionals.next() else {
        return Err(argument_error(
            "the following arguments are required: target",
        ));
    };
    super::super::unrecognized_args(argument_error, &parsed.unrecognized)?;

    Ok(super::super::Args {
        action: super::super::Action::Pr(super::Action::Files { limit }),
        target,
        repo: parsed.repo,
    })
}

pub(super) fn execute(target: &Target, limit: usize) -> Result<serde_json::Value> {
    usecase::pull_request::files::execute(target, limit)
}

fn usage() -> String {
    format!("usage: {PROGRAM_NAME} pr files [-h] [--repo REPO] [--limit N] target")
}

pub(super) fn argument_error(message: &str) -> Exit {
    super::super::argument_error(&usage(), "pr files", message)
}

fn print_help() -> Result<()> {
    let text = format!(
        "{}\n\npositional arguments:\n  target       PR number or GitHub pull request URL\n\noptions:\n  -h, --help   show this help message and exit\n  --repo REPO  OWNER/REPO; inferred from cwd when omitted\n  --limit N    return at most N files, from 1 through 100 (default: 20)\n",
        usage()
    );
    super::super::write_stdout(&text)
}
