use serde_json::{Value, json};

use crate::error::{Exit, Result, RuntimeError};
use crate::model::Target;

use super::{pagination, query};

const QUERY: &str = r"
query($owner: String!, $name: String!, $number: Int!, $reviewsCursor: String, $threadsCursor: String) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      number title url isDraft baseRefName headRefOid mergeable mergeStateStatus reviewDecision
      autoMergeRequest { enabledAt }
      mergeQueueEntry { state position }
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
";

pub fn fetch(target: &Target) -> Result<Value> {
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
        let data = query(
            QUERY,
            &json!({"owner":owner,"name":name,"number":number,"reviewsCursor":reviews_cursor.cursor(),"threadsCursor":threads_cursor.cursor()}),
        )?;
        let mut pr = pagination::take_value_at(data, &["repository", "pullRequest"])?;
        if pr.is_null() {
            return Err(Exit::runtime(&RuntimeError::not_found(format!(
                "pull request not found: {}#{}",
                target.repository, target.number
            ))));
        }
        if let Some(first) = &result
            && first.get("headRefOid") != pr.get("headRefOid")
        {
            return Err(Exit::invalid_response(
                "pull request head changed while collecting triage data",
            ));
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
    let object = pr.as_object_mut().ok_or_else(invalid)?;
    object.insert("approvals".to_owned(), Value::Array(reviews));
    object.insert("unresolvedThreads".to_owned(), Value::from(unresolved));
    Ok(pr)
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
