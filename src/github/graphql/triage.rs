use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::error::{Exit, Result, RuntimeError};
use crate::model::Target;

use super::{pagination, query_with_deadline};
mod batch;
pub use batch::{WIDTH, fetch_batch};

const QUERY: &str = concat!(
    r"
query($owner: String!, $name: String!, $number: Int!, $reviewsCursor: String, $threadsCursor: String, $cursor: String, $includeChecks: Boolean!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      number title url isDraft baseRefName headRefOid mergeable mergeStateStatus reviewDecision
      autoMergeRequest { enabledAt }
      mergeQueueEntry { state position }
      ... @include(if: $includeChecks) {
",
    include_str!("check_contexts.graphql"),
    r"
      }
      reviews(first: 100, after: $reviewsCursor) {
        nodes { state author { login } commit { oid } submittedAt }
        pageInfo { hasNextPage endCursor }
      }
      reviewThreads(first: 100, after: $threadsCursor) {
        nodes { isResolved }
        pageInfo { hasNextPage endCursor }
      }
    }
  }
}
"
);

pub fn fetch(target: &Target) -> Result<(Value, Vec<Value>)> {
    let deadline = Instant::now() + Duration::from_secs(90);
    let (mut pr, contexts) = collect(target, None, deadline)?;
    verify_head(target, &mut pr, deadline)?;
    Ok((pr, contexts))
}

fn collect(
    target: &Target,
    mut first: Option<Value>,
    deadline: Instant,
) -> Result<(Value, Vec<Value>)> {
    let (owner, name) = target
        .repository
        .split_once('/')
        .expect("repository is validated");
    let number = target.number.parse::<i32>().map_err(|_| invalid())?;
    let mut reviews_cursor = pagination::CursorTracker::default();
    let mut threads_cursor = pagination::CursorTracker::default();
    let mut reviews = Vec::new();
    let mut unresolved = 0_u64;
    let mut result: Option<Value> = None;
    let mut reviews_done = false;
    let mut threads_done = false;

    loop {
        let mut pr = if let Some(pr) = first.take() {
            pr
        } else {
            let data = query_with_deadline(
                QUERY,
                &json!({"owner":owner,"name":name,"number":number,"reviewsCursor":reviews_cursor.cursor(),"threadsCursor":threads_cursor.cursor(),"includeChecks":result.is_none()}),
                deadline,
                "triage timed out",
            )?;
            pagination::take_value_at(data, &["repository", "pullRequest"])?
        };
        if pr.is_null() {
            return Err(Exit::Runtime(RuntimeError::not_found(format!(
                "pull request not found: {}#{}",
                target.repository, target.number
            ))));
        }

        if let Some(first) = &result
            && first.get("headRefOid") != pr.get("headRefOid")
        {
            return Err(changed_head());
        }

        let object = pr.as_object_mut().ok_or_else(invalid)?;
        let review_page = object.shift_remove("reviews").ok_or_else(invalid)?;
        let thread_page = object.shift_remove("reviewThreads").ok_or_else(invalid)?;
        if !reviews_done {
            reviews.extend(approvals(&review_page)?);
            reviews_done = reviews_cursor.next(&review_page)?.is_none();
        }
        if !threads_done {
            for thread in pagination::nodes(&thread_page)? {
                unresolved += u64::from(
                    !thread
                        .get("isResolved")
                        .and_then(Value::as_bool)
                        .ok_or_else(invalid)?,
                );
            }
            threads_done = threads_cursor.next(&thread_page)?.is_none();
        }

        if result.is_none() {
            result = Some(pr);
        }
        if reviews_done && threads_done {
            break;
        }
    }

    let mut pr = result.ok_or_else(invalid)?;
    validate(&pr, number)?;
    let object = pr.as_object_mut().ok_or_else(invalid)?;
    object.insert("approvals".to_owned(), Value::Array(reviews));
    object.insert("unresolvedThreads".to_owned(), Value::from(unresolved));

    let commits = object.shift_remove("commits").ok_or_else(invalid)?;
    let head = pr["headRefOid"].as_str().ok_or_else(invalid)?;
    if head.len() != 40 || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid());
    }

    let first_page =
        json!({"headRefOid":head, "mergeStateStatus":pr["mergeStateStatus"], "commits":commits});

    let (actual, contexts, _) = super::check_contexts(
        target,
        deadline,
        "triage timed out",
        Some(head),
        Some(first_page),
    )?;
    if actual != head {
        return Err(changed_head());
    }

    Ok((pr, contexts))
}

fn validate(pr: &Value, number: i32) -> Result<()> {
    for field in [
        "title",
        "url",
        "baseRefName",
        "headRefOid",
        "mergeable",
        "mergeStateStatus",
    ] {
        if pr.get(field).and_then(Value::as_str).is_none() {
            return Err(invalid());
        }
    }

    if pr.get("number").and_then(Value::as_i64) != Some(i64::from(number))
        || pr.get("isDraft").and_then(Value::as_bool).is_none()
    {
        return Err(invalid());
    }
    if !pr
        .get("reviewDecision")
        .is_some_and(|v| v.is_null() || v.is_string())
    {
        return Err(invalid());
    }

    match pr.get("autoMergeRequest") {
        Some(Value::Null) => {}
        Some(value)
            if value
                .get("enabledAt")
                .is_some_and(|v| v.is_null() || v.is_string()) => {}
        _ => return Err(invalid()),
    }

    match pr.get("mergeQueueEntry") {
        Some(Value::Null) => {}
        Some(value)
            if value.get("state").is_some_and(Value::is_string)
                && value.get("position").is_some_and(Value::is_u64) => {}
        _ => return Err(invalid()),
    }
    Ok(())
}

fn verify_head(target: &Target, pr: &mut Value, deadline: Instant) -> Result<()> {
    let head = pr["headRefOid"].as_str().ok_or_else(invalid)?;

    if pr["mergeStateStatus"] != "UNKNOWN" {
        if super::pull_request_head(target, deadline, "triage timed out")? != head {
            return Err(changed_head());
        }
        return Ok(());
    }
    let (owner, name) = target
        .repository
        .split_once('/')
        .expect("repository is validated");
    std::thread::sleep(Duration::from_millis(300));

    let data = super::query_with_deadline(
        "query($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { headRefOid mergeable mergeStateStatus } } }",
        &json!({"owner":owner,"name":name,"number":pr["number"]}),
        deadline,
        "triage timed out",
    )?;

    let latest = pagination::value_at(&data, &["repository", "pullRequest"])?;
    if latest.is_null() {
        return Err(Exit::Runtime(RuntimeError::not_found(format!(
            "pull request not found: {}#{}",
            target.repository, target.number
        ))));
    }
    update_state(pr, latest, true)
}

fn update_state(pr: &mut Value, latest: &Value, include_state: bool) -> Result<()> {
    if pr
        .get("headRefOid")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?
        != latest
            .get("headRefOid")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?
    {
        return Err(changed_head());
    }
    if include_state {
        for key in ["mergeable", "mergeStateStatus"] {
            pr[key] = latest
                .get(key)
                .filter(|v| v.is_string())
                .ok_or_else(invalid)?
                .clone();
        }
    }
    Ok(())
}

fn changed_head() -> Exit {
    Exit::invalid_response("pull request head changed while collecting triage data")
}

fn approvals(page: &Value) -> Result<Vec<Value>> {
    let mut approvals = Vec::new();
    for review in pagination::nodes(page)? {
        let state = review
            .get("state")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        if state == "APPROVED" {
            let nested = |field, key| match review.get(field) {
                Some(Value::Null) => Ok(Value::Null),
                Some(value) => Ok(Value::String(
                    value
                        .get(key)
                        .and_then(Value::as_str)
                        .ok_or_else(invalid)?
                        .to_owned(),
                )),
                None => Err(invalid()),
            };

            let submitted = review
                .get("submittedAt")
                .filter(|v| v.is_null() || v.is_string())
                .ok_or_else(invalid)?;
            approvals.push(json!({"author":nested("author", "login")?,"commitOid":nested("commit", "oid")?,"submittedAt":submitted}));
        }
    }
    Ok(approvals)
}

fn invalid() -> Exit {
    Exit::invalid_response("GitHub returned invalid triage data")
}
