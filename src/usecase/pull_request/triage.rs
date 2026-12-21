use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::error::{Exit, Result};
use crate::github::graphql;
use crate::model::Target;
use crate::usecase::search;

pub fn execute(repository: &str, numbers: &[String], author: Option<&str>) -> Result<Value> {
    let (numbers, search_metadata) = if let Some(author) = author {
        let result = search::pull_requests(repository, &format!("is:open author:{author}"), 100)?;
        let items = result
            .get("pullRequests")
            .and_then(Value::as_array)
            .ok_or_else(|| Exit::invalid_response("GitHub returned invalid search results"))?;
        let numbers = items
            .iter()
            .map(|item| {
                item.get("number")
                    .and_then(Value::as_u64)
                    .map(|n| n.to_string())
                    .ok_or_else(|| Exit::invalid_response("GitHub returned invalid PR number"))
            })
            .collect::<Result<Vec<_>>>()?;
        (
            numbers,
            json!({"totalCount":result["totalCount"],"truncated":result["truncated"],"incompleteResults":result["incompleteResults"]}),
        )
    } else {
        (numbers.to_vec(), Value::Null)
    };
    let mut results = Vec::new();
    let mut errors = Vec::new();
    for batch in numbers.chunks(4) {
        let fetched = std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for number in batch {
                handles.push(scope.spawn(move || {
                    let target = Target {
                        repository: repository.to_owned(),
                        number: number.to_owned(),
                    };
                    fetch(&target)
                }));
            }
            handles
                .into_iter()
                .map(|handle| handle.join().expect("triage worker must not panic"))
                .collect::<Vec<_>>()
        });
        for (number, result) in batch.iter().zip(fetched) {
            match result {
                Ok(pr) => results.push(pr),
                Err(error) => {
                    let envelope: Value = serde_json::from_str(error.stderr_line())
                        .map_err(|_| Exit::message("invalid error envelope"))?;
                    let detail = envelope
                        .get("error")
                        .ok_or_else(|| Exit::message("invalid error envelope"))?;
                    if matches!(
                        detail.get("kind").and_then(Value::as_str),
                        Some(
                            "authentication" | "network" | "rateLimited" | "timeout" | "githubCli"
                        )
                    ) {
                        return Err(error);
                    }
                    errors.push(json!({"number":number.parse::<u64>().map_err(|_| Exit::invalid_response("invalid PR number"))?,"error":detail}));
                }
            }
        }
    }
    Ok(
        json!({"repository":repository,"pullRequests":results,"errors":errors,"search":search_metadata}),
    )
}

fn fetch(target: &Target) -> Result<Value> {
    let mut pr = graphql::triage::fetch(target)?;
    let head = pr
        .get("headRefOid")
        .and_then(Value::as_str)
        .ok_or_else(|| Exit::invalid_response("GitHub returned invalid head"))?
        .to_owned();
    let deadline = Instant::now() + Duration::from_secs(90);
    let (actual, contexts, _) =
        graphql::wait_check_contexts(target, deadline, "triage timed out", &head)?;
    if actual != head {
        return Err(Exit::invalid_response(
            "pull request head changed while collecting triage data",
        ));
    }
    let checks = super::checks::triage_contexts(&contexts)?;
    let final_head = graphql::pull_request_head(target, deadline, "triage timed out")?;
    if final_head != head {
        return Err(Exit::invalid_response(
            "pull request head changed while collecting triage data",
        ));
    }
    pr.as_object_mut()
        .ok_or_else(|| Exit::invalid_response("GitHub returned invalid PR"))?
        .insert("checks".to_owned(), checks);
    Ok(pr)
}
