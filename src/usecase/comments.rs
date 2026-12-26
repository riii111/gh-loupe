use serde_json::{Map, Value};

use crate::error::Result;
use crate::github::rest;
use crate::markdown;
use crate::model::Target;

use super::{project_author, required_string_field, string_value};

pub struct CommentList {
    pub comments: Vec<Value>,
    pub total_count: usize,
    pub truncated: bool,
}

pub fn execute(
    target: &Target,
    include_details: bool,
    limit: Option<usize>,
    since: Option<&str>,
) -> Result<CommentList> {
    let comments = rest::comments(target, since)?;
    let defer_details = !include_details && (limit.is_some() || since.is_some());
    let mut comments = comments
        .into_iter()
        .map(|comment| project(&comment, include_details || defer_details))
        .collect::<Result<Vec<_>>>()?;

    if let Some(since) = since {
        comments.retain(|comment| string_value(comment, "updatedAt") > since);
    }
    comments.sort_by(|left, right| {
        string_value(left, "createdAt")
            .cmp(string_value(right, "createdAt"))
            .then_with(|| string_value(left, "id").cmp(string_value(right, "id")))
    });

    let total_count = comments.len();
    if let Some(limit) = limit {
        let start = total_count.saturating_sub(limit);
        comments.drain(..start);
    }

    if defer_details {
        for comment in &mut comments {
            let (body, omitted) = markdown::omit_details(string_value(comment, "body"));
            if omitted {
                comment["body"] = Value::String(body);
                comment["detailsOmitted"] = Value::Bool(true);
            }
        }
    }

    Ok(CommentList {
        truncated: comments.len() < total_count,
        comments,
        total_count,
    })
}

fn project(comment: &Value, include_details: bool) -> Result<Value> {
    let mut result = Map::new();
    let mut details_omitted = false;
    for (source, output) in [
        ("node_id", "id"),
        ("html_url", "url"),
        ("body", "body"),
        ("created_at", "createdAt"),
        ("updated_at", "updatedAt"),
    ] {
        let value = required_string_field(comment, source)?;
        if source == "body" && !include_details {
            let (body, omitted) = markdown::omit_details(value);
            result.insert(output.to_owned(), Value::String(body));
            details_omitted = omitted;
        } else {
            result.insert(output.to_owned(), Value::String(value.to_owned()));
        }
    }
    result.insert("detailsOmitted".to_owned(), Value::Bool(details_omitted));
    result.insert("author".to_owned(), project_author(comment, "user")?);
    Ok(Value::Object(result))
}
