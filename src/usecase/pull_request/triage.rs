use serde_json::{Value, json};

use crate::error::{Exit, Result};
use crate::github::graphql;
use crate::model::Target;
use crate::usecase::search;

pub fn execute(
    repository: &str,
    numbers: &[String],
    author: Option<&str>,
    exclude_drafts: bool,
    progress: impl Fn(usize, usize),
) -> Result<Value> {
    let (numbers, search_metadata) = if let Some(author) = author {
        let draft_filter = if exclude_drafts { " draft:false" } else { "" };
        let result = search::pull_requests(
            repository,
            &format!("is:open author:{author}{draft_filter}"),
            100,
        )?;
        let items = result
            .get("pullRequests")
            .and_then(Value::as_array)
            .ok_or_else(|| Exit::invalid_response("GitHub returned invalid search results"))?;
        let numbers = items
            .iter()
            .filter(|item| !exclude_drafts || item["isDraft"] == false)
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
    progress(0, numbers.len());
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
        progress(results.len() + errors.len(), numbers.len());
    }
    Ok(
        json!({"repository":repository,"pullRequests":results,"errors":errors,"search":search_metadata}),
    )
}

fn fetch(target: &Target) -> Result<Value> {
    let (mut pr, contexts) = graphql::triage::fetch(target)?;
    pr["checks"] = super::checks::triage_contexts(&contexts)?;
    Ok(pr)
}
