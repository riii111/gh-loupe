use std::fmt::Write;

use super::{
    Duration, Exit, Instant, Result, RuntimeError, Target, Value, changed_head, collect, invalid,
    json, pagination,
};
use crate::github::graphql::query_with_deadline;

pub const WIDTH: usize = 5;
type Snapshot = (Value, Vec<Value>);

#[derive(Clone, Copy)]
enum Fields {
    Details,
    Full,
    State,
    Head,
}

pub fn fetch_batch(
    repository: &str,
    numbers: &[String],
    parallel_state: bool,
) -> Result<Vec<Result<Snapshot>>> {
    let deadline = Instant::now() + Duration::from_secs(90);
    let targets = numbers
        .iter()
        .map(|n| Target {
            repository: repository.to_owned(),
            number: n.clone(),
        })
        .collect::<Vec<_>>();
    let fields = if parallel_state {
        Fields::Details
    } else {
        Fields::Full
    };
    let requests = targets.iter().map(|t| (t, fields)).collect::<Vec<_>>();
    let (pages, observed) = if parallel_state {
        std::thread::scope(|scope| {
            let states = scope.spawn(|| {
                let rows = read(
                    &targets
                        .iter()
                        .map(|t| (t, Fields::State))
                        .collect::<Vec<_>>(),
                    deadline,
                );
                (rows, Instant::now())
            });
            let details = read(&requests, deadline);
            let (states, when) = states.join().expect("state worker must not panic");
            let pages = details?
                .into_iter()
                .zip(states?)
                .map(|(detail, state)| {
                    let mut pr = detail?;
                    let state = state?;
                    update_state(&mut pr, &state, true)?;
                    Ok(pr)
                })
                .collect::<Vec<_>>();
            Ok::<_, Exit>((pages, when))
        })?
    } else {
        (read(&requests, deadline)?, Instant::now())
    };
    let mut results = Vec::new();
    let mut checks = Vec::new();
    let mut retry = false;
    for (target, page) in targets.iter().zip(pages) {
        let result = page.and_then(|pr| collect(target, Some(pr), deadline));
        match result {
            Ok((ref pr, _)) => {
                let fields = if pr["mergeStateStatus"] == "UNKNOWN" {
                    retry = true;
                    Fields::State
                } else {
                    Fields::Head
                };
                checks.push((target, fields));
            }
            Err(e) if !is_individual(&e) => return Err(e),
            Err(_) => {}
        }
        results.push(result);
    }
    if checks.is_empty() {
        return Ok(results);
    }
    if retry {
        std::thread::sleep(Duration::from_millis(300).saturating_sub(observed.elapsed()));
    }
    let latest = read(&checks, deadline)?;
    for ((result, (_, fields)), row) in results
        .iter_mut()
        .filter(|r| r.is_ok())
        .zip(checks)
        .zip(latest)
    {
        if let Ok((pr, _)) = result
            && let Err(e) = row.and_then(|v| update_state(pr, &v, matches!(fields, Fields::State)))
        {
            *result = Err(e);
        }
    }
    Ok(results)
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

fn is_individual(e: &Exit) -> bool {
    serde_json::from_str::<Value>(e.stderr_line()).is_ok_and(|v| {
        matches!(
            v["error"]["kind"].as_str(),
            Some("notFound" | "authorization" | "invalidResponse")
        )
    })
}

fn read(requests: &[(&Target, Fields)], deadline: Instant) -> Result<Vec<Result<Value>>> {
    match query_rows(requests, deadline) {
        Ok(rows) => Ok(rows),
        // gh が一部の PR のエラーで非ゼロ終了した場合、失敗した段階だけを個別に読み直す。
        Err(e) if is_individual(&e) && requests.len() > 1 => {
            let mut rows = Vec::new();
            for request in requests {
                match query_rows(std::slice::from_ref(request), deadline) {
                    Ok(row) => rows.extend(row),
                    Err(e) if is_individual(&e) => rows.push(Err(e)),
                    Err(e) => return Err(e),
                }
            }
            Ok(rows)
        }
        Err(e) if is_individual(&e) => Ok(vec![Err(e)]),
        Err(e) => Err(e),
    }
}

fn query_rows(requests: &[(&Target, Fields)], deadline: Instant) -> Result<Vec<Result<Value>>> {
    assert!((1..=WIDTH).contains(&requests.len()));
    let (owner, name) = requests[0]
        .0
        .repository
        .split_once('/')
        .expect("validated repository");
    let mut vars = json!({"owner":owner,"name":name});
    let mut args = String::from("$owner:String!,$name:String!");
    let mut fields = String::new();
    for (i, (target, selection)) in requests.iter().enumerate() {
        write!(args, ",$n{i}:Int!").expect("write to string");
        vars[format!("n{i}")] = Value::from(target.number.parse::<i32>().map_err(|_| invalid())?);
        write!(fields, "p{i}:pullRequest(number:$n{i}){{number headRefOid ")
            .expect("write to string");
        if matches!(selection, Fields::State | Fields::Full) {
            fields.push_str("mergeable mergeStateStatus ");
        }
        if matches!(selection, Fields::Full | Fields::Details) {
            fields.push_str(DETAILS);
            fields.push_str(
                &include_str!("../check_contexts.graphql")
                    .replace(", after: $cursor", "")
                    .replace("$number", &format!("$n{i}")),
            );
        }
        fields.push('}');
    }
    let doc = format!("query({args}){{repository(owner:$owner,name:$name){{{fields}}}}}");
    let data = query_with_deadline(&doc, &vars, deadline, "triage timed out")?;
    let mut repo = pagination::take_value_at(data, &["repository"])?;
    let object = repo.as_object_mut().ok_or_else(invalid)?;
    Ok(requests
        .iter()
        .enumerate()
        .map(|(i, (target, _))| {
            let row = object.shift_remove(&format!("p{i}")).ok_or_else(invalid)?;
            if row.is_null() {
                return Err(Exit::runtime(&RuntimeError::not_found(format!(
                    "pull request not found: {}#{}",
                    target.repository, target.number
                ))));
            }
            if row["number"].as_i64() != vars[format!("n{i}")].as_i64() {
                return Err(invalid());
            }
            Ok(row)
        })
        .collect())
}

const DETAILS: &str = r"
title url isDraft baseRefName reviewDecision autoMergeRequest { enabledAt } mergeQueueEntry { state position }
reviews(first: 100) { nodes { state author { login } commit { oid } submittedAt } pageInfo { hasNextPage endCursor } }
reviewThreads(first: 100) { nodes { isResolved } pageInfo { hasNextPage endCursor } }
";
