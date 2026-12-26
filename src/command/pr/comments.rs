use serde_json::Value;

use crate::command::{PROGRAM_NAME, limit_option};
use crate::error::{Exit, Result};
use crate::model::Target;
use crate::usecase;

pub(super) fn parse_args<I>(values: I) -> Result<super::super::Args>
where
    I: Iterator<Item = String>,
{
    let mut include_details = false;
    let mut limit = None;
    let mut since = None;
    let parsed = super::super::parse_subcommand_args(
        values,
        1,
        argument_error,
        print_help,
        |option, values| match option {
            "--include-details" => {
                include_details = true;
                Ok(true)
            }
            option => {
                if let Some(value) = limit_option(option, values).map_err(argument_error)? {
                    limit = Some(usize::from(value));
                    return Ok(true);
                }
                if let Some(timestamp) =
                    super::super::since::parse_option(option, values).map_err(argument_error)?
                {
                    since = Some(timestamp);
                    return Ok(true);
                }
                Ok(false)
            }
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
        action: super::super::Action::Pr(super::Action::Comments {
            include_details,
            limit,
            since,
        }),
        target,
        repo: parsed.repo,
    })
}

pub(super) fn execute(
    target: &Target,
    include_details: bool,
    limit: Option<usize>,
    since: Option<&str>,
) -> Result<serde_json::Value> {
    let result = usecase::pull_request::comments::execute(target, include_details, limit, since)?;
    let mut data = serde_json::Map::new();
    data.insert("comments".to_owned(), Value::Array(result.comments));
    if limit.is_some() || since.is_some() {
        data.insert("totalCount".to_owned(), Value::from(result.total_count));
        data.insert("truncated".to_owned(), Value::Bool(result.truncated));
    }
    Ok(Value::Object(data))
}

fn usage() -> String {
    format!(
        "usage: {PROGRAM_NAME} pr comments [-h] [--repo REPO] [--include-details] [--limit N] [--since TIMESTAMP] target"
    )
}

pub(super) fn argument_error(message: &str) -> Exit {
    super::super::argument_error(&usage(), "pr comments", message)
}

fn print_help() -> Result<()> {
    let text = format!(
        "{}\n\npositional arguments:\n  target              PR number or GitHub pull request URL\n\noptions:\n  -h, --help          show this help message and exit\n  --repo REPO         OWNER/REPO; inferred from cwd when omitted\n  --include-details   include folded <details> content (omitted by default)\n  --limit N           return the latest 1 through 100 comments\n  --since TIMESTAMP   return comments updated after TIMESTAMP (YYYY-MM-DDTHH:MM:SS[.fraction] followed by Z or ±HH:MM)\n",
        usage()
    );
    super::super::write_stdout(&text)
}
