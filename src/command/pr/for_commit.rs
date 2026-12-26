use crate::command::{PROGRAM_NAME, limit_option};
use crate::error::{Exit, Result};
use crate::output;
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
    let Some(sha) = positionals.next() else {
        return Err(argument_error("the following arguments are required: sha"));
    };
    if !is_commit_sha(&sha) {
        return Err(argument_error(
            "sha must be a hexadecimal commit SHA of 7 to 40 characters",
        ));
    }
    super::super::unrecognized_args(argument_error, &parsed.unrecognized)?;

    Ok(super::super::Args {
        action: super::super::Action::Pr(super::Action::ForCommit { limit }),
        target: sha,
        repo: parsed.repo,
    })
}

fn is_commit_sha(value: &str) -> bool {
    (7..=40).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) fn execute(sha: &str, repo: Option<String>, limit: usize) -> Result<serde_json::Value> {
    let repository = super::super::target::resolve_repo(repo, argument_error)?;
    Ok(output::success(usecase::search::for_commit(
        &repository,
        sha,
        limit,
    )?))
}

pub(super) fn argument_error(message: &str) -> Exit {
    super::super::argument_error(
        &format!("usage: {PROGRAM_NAME} pr for-commit [-h] [--repo REPO] [--limit N] sha"),
        "pr for-commit",
        message,
    )
}

fn print_help() -> Result<()> {
    super::super::write_stdout(&format!(
        "usage: {PROGRAM_NAME} pr for-commit [-h] [--repo REPO] [--limit N] sha\n\npositional arguments:\n  sha          hexadecimal commit SHA, 7 to 40 characters\n\noptions:\n  -h, --help   show this help message and exit\n  --repo REPO  OWNER/REPO; inferred from cwd when omitted\n  --limit N    return at most N pull requests, from 1 through 100 (default: 20)\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_hex_and_overlong_sha_values() {
        for value in [
            "0123456789abcdefg",
            "0123456789abcdef0123456789abcdef012345678",
        ] {
            assert!(!is_commit_sha(value), "accepted {value}");
        }
    }
}
