use serde_json::Value;

use crate::error::{Exit, Result};

use super::{required_field, required_string_field, string_value};

pub mod checks;
pub mod files;
pub mod overview;
pub mod review_thread;
pub mod review_threads;
pub mod reviews;
pub mod triage;

fn string_field<'a>(value: &'a Value, field: &str) -> Result<&'a str> {
    value
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| Exit::invalid_response(format!("GitHub field {field} must be a string")))
}

fn nullable_location(value: &Value, field: &str) -> Result<Value> {
    let value = required_field(value, field)?;
    let valid = match field {
        "path" | "diffSide" => value.is_null() || value.is_string(),
        "line" | "originalLine" | "startLine" => value.is_null() || value.as_i64().is_some(),
        _ => false,
    };
    if !valid {
        return Err(Exit::invalid_response(format!(
            "GitHub field {field} has an invalid value"
        )));
    }
    Ok(value.clone())
}
