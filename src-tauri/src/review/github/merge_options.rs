//! Which merge methods a repository allows, and the one GitHub offers the
//! viewer first.
//!
//! The answer only changes when someone edits the repository's settings, so
//! it is cached per repository and account; like every backend cache, it
//! expires.

use std::sync::LazyLock;
use std::time::Duration;

use serde_json::Value;

use crate::review::types::{MergeMethod, MergeOptions};
use crate::util::host::Host;
use crate::util::ttl_cache::TtlCache;

use super::run::{gh_graphql, Gh, GqlVar};

const MERGE_OPTIONS_QUERY: &str = "query($owner:String!,$repo:String!){\
  repository(owner:$owner,name:$repo){\
    mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed viewerDefaultMergeMethod\
  }\
}";

/// By Host, `owner/name` and the account asking: the default is per viewer.
static MERGE_OPTIONS: LazyLock<TtlCache<(Host, String, String), MergeOptions>> =
    LazyLock::new(|| TtlCache::new(Duration::from_secs(10 * 60), 256));

fn method(name: &str) -> Option<MergeMethod> {
    match name {
        "MERGE" => Some(MergeMethod::Merge),
        "SQUASH" => Some(MergeMethod::Squash),
        "REBASE" => Some(MergeMethod::Rebase),
        _ => None,
    }
}

/// The GraphQL answer as `MergeOptions`. A default the repository no longer
/// allows falls to the first method it does.
pub(crate) fn parse_merge_options(json: &Value) -> Result<MergeOptions, String> {
    let repo = json
        .pointer("/data/repository")
        .filter(|repo| repo.is_object())
        .ok_or_else(|| "That repository could not be found".to_string())?;
    let flag = |key: &str| repo.get(key).and_then(Value::as_bool).unwrap_or(false);
    let mut options = MergeOptions {
        merge_commit: flag("mergeCommitAllowed"),
        squash: flag("squashMergeAllowed"),
        rebase: flag("rebaseMergeAllowed"),
        default_method: MergeMethod::Merge,
    };
    let allowed = |method: MergeMethod| match method {
        MergeMethod::Merge => options.merge_commit,
        MergeMethod::Squash => options.squash,
        MergeMethod::Rebase => options.rebase,
    };
    let preferred = repo
        .get("viewerDefaultMergeMethod")
        .and_then(Value::as_str)
        .and_then(method)
        .filter(|preferred| allowed(*preferred));
    options.default_method = preferred
        .or_else(|| {
            [MergeMethod::Merge, MergeMethod::Squash, MergeMethod::Rebase]
                .into_iter()
                .find(|candidate| allowed(*candidate))
        })
        .unwrap_or_default();
    Ok(options)
}

pub(crate) fn merge_options(gh: &Gh<'_>) -> Result<MergeOptions, String> {
    let (owner, name) = super::inbox::repo_slug(gh)?;
    let key = (
        gh.host.clone(),
        format!("{owner}/{name}"),
        gh.login.to_string(),
    );
    MERGE_OPTIONS.get_or_try(key, || {
        let vars = [("owner", GqlVar::Str(&owner)), ("repo", GqlVar::Str(&name))];
        let read = gh_graphql(gh, MERGE_OPTIONS_QUERY, &vars, 1)?;
        let page = read
            .pages
            .first()
            .ok_or_else(|| "GitHub did not answer the query".to_string())?;
        parse_merge_options(page)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_recorded_merge_options() {
        // Shaped like the answer to MERGE_OPTIONS_QUERY; a squash-and-rebase repository.
        let text = include_str!("../../../../tests/fixtures/github/merge_options.json");
        let json: Value = serde_json::from_str(text).expect("fixture parses");
        assert_eq!(
            parse_merge_options(&json).unwrap(),
            MergeOptions {
                merge_commit: false,
                squash: true,
                rebase: true,
                default_method: MergeMethod::Squash,
            }
        );
    }

    #[test]
    fn a_default_the_repository_no_longer_allows_falls_to_one_it_does() {
        let json = json!({"data": {"repository": {
            "mergeCommitAllowed": false, "squashMergeAllowed": false,
            "rebaseMergeAllowed": true, "viewerDefaultMergeMethod": "MERGE"
        }}});
        let options = parse_merge_options(&json).unwrap();
        assert_eq!(options.default_method, MergeMethod::Rebase);
        assert!(parse_merge_options(&json!({"data": {"repository": null}})).is_err());
    }
}
