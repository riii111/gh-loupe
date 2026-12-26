mod issue;
mod pr;
mod search;
mod since;
mod target;

use std::env;
use std::io::{self, Write};

use crate::error::{Exit, Result};

const PROGRAM_NAME: &str = env!("CARGO_PKG_NAME");

struct Args {
    action: Action,
    target: String,
    repo: Option<String>,
}

enum Action {
    Pr(pr::Action),
    Issue(issue::Action),
    Search(search::Action),
}

pub fn run() -> Result<()> {
    let Args {
        action,
        target,
        repo,
    } = parse_args()?;
    let result = match action {
        Action::Pr(action) => pr::execute(action, &target, repo)?,
        Action::Issue(action) => issue::execute(action, &target, repo)?,
        Action::Search(action) => search::execute(action, &target, repo)?,
    };
    let output =
        serde_json::to_string(&result).map_err(|error| Exit::message(error.to_string()))?;
    write_stdout(&format!("{output}\n"))
}

fn parse_args() -> Result<Args> {
    let mut values = env::args_os()
        .skip(1)
        .map(std::ffi::OsString::into_string)
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| root_argument_error("arguments must be valid UTF-8"))?
        .into_iter();
    let Some(mut resource_value) = values.next() else {
        return Err(root_argument_error(
            "the following arguments are required: resource",
        ));
    };
    if resource_value == "--version" {
        print_version()?;
        std::process::exit(0);
    }
    let root_positional_only = resource_value == "--";
    if root_positional_only {
        let Some(value) = values.next() else {
            return Err(root_argument_error(
                "the following arguments are required: resource",
            ));
        };
        resource_value = value;
    }
    if !root_positional_only && (resource_value == "-h" || resource_value == "--help") {
        print_root_help()?;
        std::process::exit(0);
    }

    match resource_value.as_str() {
        "pr" => pr::parse(values),
        "issue" => issue::parse(values),
        "search" => search::parse(values),
        other => Err(root_argument_error(&format!(
            "argument resource: invalid choice: '{other}' (choose from 'pr', 'issue', 'search')"
        ))),
    }
}

fn root_usage() -> String {
    format!("usage: {PROGRAM_NAME} [-h] [--version] {{pr,issue,search}} ...")
}

fn root_argument_error(message: &str) -> Exit {
    argument_error(&root_usage(), "", message)
}

pub fn argument_error(usage: &str, command: &str, message: &str) -> Exit {
    let command = if command.is_empty() {
        PROGRAM_NAME.to_owned()
    } else {
        format!("{PROGRAM_NAME} {command}")
    };
    Exit {
        message: format!("{usage}\n{command}: error: {message}"),
        code: 2,
    }
}

pub fn exact_long_option_value<'a>(value: &'a str, option: &str) -> Option<&'a str> {
    let (name, value) = value.split_once('=')?;
    (name == option).then_some(value)
}

fn limit_option(
    option: &str,
    values: &mut impl Iterator<Item = String>,
) -> std::result::Result<Option<u8>, &'static str> {
    let next;
    let value = if option == "--limit" {
        next = values
            .next()
            .filter(|value| value == "-" || !value.starts_with('-'))
            .ok_or("argument --limit: expected one argument")?;
        &next
    } else if let Some(value) = exact_long_option_value(option, "--limit") {
        value
    } else {
        return Ok(None);
    };
    value
        .parse::<u8>()
        .ok()
        .filter(|n| (1..=100).contains(n))
        .map(Some)
        .ok_or("argument --limit: must be between 1 and 100")
}

struct SubcommandArgs {
    positionals: Vec<String>,
    repo: Option<String>,
    unrecognized: Vec<String>,
}

fn parse_subcommand_args<I, F>(
    mut values: I,
    positional_count: usize,
    argument_error: fn(&str) -> Exit,
    print_help: fn() -> Result<()>,
    mut parse_option: F,
) -> Result<SubcommandArgs>
where
    I: Iterator<Item = String>,
    F: FnMut(&str, &mut I) -> Result<bool>,
{
    let mut positionals = Vec::new();
    let mut repo = None;
    let mut positional_only = false;
    let mut unrecognized = Vec::new();

    while let Some(value) = values.next() {
        if positional_only {
            if positionals.len() < positional_count {
                positionals.push(value);
            } else {
                unrecognized.push(value);
            }
            continue;
        }
        if value == "--" {
            positional_only = true;
            continue;
        }
        if let Some(value) = exact_long_option_value(&value, "--repo") {
            repo = Some(value.to_owned());
            continue;
        }
        match value.as_str() {
            "--repo" => {
                let Some(value) = values.next() else {
                    return Err(argument_error("argument --repo: expected one argument"));
                };
                if value != "-" && value.starts_with('-') {
                    return Err(argument_error("argument --repo: expected one argument"));
                }
                repo = Some(value);
            }
            "-h" | "--help" => {
                print_help()?;
                std::process::exit(0);
            }
            option => {
                if parse_option(option, &mut values)? {
                    continue;
                }
                if option.starts_with('-') || positionals.len() >= positional_count {
                    unrecognized.push(value);
                } else {
                    positionals.push(value);
                }
            }
        }
    }

    Ok(SubcommandArgs {
        positionals,
        repo,
        unrecognized,
    })
}

fn parse_target_args<I>(
    values: I,
    argument_error: fn(&str) -> Exit,
    print_help: fn() -> Result<()>,
) -> Result<(String, Option<String>)>
where
    I: Iterator<Item = String>,
{
    let parsed = parse_subcommand_args(values, 1, argument_error, print_help, |_, _| Ok(false))?;
    let mut positionals = parsed.positionals.into_iter();
    let Some(target) = positionals.next() else {
        return Err(argument_error(
            "the following arguments are required: target",
        ));
    };
    unrecognized_args(argument_error, &parsed.unrecognized)?;
    Ok((target, parsed.repo))
}

fn unrecognized_args(argument_error: fn(&str) -> Exit, unrecognized: &[String]) -> Result<()> {
    if unrecognized.is_empty() {
        Ok(())
    } else {
        Err(argument_error(&format!(
            "unrecognized arguments: {}",
            unrecognized.join(" ")
        )))
    }
}

fn print_root_help() -> Result<()> {
    let text = format!(
        "{}\n\nRead fixed GitHub PR and Issue metadata without mutations.\n\npositional arguments:\n  {{pr,issue,search}}\n    pr        read pull request metadata and review data\n    issue     read issue metadata, comments, and relations\n    search    search Issues or pull requests\n\noptions:\n  -h, --help  show this help message and exit\n  --version   show program's version and exit\n",
        root_usage()
    );
    write_stdout(&text)
}

fn print_version() -> Result<()> {
    let text = format!("{} {}\n", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    write_stdout(&text)
}

fn write_stdout(text: &str) -> Result<()> {
    match io::stdout().write_all(text.as_bytes()) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(error) => Err(Exit::message(format!("failed to write stdout: {error}"))),
    }
}
