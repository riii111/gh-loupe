use serde_json::{Map, Value};

use crate::error::{Exit, Result};
use crate::github::rest;
use crate::markdown;
use crate::model::Target;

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
    let mut comments =
        project_comments(rest::issue_comments(target, since)?, include_details, since)?;
    if let Some(limit) = limit {
        let start = comments.total_count.saturating_sub(limit);
        comments.comments.drain(..start);
        comments.truncated = comments.comments.len() < comments.total_count;
    }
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

struct CommentList {
    comments: Vec<Value>,
    total_count: usize,
    truncated: bool,
}

fn project_comments(
    comments: Vec<Value>,
    include_details: bool,
    since: Option<&str>,
) -> Result<CommentList> {
    let mut comments = comments
        .into_iter()
        .map(|comment| project_comment(comment, include_details))
        .collect::<Result<Vec<_>>>()?;
    if let Some(since) = since {
        comments.retain(|comment| comment.updated_at.as_str() > since);
    }
    comments.sort_by(|left, right| {
        left.created_at
            .cmp(&right.created_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    let total_count = comments.len();
    Ok(CommentList {
        comments: comments.into_iter().map(|comment| comment.value).collect(),
        total_count,
        truncated: false,
    })
}

struct Comment {
    id: String,
    created_at: String,
    updated_at: String,
    value: Value,
}

fn project_comment(comment: Value, include_details: bool) -> Result<Comment> {
    let id = required_string_field(&comment, "node_id")?.to_owned();
    let created_at = required_string_field(&comment, "created_at")?.to_owned();
    let updated_at = required_string_field(&comment, "updated_at")?.to_owned();
    let mut result = Map::new();
    result.insert("id".to_owned(), Value::String(id.clone()));
    result.insert(
        "url".to_owned(),
        Value::String(required_string_field(&comment, "html_url")?.to_owned()),
    );
    result.insert("author".to_owned(), project_author(&comment, "user")?);
    let body = required_string_field(&comment, "body")?;
    let (body, details_omitted) = if include_details {
        (body.to_owned(), false)
    } else {
        markdown::omit_details(body)
    };
    result.insert("body".to_owned(), Value::String(body));
    result.insert("createdAt".to_owned(), Value::String(created_at.clone()));
    result.insert(
        "updatedAt".to_owned(),
        Value::String(required_string_field(&comment, "updated_at")?.to_owned()),
    );
    result.insert("detailsOmitted".to_owned(), Value::Bool(details_omitted));
    Ok(Comment {
        id,
        created_at,
        updated_at,
        value: Value::Object(result),
    })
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

fn project_author(value: &Value, field: &str) -> Result<Value> {
    match required_field(value, field)? {
        Value::Null => Ok(Value::Null),
        Value::Object(user) => user
            .get("login")
            .and_then(Value::as_str)
            .map(|login| Value::String(login.to_owned()))
            .ok_or_else(|| Exit::invalid_response("GitHub user login must be a string")),
        _ => Err(Exit::invalid_response(
            "GitHub user must be an object or null",
        )),
    }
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

fn required_field<'a>(value: &'a Value, field: &str) -> Result<&'a Value> {
    value
        .get(field)
        .ok_or_else(|| Exit::invalid_response(format!("GitHub response omitted {field}")))
}

fn required_array<'a>(value: &'a Value, field: &str) -> Result<&'a [Value]> {
    required_field(value, field)?
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| Exit::invalid_response(format!("GitHub field {field} must be an array")))
}

fn required_string_field<'a>(value: &'a Value, field: &str) -> Result<&'a str> {
    required_field(value, field)?
        .as_str()
        .ok_or_else(|| Exit::invalid_response(format!("GitHub field {field} must be a string")))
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
