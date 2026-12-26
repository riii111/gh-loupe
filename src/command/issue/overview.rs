use crate::error::{Exit, Result};
use crate::model::Target;
use crate::usecase;

pub(super) fn parse_args<I>(values: I) -> Result<super::super::Args>
where
    I: Iterator<Item = String>,
{
    let (target, repo) = super::super::parse_target_args(values, argument_error, || {
        super::super::write_stdout(&super::target_help(
            "overview",
            "Issue overview excludes conversation comments.\n",
        ))
    })?;
    Ok(super::super::Args {
        action: super::super::Action::Issue(super::Action::Overview),
        target,
        repo,
    })
}

pub(super) fn execute(target: &Target) -> Result<serde_json::Value> {
    usecase::issue::inspect::overview(target)
}

pub(super) fn argument_error(message: &str) -> Exit {
    super::super::argument_error(&super::target_usage("overview"), "issue overview", message)
}
