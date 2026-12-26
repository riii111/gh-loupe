use serde_json::Value;

use crate::error::{Exit, Result};

pub mod comments;
pub mod issue;
pub mod pull_request;
pub mod search;

fn required_field<'a>(value: &'a Value, field: &str) -> Result<&'a Value> {
    value
        .get(field)
        .ok_or_else(|| Exit::invalid_response(format!("GitHub response omitted {field}")))
}

fn required_string_field<'a>(value: &'a Value, field: &str) -> Result<&'a str> {
    let value = required_field(value, field)?;
    value
        .as_str()
        .ok_or_else(|| Exit::invalid_response(format!("GitHub field {field} must be a string")))
}

fn string_value<'a>(value: &'a Value, field: &str) -> &'a str {
    value[field]
        .as_str()
        .expect("projected comment string was validated")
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
