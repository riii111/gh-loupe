use crate::command::PROGRAM_NAME;
use crate::error::{Exit, Result};
use crate::model::Target;
use crate::usecase;

pub(super) fn parse_args<I>(values: I) -> Result<super::super::Args>
where
    I: Iterator<Item = String>,
{
    let mut include_resolved = false;
    let parsed =
        super::super::parse_subcommand_args(values, 1, argument_error, print_help, |option, _| {
            match option {
                "--include-resolved" => {
                    include_resolved = true;
                    Ok(true)
                }
                _ => Ok(false),
            }
        })?;

    let mut positionals = parsed.positionals.into_iter();
    let Some(target) = positionals.next() else {
        return Err(argument_error(
            "the following arguments are required: target",
        ));
    };
    super::super::unrecognized_args(argument_error, &parsed.unrecognized)?;

    Ok(super::super::Args {
        action: super::super::Action::Pr(super::Action::ReviewThreads { include_resolved }),
        target,
        repo: parsed.repo,
    })
}

pub(super) fn execute(target: &Target, include_resolved: bool) -> Result<Vec<serde_json::Value>> {
    usecase::pull_request::review_threads::execute(target, include_resolved)
}

fn usage() -> String {
    format!(
        "usage: {PROGRAM_NAME} pr review-threads [-h] [--repo REPO] [--include-resolved] target"
    )
}

pub(super) fn argument_error(message: &str) -> Exit {
    super::super::argument_error(&usage(), "pr review-threads", message)
}

fn print_help() -> Result<()> {
    let text = format!(
        "{}\n\npositional arguments:\n  target              PR number or GitHub pull request URL\n\noptions:\n  -h, --help          show this help message and exit\n  --repo REPO         OWNER/REPO; inferred from cwd when omitted\n  --include-resolved  include resolved review threads\n",
        usage()
    );
    super::super::write_stdout(&text)
}
