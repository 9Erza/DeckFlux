//! Looks for a newer release on GitHub.

use std::time::Duration;

use semver::Version;
use serde_json::Value;

use crate::ExecuteError;

pub const RELEASES: &str = "https://github.com/9Erza/DeckFlux/releases";
/// The list, not `latest`, which leaves pre-releases out.
const LIST: &str = "https://api.github.com/repos/9Erza/DeckFlux/releases?per_page=20";

fn parse(tag: &str) -> Option<Version> {
    Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()
}

/// The newest of `releases` that is newer than `current`. A pre-release is only
/// offered to someone who already runs one.
fn newest(releases: &Value, current: &str) -> Option<String> {
    let current = parse(current)?;
    releases
        .as_array()?
        .iter()
        .filter(|r| r["draft"] != true)
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?;
            let pre = r["prerelease"] == true;
            Some((parse(tag)?, pre, tag))
        })
        .filter(|(v, pre, _)| {
            *v > current && ((!pre && v.pre.is_empty()) || !current.pre.is_empty())
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, _, tag)| tag.to_string())
}

/// The latest release, if it is newer than `current`.
pub fn newer_release(current: &str) -> Result<Option<String>, ExecuteError> {
    let agent: ureq::Agent =
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).build().into();
    let mut response = agent.get(LIST).header("user-agent", "DeckFlux").call()?;
    let releases = serde_json::from_str(&response.body_mut().read_to_string()?)?;
    Ok(newest(&releases, current))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn offers_the_newest_release_that_fits() {
        let list = json!([
            { "tag_name": "v0.3.0-alpha.1" },
            { "tag_name": "v0.2.0" },
            { "tag_name": "v0.4.0", "prerelease": true },
            { "tag_name": "v0.10.0", "draft": true },
            { "tag_name": "nightly" },
        ]);
        assert_eq!(newest(&list, "0.2.0-alpha.1").as_deref(), Some("v0.4.0"));
        assert_eq!(newest(&list, "0.1.0").as_deref(), Some("v0.2.0"));
        assert_eq!(newest(&list, "0.2.0"), None);
        assert_eq!(newest(&list, "0.3.0-alpha.1").as_deref(), Some("v0.4.0"));
        assert_eq!(newest(&list, "0.4.0"), None);
    }
}
