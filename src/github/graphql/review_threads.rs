use serde_json::{Value, json};

use crate::error::{Exit, Result, RuntimeError};
use crate::model::Target;

use super::pagination;

const REVIEW_THREAD_SUMMARIES_QUERY: &str = r"
query ReviewThreadSummaries($owner: String!, $name: String!, $number: Int!, $cursor: String) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      reviewThreads(first: 100, after: $cursor) {
        nodes {
          id
          isResolved
          isOutdated
          path
          line
          originalLine
          startLine
          diffSide
        }
        pageInfo { hasNextPage endCursor }
      }
    }
  }
}
";

pub fn execute(target: &Target, include_resolved: bool) -> Result<Vec<Value>> {
    let (owner, name) = target
        .repository
        .split_once('/')
        .expect("repository is validated");
    let mut cursor_tracker = pagination::CursorTracker::default();
    let mut summaries = Vec::new();
    let number = target
        .number
        .parse::<i32>()
        .map_err(|_| super::invalid_graphql_response())?;

    loop {
        let variables = json!({
            "owner": owner,
            "name": name,
            "number": number,
            "cursor": cursor_tracker.cursor(),
        });

        let data = super::query(REVIEW_THREAD_SUMMARIES_QUERY, &variables)?;
        let pull_request = pagination::take_value_at(data, &["repository", "pullRequest"])?;
        if pull_request.is_null() {
            let message = format!(
                "pull request not found: {}#{}",
                target.repository, target.number
            );
            return Err(Exit::Runtime(RuntimeError::not_found(message)));
        }

        let mut connection = pagination::take_value_at(pull_request, &["reviewThreads"])?;
        summaries.extend(pagination::take_nodes(&mut connection)?);
        let Some(_) = cursor_tracker.next(&connection)? else {
            break;
        };
    }

    if !include_resolved {
        summaries.retain(|summary| summary.get("isResolved") != Some(&Value::Bool(true)));
    }
    Ok(summaries)
}
