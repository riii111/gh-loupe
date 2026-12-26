use serde_json::{Map, Value};

use crate::error::{Exit, Result};
use crate::github::graphql;
use crate::model::Target;

use super::{nullable_location, string_field};

pub fn execute(target: &Target, include_resolved: bool) -> Result<Vec<Value>> {
    graphql::review_threads::execute(target, include_resolved)?
        .iter()
        .map(project_review_thread_summary)
        .collect()
}

fn project_review_thread_summary(summary: &Value) -> Result<Value> {
    let id = string_field(summary, "id")?.to_owned();
    let mut value = Map::new();
    value.insert("id".to_owned(), Value::String(id));
    value.insert(
        "isResolved".to_owned(),
        Value::Bool(bool_field(summary, "isResolved")?),
    );
    value.insert(
        "isOutdated".to_owned(),
        Value::Bool(bool_field(summary, "isOutdated")?),
    );
    for field in ["path", "line", "originalLine", "startLine", "diffSide"] {
        value.insert(field.to_owned(), nullable_location(summary, field)?);
    }
    Ok(Value::Object(value))
}

fn bool_field(value: &Value, field: &str) -> Result<bool> {
    value
        .get(field)
        .and_then(Value::as_bool)
        .ok_or_else(|| Exit::invalid_response(format!("GitHub field {field} must be a boolean")))
}
