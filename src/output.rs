use std::time::SystemTime;

use serde_json::{Map, Value};

pub fn success(data: Value) -> Value {
    success_with_version(data, 1)
}

pub fn success_with_version(data: Value, version: u8) -> Value {
    Value::Object(Map::from_iter([
        ("schemaVersion".to_owned(), Value::from(version)),
        (
            "observedAt".to_owned(),
            Value::String(utc_rfc3339(SystemTime::now())),
        ),
        ("data".to_owned(), data),
    ]))
}

fn utc_rfc3339(time: SystemTime) -> String {
    time::OffsetDateTime::from(time)
        .replace_nanosecond(0)
        .expect("zero nanoseconds is valid")
        .format(&time::format_description::well_known::Rfc3339)
        .expect("system time fits RFC3339")
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use serde_json::json;

    use super::*;

    #[test]
    fn envelope_uses_schema_v1_and_utc_completion_time() {
        let envelope = success(json!({"value": 42}));

        assert_eq!(envelope["schemaVersion"], 1);
        assert_eq!(envelope["data"], json!({"value": 42}));
        let observed_at = envelope["observedAt"].as_str().expect("observedAt string");
        assert_eq!(observed_at.len(), 20);
        assert!(observed_at.ends_with('Z'));
    }

    #[test]
    fn utc_timestamp_handles_epoch_and_leap_day() {
        assert_eq!(utc_rfc3339(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        assert_eq!(
            utc_rfc3339(UNIX_EPOCH + Duration::from_secs(1_709_251_199)),
            "2024-02-29T23:59:59Z"
        );
    }
}
