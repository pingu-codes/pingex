//! A PR's checks: the list, the failing ones' logs, and re-running them.
//!
//! `gh pr checks --json` lists every check at the head with a link. A GitHub
//! Actions job links to `.../actions/runs/<run>/job/<job>`; checks from other
//! CI services have no run and job to address and are skipped.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::review::types::{CheckLog, PrCheck};

use super::run::{redact_gh_error, run_gh, run_gh_capped, Gh, READ_TIMEOUT, WRITE_TIMEOUT};

/// One log is plenty for an agent's prompt or the log view.
const MAX_LOG_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FailedJob {
    pub(crate) name: String,
    pub(crate) run_id: u64,
    pub(crate) job_id: u64,
}

/// `.../actions/runs/<run>/job/<job>` as `(run, job)`.
fn run_and_job(link: &str) -> Option<(u64, u64)> {
    let rest = link.split("/actions/runs/").nth(1)?;
    let mut parts = rest.split('/');
    let run = parts.next()?.parse().ok()?;
    (parts.next()? == "job").then_some(())?;
    let job = parts.next()?.split(['?', '#']).next()?.parse().ok()?;
    Some((run, job))
}

/// The failing GitHub Actions jobs in `gh pr checks --json name,bucket,link`.
pub(crate) fn parse_failed_jobs(json: &Value) -> Vec<FailedJob> {
    json.as_array()
        .into_iter()
        .flatten()
        .filter(|check| check.get("bucket").and_then(Value::as_str) == Some("fail"))
        .filter_map(|check| {
            let link = check.get("link").and_then(Value::as_str)?;
            let (run_id, job_id) = run_and_job(link)?;
            Some(FailedJob {
                name: check
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                run_id,
                job_id,
            })
        })
        .collect()
}

/// What `gh pr checks` prints for a PR with no checks at all.
const NO_CHECKS: &str = "no checks reported";

/// `gh pr checks <n> --json <fields>`.
fn checks_json(gh: &Gh<'_>, slug: &str, number: i64, fields: &str) -> Result<Value, String> {
    let number = number.to_string();
    let output = run_gh(
        gh,
        &["pr", "checks", &number, "--repo", slug, "--json", fields],
        READ_TIMEOUT,
    )?;
    // `gh pr checks` exits non-zero when a check is failing or pending, which
    // is exactly when it is asked; the JSON is still on stdout.
    match serde_json::from_str::<Value>(&output.stdout) {
        Ok(json) => Ok(json),
        Err(_) if output.stderr.to_lowercase().contains(NO_CHECKS) => Ok(Value::Array(vec![])),
        Err(_) if !output.ok => Err(redact_gh_error("Could not read the checks", &output)),
        Err(_) => Err("Could not parse the checks".to_string()),
    }
}

fn failed_jobs(gh: &Gh<'_>, slug: &str, number: i64) -> Result<Vec<FailedJob>, String> {
    checks_json(gh, slug, number, "name,bucket,link").map(|json| parse_failed_jobs(&json))
}

const CHECK_FIELDS: &str = "name,workflow,bucket,state,description,link,startedAt,completedAt";

/// `gh pr checks --json CHECK_FIELDS` as `PrCheck`s, in gh's order. gh
/// prints an empty string, or the zero time, for a field it has no value for.
pub(crate) fn parse_checks(json: &Value) -> Vec<PrCheck> {
    let text = |check: &Value, key: &str| {
        check
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty() && !value.starts_with("0001-01-01"))
            .map(str::to_string)
    };
    json.as_array()
        .into_iter()
        .flatten()
        .map(|check| PrCheck {
            name: text(check, "name").unwrap_or_default(),
            workflow: text(check, "workflow"),
            bucket: text(check, "bucket").unwrap_or_else(|| "pending".to_string()),
            state: text(check, "state").unwrap_or_default(),
            description: text(check, "description"),
            link: text(check, "link"),
            started_at: text(check, "startedAt"),
            completed_at: text(check, "completedAt"),
        })
        .collect()
}

/// Every check at PR `number`'s head.
pub(crate) fn pr_checks(gh: &Gh<'_>, slug: &str, number: i64) -> Result<Vec<PrCheck>, String> {
    checks_json(gh, slug, number, CHECK_FIELDS).map(|json| parse_checks(&json))
}

pub(crate) fn failed_check_logs(
    gh: &Gh<'_>,
    slug: &str,
    number: i64,
) -> Result<Vec<CheckLog>, String> {
    failed_jobs(gh, slug, number)?
        .into_iter()
        .map(|job| {
            let job_id = job.job_id.to_string();
            let output = run_gh_capped(
                gh,
                &[
                    "run",
                    "view",
                    "--job",
                    &job_id,
                    "--log-failed",
                    "--repo",
                    slug,
                ],
                READ_TIMEOUT,
                MAX_LOG_BYTES,
            )?;
            if !output.ok && !output.truncated {
                return Err(redact_gh_error("Could not read the check's log", &output));
            }
            Ok(CheckLog {
                name: job.name,
                log: output.stdout,
                truncated: output.truncated,
            })
        })
        .collect()
}

pub(crate) fn rerun_failed_checks(gh: &Gh<'_>, slug: &str, number: i64) -> Result<(), String> {
    let runs: BTreeSet<u64> = failed_jobs(gh, slug, number)?
        .into_iter()
        .map(|job| job.run_id)
        .collect();
    for run in runs {
        let run = run.to_string();
        let output = run_gh(
            gh,
            &["run", "rerun", &run, "--failed", "--repo", slug],
            WRITE_TIMEOUT,
        )?;
        if !output.ok {
            return Err(redact_gh_error("Could not re-run the checks", &output));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_failing_actions_jobs_are_addressable() {
        let checks = json!([
            {"name": "test", "bucket": "fail",
             "link": "https://github.com/o/r/actions/runs/11/job/22?pr=4"},
            {"name": "lint", "bucket": "pass",
             "link": "https://github.com/o/r/actions/runs/11/job/23"},
            {"name": "external", "bucket": "fail", "link": "https://ci.example.com/b/9"},
            {"name": "build", "bucket": "fail",
             "link": "https://github.com/o/r/actions/runs/12/job/30"}
        ]);
        let jobs = parse_failed_jobs(&checks);
        let found: Vec<(&str, u64, u64)> = jobs
            .iter()
            .map(|job| (job.name.as_str(), job.run_id, job.job_id))
            .collect();
        assert_eq!(found, [("test", 11, 22), ("build", 12, 30)]);
        assert!(parse_failed_jobs(&json!({"message": "x"})).is_empty());
    }

    #[test]
    fn parses_recorded_checks_and_drops_gh_s_empty_values() {
        // Shaped like `gh pr checks --json` output; names and URLs made up.
        let text = include_str!("../../../../tests/fixtures/github/pr_checks.json");
        let json: Value = serde_json::from_str(text).expect("fixture parses");
        let checks = parse_checks(&json);
        let buckets: Vec<&str> = checks.iter().map(|check| check.bucket.as_str()).collect();
        assert_eq!(buckets, ["pass", "fail", "pending", "skipping", "pass"]);

        let failing = &checks[1];
        assert_eq!(failing.name, "test (ubuntu-latest)");
        assert_eq!(failing.workflow.as_deref(), Some("CI"));
        assert_eq!(failing.state, "FAILURE");
        assert!(failing.started_at.is_some() && failing.completed_at.is_some());

        let running = &checks[2];
        assert_eq!(running.completed_at, None);

        // A commit status from another CI service: no workflow, no times.
        let external = &checks[4];
        assert_eq!(external.workflow, None);
        assert_eq!(external.started_at, None);
        assert_eq!(external.description.as_deref(), Some("Deployed to preview"));
        assert!(parse_checks(&json!({"message": "x"})).is_empty());
    }
}
