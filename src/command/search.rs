use crate::command::{PROGRAM_NAME, limit_option};
use crate::error::{Exit, Result};
use crate::output;
use crate::usecase;

const DEFAULT_LIMIT: usize = 20;

#[derive(Clone, Copy)]
pub(super) enum Action {
    Issues { limit: usize },
    PullRequests { limit: usize },
}

pub(super) fn parse<I>(mut remaining: I) -> Result<super::Args>
where
    I: Iterator<Item = String>,
{
    let Some(subcommand) = remaining.next() else {
        return Err(search_argument_error(
            "the following arguments are required: subcommand",
        ));
    };
    match subcommand.as_str() {
        "issues" => parse_args(remaining, ActionKind::Issues),
        "prs" => parse_args(remaining, ActionKind::PullRequests),
        "-h" | "--help" => {
            print_help()?;
            std::process::exit(0);
        }
        _ => Err(search_argument_error(&format!(
            "argument subcommand: invalid choice: '{subcommand}' (choose from 'issues', 'prs')"
        ))),
    }
}

#[derive(Clone, Copy)]
enum ActionKind {
    Issues,
    PullRequests,
}

fn parse_args<I>(values: I, kind: ActionKind) -> Result<super::Args>
where
    I: Iterator<Item = String>,
{
    let mut limit = DEFAULT_LIMIT;
    let print_help: fn() -> Result<()> = match kind {
        ActionKind::Issues => print_issues_help,
        ActionKind::PullRequests => print_pull_requests_help,
    };
    let parsed =
        super::parse_subcommand_args(values, 1, argument_error, print_help, |option, values| {
            if let Some(value) = limit_option(option, values).map_err(argument_error)? {
                limit = usize::from(value);
                return Ok(true);
            }
            Ok(false)
        })?;
    let mut positionals = parsed.positionals.into_iter();
    let Some(query) = positionals.next() else {
        return Err(argument_error(
            "the following arguments are required: query",
        ));
    };
    if query.trim().is_empty() {
        return Err(argument_error("query must not be empty"));
    }
    if contains_scope_or_type_qualifier(&query) {
        return Err(argument_error(
            "query must not contain repository or issue type qualifiers",
        ));
    }
    super::unrecognized_args(argument_error, &parsed.unrecognized)?;
    let action = match kind {
        ActionKind::Issues => Action::Issues { limit },
        ActionKind::PullRequests => Action::PullRequests { limit },
    };
    Ok(super::Args {
        action: super::Action::Search(action),
        target: query,
        repo: parsed.repo,
    })
}

fn contains_scope_or_type_qualifier(query: &str) -> bool {
    query.split_whitespace().any(|token| {
        let token = token
            .trim_matches(|character: char| matches!(character, '(' | ')' | ','))
            .to_ascii_lowercase();
        let token = token.strip_prefix('-').unwrap_or(&token);
        token.starts_with("repo:")
            || token.starts_with("org:")
            || token.starts_with("user:")
            || matches!(token, "is:issue" | "is:pr" | "type:issue" | "type:pr")
    })
}

pub(super) fn execute(
    action: Action,
    query: &str,
    repo: Option<String>,
) -> Result<serde_json::Value> {
    let repository = super::target::resolve_repo(repo, argument_error)?;
    let data = match action {
        Action::Issues { limit } => usecase::search::issues(&repository, query, limit)?,
        Action::PullRequests { limit } => {
            usecase::search::pull_requests(&repository, query, limit)?
        }
    };
    Ok(output::success(data))
}

fn usage() -> String {
    format!("usage: {PROGRAM_NAME} search [-h] {{issues,prs}} ...")
}

fn search_argument_error(message: &str) -> Exit {
    super::argument_error(&usage(), "search", message)
}

fn argument_error(message: &str) -> Exit {
    super::argument_error(
        &format!(
            "usage: {PROGRAM_NAME} search {{issues,prs}} [-h] [--repo REPO] [--limit N] query"
        ),
        "search",
        message,
    )
}

fn print_help() -> Result<()> {
    let text = format!(
        "{}\n\npositional arguments:\n  {{issues,prs}}\n    issues    search Issues in one repository\n    prs       search pull requests in one repository\n\noptions:\n  -h, --help  show this help message and exit\n",
        usage()
    );
    super::write_stdout(&text)
}

fn print_issues_help() -> Result<()> {
    print_subcommand_help("issues", "search Issues in one repository")
}

fn print_pull_requests_help() -> Result<()> {
    print_subcommand_help("prs", "search pull requests in one repository")
}

fn print_subcommand_help(name: &str, description: &str) -> Result<()> {
    super::write_stdout(&format!(
        "usage: {PROGRAM_NAME} search {name} [-h] [--repo REPO] [--limit N] query\n\npositional arguments:\n  query       GitHub search keywords\n\noptions:\n  -h, --help   show this help and exit\n  --repo REPO  OWNER/REPO; inferred from cwd when omitted\n  --limit N    return at most N items, from 1 through 100 (default: 20)\n\n{description}\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_numeric_limit() {
        assert!(limit_option("--limit=not-a-number", &mut std::iter::empty()).is_err());
    }

    #[test]
    fn rejects_scope_and_issue_type_qualifiers() {
        for query in [
            "repo:other/repo keyword",
            "org:other keyword",
            "user:other keyword",
            "is:issue keyword",
            "is:pr keyword",
            "type:issue keyword",
            "type:pr keyword",
            "-repo:owner/repo keyword",
        ] {
            assert!(contains_scope_or_type_qualifier(query));
        }
        assert!(!contains_scope_or_type_qualifier("state:open keyword"));
    }
}
