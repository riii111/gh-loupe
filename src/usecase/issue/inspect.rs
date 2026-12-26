use serde_json::{Map, Value};

use crate::error::{Exit, Result};
use crate::github::rest;
use crate::model::Target;
use crate::usecase::{comments, project_author, required_field, required_string_field};

pub fn overview(target: &Target) -> Result<Value> {
    let issue = project_issue(&rest::issue(target)?)?;
    let mut result = Map::new();
    result.insert(
        "repository".to_owned(),
        Value::String(target.repository.clone()),
    );
    result.insert("issue".to_owned(), issue);
    Ok(Value::Object(result))
}

pub fn comments(
    target: &Target,
    include_details: bool,
    limit: Option<usize>,
    since: Option<&str>,
) -> Result<Value> {
    reject_pull_request(&rest::issue(target)?)?;
    let comments = comments::execute(target, include_details, limit, since)?;

    let mut result = Map::new();
    result.insert(
        "repository".to_owned(),
        Value::String(target.repository.clone()),
    );
    result.insert("comments".to_owned(), Value::Array(comments.comments));
    if limit.is_some() || since.is_some() {
        result.insert("totalCount".to_owned(), Value::from(comments.total_count));
        result.insert("truncated".to_owned(), Value::Bool(comments.truncated));
    }
    Ok(Value::Object(result))
}

fn project_issue(issue: &Value) -> Result<Value> {
    reject_pull_request(issue)?;

    let mut result = Map::new();
    result.insert("number".to_owned(), required_u64(issue, "number")?);
    result.insert(
        "title".to_owned(),
        Value::String(required_string_field(issue, "title")?.to_owned()),
    );
    result.insert(
        "url".to_owned(),
        Value::String(required_string_field(issue, "html_url")?.to_owned()),
    );
    result.insert(
        "state".to_owned(),
        Value::String(normalize_enum(required_string_field(issue, "state")?)),
    );
    result.insert(
        "stateReason".to_owned(),
        nullable_enum_field(issue, "state_reason")?,
    );
    result.insert("body".to_owned(), nullable_string_field(issue, "body")?);
    result.insert("author".to_owned(), project_author(issue, "user")?);
    result.insert("labels".to_owned(), project_labels(issue)?);
    result.insert("assignees".to_owned(), project_logins(issue, "assignees")?);
    result.insert("milestone".to_owned(), project_milestone(issue)?);
    result.insert(
        "createdAt".to_owned(),
        Value::String(required_string_field(issue, "created_at")?.to_owned()),
    );
    result.insert(
        "updatedAt".to_owned(),
        Value::String(required_string_field(issue, "updated_at")?.to_owned()),
    );
    result.insert(
        "closedAt".to_owned(),
        nullable_string_field(issue, "closed_at")?,
    );
    result.insert("subIssues".to_owned(), project_sub_issues(issue)?);
    result.insert("dependencies".to_owned(), project_dependencies(issue)?);
    Ok(Value::Object(result))
}

fn reject_pull_request(issue: &Value) -> Result<()> {
    if issue.get("pull_request").is_some() {
        return Err(Exit::invalid_response(
            "GitHub target is a pull request; use the pr commands",
        ));
    }
    Ok(())
}

fn project_labels(issue: &Value) -> Result<Value> {
    let labels = required_array(issue, "labels")?;
    let mut names = labels
        .iter()
        .map(|label| {
            let name = label
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| Exit::invalid_response("GitHub label name must be a string"))?;
            Ok(name.to_owned())
        })
        .collect::<Result<Vec<_>>>()?;

    names.sort_unstable();
    Ok(Value::Array(names.into_iter().map(Value::String).collect()))
}

fn project_logins(value: &Value, field: &str) -> Result<Value> {
    let users = required_array(value, field)?;
    let mut logins = users
        .iter()
        .map(|user| {
            user.get("login")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| Exit::invalid_response("GitHub user login must be a string"))
        })
        .collect::<Result<Vec<_>>>()?;

    logins.sort_unstable();
    Ok(Value::Array(
        logins.into_iter().map(Value::String).collect(),
    ))
}

fn project_milestone(issue: &Value) -> Result<Value> {
    match required_field(issue, "milestone")? {
        Value::Null => Ok(Value::Null),
        Value::Object(milestone) => {
            let milestone = Value::Object(milestone.clone());
            let mut result = Map::new();
            result.insert(
                "title".to_owned(),
                Value::String(required_string_field(&milestone, "title")?.to_owned()),
            );
            result.insert(
                "state".to_owned(),
                Value::String(normalize_enum(required_string_field(&milestone, "state")?)),
            );
            result.insert(
                "dueOn".to_owned(),
                nullable_string_field(&milestone, "due_on")?,
            );
            Ok(Value::Object(result))
        }
        _ => Err(Exit::invalid_response(
            "GitHub milestone must be an object or null",
        )),
    }
}

fn project_sub_issues(issue: &Value) -> Result<Value> {
    let Some(summary) = issue.get("sub_issues_summary") else {
        return Ok(Value::Null);
    };
    if summary.is_null() {
        return Ok(Value::Null);
    }
    let mut result = Map::new();
    result.insert("total".to_owned(), required_u64(summary, "total")?);
    result.insert("completed".to_owned(), required_u64(summary, "completed")?);
    Ok(Value::Object(result))
}

fn project_dependencies(issue: &Value) -> Result<Value> {
    let Some(summary) = issue.get("issue_dependencies_summary") else {
        return Ok(Value::Null);
    };
    if summary.is_null() {
        return Ok(Value::Null);
    }
    let mut result = Map::new();
    result.insert("blockedBy".to_owned(), required_u64(summary, "blocked_by")?);
    result.insert("blocking".to_owned(), required_u64(summary, "blocking")?);
    Ok(Value::Object(result))
}

fn required_array<'a>(value: &'a Value, field: &str) -> Result<&'a [Value]> {
    required_field(value, field)?
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| Exit::invalid_response(format!("GitHub field {field} must be an array")))
}

fn nullable_string_field(value: &Value, field: &str) -> Result<Value> {
    match required_field(value, field)? {
        Value::Null => Ok(Value::Null),
        Value::String(value) => Ok(Value::String(value.clone())),
        _ => Err(Exit::invalid_response(format!(
            "GitHub field {field} must be a string or null"
        ))),
    }
}

fn nullable_enum_field(value: &Value, field: &str) -> Result<Value> {
    match required_field(value, field)? {
        Value::Null => Ok(Value::Null),
        Value::String(value) => Ok(Value::String(normalize_enum(value))),
        _ => Err(Exit::invalid_response(format!(
            "GitHub field {field} must be a string or null"
        ))),
    }
}

fn required_u64(value: &Value, field: &str) -> Result<Value> {
    required_field(value, field)?
        .as_u64()
        .map(Value::from)
        .ok_or_else(|| Exit::invalid_response(format!("GitHub field {field} must be an integer")))
}

fn normalize_enum(value: &str) -> String {
    value.to_ascii_uppercase()
}
