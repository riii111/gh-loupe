use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};

pub(super) fn parse_option(
    option: &str,
    values: &mut impl Iterator<Item = String>,
) -> Result<Option<String>, &'static str> {
    let next;
    let value = if option == "--since" {
        next = values
            .next()
            .filter(|v| v == "-" || !v.starts_with('-'))
            .ok_or("argument --since: expected one argument")?;
        &next
    } else if let Some(value) = super::exact_long_option_value(option, "--since") {
        value
    } else {
        return Ok(None);
    };

    normalize(value)
        .map(Some)
        .ok_or("argument --since: expected a timestamp such as 2026-01-01T01:00:00Z")
}

fn normalize(value: &str) -> Option<String> {
    // The RFC parser accepts other separators, lowercase z and leap-second stand-ins.
    if value.as_bytes().get(10) != Some(&b'T')
        || value.ends_with('z')
        || value.get(17..19) == Some("60")
    {
        return None;
    }
    let utc = OffsetDateTime::parse(value, &Rfc3339)
        .ok()?
        .checked_to_offset(UtcOffset::UTC)?;

    // GitHub reports whole seconds, so truncation preserves the exclusive boundary.
    utc.replace_nanosecond(0).ok()?.format(&Rfc3339).ok()
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn offsets_cross_calendar_boundaries_and_fractional_seconds_are_truncated() {
        for (input, expected) in [
            (
                "2024-03-01T00:15:59.9999999999+00:30",
                "2024-02-29T23:45:59Z",
            ),
            ("2025-12-31T23:30:00-01:00", "2026-01-01T00:30:00Z"),
        ] {
            assert_eq!(normalize(input).as_deref(), Some(expected), "{input}");
        }
    }

    #[test]
    fn rejects_unrepresentable_utc_dates_and_unsupported_rfc_variants() {
        for input in [
            "0000-01-01T00:00:00+01:00",
            "9999-12-31T23:59:59-01:00",
            "2026-01-01 00:00:00Z",
            "2026-01-01T00:00:00z",
            "2026-01-31T23:59:60Z",
        ] {
            assert_eq!(normalize(input), None, "{input}");
        }
    }
}
