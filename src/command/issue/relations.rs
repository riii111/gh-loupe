use crate::command::{PROGRAM_NAME, limit_option};
use crate::error::{Exit, Result};
use crate::model::Target;
use crate::usecase;

const DEFAULT_LIMIT: i32 = 20;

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
                limit = i32::from(value);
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
        action: super::super::Action::Issue(super::Action::Relations { limit }),
        target,
        repo: parsed.repo,
    })
}

fn print_help() -> Result<()> {
    super::super::write_stdout(&format!(
        "usage: {PROGRAM_NAME} issue relations [-h] [--repo REPO] [--limit N] target\n\npositional arguments:\n  target       Issue number or GitHub issue URL\n\noptions:\n  -h, --help   show this help and exit\n  --repo REPO  OWNER/REPO; inferred from cwd when omitted\n  --limit N    limit each relation list to 1 through 100 items (default: 20)\n\nRelations do not include Issue bodies or comments.\nThe relation order is GitHub's connection order.\n"
    ))
}

pub(super) fn execute(target: &Target, limit: i32) -> Result<serde_json::Value> {
    usecase::issue::relations::execute(target, limit)
}

pub(super) fn argument_error(message: &str) -> Exit {
    super::super::argument_error(
        &format!("usage: {PROGRAM_NAME} issue relations [-h] [--repo REPO] [--limit N] target"),
        "issue relations",
        message,
    )
}
