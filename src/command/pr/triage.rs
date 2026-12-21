use crate::error::{Exit, Result};
use crate::{output, usecase};

pub(super) fn parse_args<I>(program: &str, values: I) -> Result<super::super::Args>
where
    I: Iterator<Item = String>,
{
    let mut author = None;
    let parsed = super::super::parse_subcommand_args(
        program,
        values,
        usize::MAX,
        argument_error,
        print_help,
        |option, values| {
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
        action: super::super::Action::Pr(super::Action::Triage { numbers, author }),
        target: String::new(),
        repo: parsed.repo,
        program: program.to_owned(),
    })
}

pub(super) fn execute(
    numbers: &[String],
    author: Option<&str>,
    repo: Option<String>,
    program: &str,
) -> Result<serde_json::Value> {
    let repository = super::super::target::resolve_repo(repo, argument_error, program)?;
    Ok(output::success(usecase::pull_request::triage::execute(
        &repository,
        numbers,
        author,
    )?))
}

pub(super) fn argument_error(program: &str, message: &str) -> Exit {
    super::super::argument_error(
        program,
        &format!("usage: {program} pr triage [--repo REPO] (--author LOGIN | NUMBER...)"),
        "pr triage",
        message,
    )
}

fn print_help(program: &str) -> Result<()> {
    super::super::write_stdout(&format!(
        "usage: {program} pr triage [--repo REPO] (--author LOGIN | NUMBER...)\n\nRead merge decision evidence for pull requests.\n"
    ))
}
