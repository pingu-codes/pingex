//! Fetching pull requests: the `gh` field lists and the GraphQL query for
//! inline review threads.

use serde_json::Value;

use crate::review::types::{PrComment, PrDetail, PrSummary};

use super::parse::{parse_files, parse_pr_list, parse_pr_view, parse_review_threads};
use super::run::{gh_graphql, redact_gh_error, run_gh, Gh, GqlVar, READ_TIMEOUT};

/// How many open PRs the picker lists.
const PR_LIST_LIMIT: &str = "50";

const PR_LIST_FIELDS: &str =
    "number,title,author,state,isDraft,baseRefName,headRefName,updatedAt,url";
const PR_VIEW_FIELDS: &str = "number,title,author,state,isDraft,baseRefName,headRefName,\
    updatedAt,url,body,headRefOid,baseRefOid,commits,comments,reviews,statusCheckRollup,\
    headRepository,headRepositoryOwner,maintainerCanModify,reviewDecision,reviewRequests";

/// Paginated on `reviewThreads` (see `gh_graphql`); a thread's first 100
/// comments are plenty for display. `diffSide` lives on the thread: GitHub
/// refuses the whole query if a comment asks for it. The range and outdated
/// flag are thread-level too; `diffHunk` is per comment and is numbered
/// against the commit the comment was made on (`original*`), not the head.
const REVIEW_THREADS_QUERY: &str =
    "query($owner:String!,$repo:String!,$number:Int!,$endCursor:String){\
  repository(owner:$owner,name:$repo){\
    pullRequest(number:$number){\
      reviewThreads(first:100,after:$endCursor){pageInfo{hasNextPage endCursor} nodes{\
        id isResolved isOutdated diffSide startLine originalLine originalStartLine \
        comments(first:100){nodes{\
          databaseId body createdAt path line originalLine diffHunk \
          author{login} pullRequestReview{id}\
        }}\
      }}\
    }\
  }\
}";

pub(crate) fn list_open_prs(gh: &Gh<'_>) -> Result<Vec<PrSummary>, String> {
    let output = run_gh(
        gh,
        &[
            "pr",
            "list",
            "--state",
            "open",
            "--limit",
            PR_LIST_LIMIT,
            "--json",
            PR_LIST_FIELDS,
        ],
        READ_TIMEOUT,
    )?;
    if !output.ok {
        return Err(redact_gh_error("Could not list pull requests", &output));
    }
    let json: Value = serde_json::from_str(&output.stdout)
        .map_err(|_| "Could not parse the pull-request list".to_string())?;
    Ok(parse_pr_list(&json))
}

pub(crate) fn fetch_pr_detail(gh: &Gh<'_>, number: i64) -> Result<PrDetail, String> {
    let number_str = number.to_string();
    let view = run_gh(
        gh,
        &["pr", "view", &number_str, "--json", PR_VIEW_FIELDS],
        READ_TIMEOUT,
    )?;
    if !view.ok {
        return Err(redact_gh_error("Could not read the pull request", &view));
    }
    let view_json: Value = serde_json::from_str(&view.stdout)
        .map_err(|_| "Could not parse the pull request".to_string())?;
    let parsed = parse_pr_view(&view_json);

    let mut read_warnings = Vec::new();
    let files_output = run_gh(
        gh,
        &[
            "api",
            "--paginate",
            &format!("repos/{{owner}}/{{repo}}/pulls/{number}/files"),
        ],
        READ_TIMEOUT,
    );
    let (files, files_truncated) = match files_output {
        // `--paginate` concatenates JSON arrays; join them into one array.
        Ok(output) if output.ok => parse_files(&merge_paginated_arrays(&output.stdout)),
        Ok(output) => {
            read_warnings.push(files_warning(&redact_gh_error(
                "GitHub did not answer",
                &output,
            )));
            (Vec::new(), false)
        }
        Err(error) => {
            read_warnings.push(files_warning(&error));
            (Vec::new(), false)
        }
    };

    let mut comments = parsed.conversation;
    match fetch_review_threads(gh, number) {
        Ok(threads) => comments.extend(threads),
        Err(error) => {
            eprintln!("could not read review threads for PR #{number}: {error}");
            read_warnings.push(format!(
                "The review threads could not be read ({error}), so inline comments are missing."
            ));
        }
    }

    Ok(PrDetail {
        summary: parsed.summary,
        body: parsed.body,
        head_sha: parsed.head_sha,
        base_sha: parsed.base_sha,
        commits: parsed.commits,
        files,
        comments,
        reviews: parsed.reviews,
        checks: parsed.checks,
        files_truncated,
        review_decision: parsed.review_decision,
        review_requests: parsed.review_requests,
        // Counted in the clone by the desk.
        behind_by: None,
        read_warnings,
    })
}

fn files_warning(error: &str) -> String {
    format!("The changed files could not be read ({error}).")
}

/// Inline review threads, which the `pr view` JSON does not carry. A failure
/// leaves the PR without inline comments rather than failing the whole read;
/// the caller says so in `read_warnings`.
fn fetch_review_threads(gh: &Gh<'_>, number: i64) -> Result<Vec<PrComment>, String> {
    let (owner, name) = super::inbox::repo_slug(gh)?;
    let vars = [
        ("owner", GqlVar::Str(&owner)),
        ("repo", GqlVar::Str(&name)),
        ("number", GqlVar::Int(number)),
    ];
    // Up to 1,000 threads.
    let read = gh_graphql(gh, REVIEW_THREADS_QUERY, &vars, 10)?;
    Ok(read.pages.iter().flat_map(parse_review_threads).collect())
}

/// `gh api --paginate` emits one JSON array per page, concatenated. Flatten them
/// into a single array of file objects.
pub(crate) fn merge_paginated_arrays(stdout: &str) -> Value {
    let mut merged = Vec::new();
    for page in serde_json::Deserializer::from_str(stdout).into_iter::<Value>() {
        match page {
            Ok(Value::Array(items)) => merged.extend(items),
            Ok(_) => {}
            // Past a malformed page there is no telling where the next begins.
            Err(_) => break,
        }
    }
    Value::Array(merged)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bracket_inside_a_string_does_not_drop_a_page() {
        let stdout = "[{\"filename\":\"a\",\"patch\":\"+let x = [1\"}]\n[{\"filename\":\"b\"}]";
        let merged = merge_paginated_arrays(stdout);
        let names: Vec<&str> = merged
            .as_array()
            .unwrap()
            .iter()
            .map(|file| file["filename"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["a", "b"]);
    }

    #[test]
    fn merges_paginated_file_arrays() {
        let stdout = "[{\"filename\":\"a\"}]\n[{\"filename\":\"b\"}]";
        let merged = merge_paginated_arrays(stdout);
        let arr = merged.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["filename"], "a");
        assert_eq!(arr[1]["filename"], "b");
    }

    #[test]
    fn a_single_page_array_passes_through_unchanged() {
        let merged = merge_paginated_arrays("[{\"filename\":\"only\"}]");
        assert_eq!(merged.as_array().unwrap().len(), 1);
    }

    #[test]
    fn unparseable_pagination_output_yields_an_empty_array() {
        assert_eq!(
            merge_paginated_arrays("not json at all"),
            Value::Array(vec![])
        );
    }
}
