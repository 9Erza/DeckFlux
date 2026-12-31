//! Looks for a newer release on GitHub.

use std::time::Duration;

use crate::ExecuteError;

pub const RELEASES: &str = "https://github.com/9Erza/DeckFlux/releases";
const LATEST: &str = "https://api.github.com/repos/9Erza/DeckFlux/releases/latest";

/// `v0.2.1` or `0.2.1` as numbers that compare in order.
fn parse(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.strip_prefix('v').unwrap_or(version).split('.');
    let mut next = || parts.next()?.parse().ok();
    Some([next()?, next()?, next()?])
}

/// The latest release, if it is newer than `current`.
pub fn newer_release(current: &str) -> Result<Option<String>, ExecuteError> {
    let agent: ureq::Agent =
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).build().into();
    let mut response = match agent.get(LATEST).header("user-agent", "DeckFlux").call() {
        Ok(response) => response,
        // Nothing has been released yet.
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let release: serde_json::Value = serde_json::from_str(&response.body_mut().read_to_string()?)?;
    let tag = release["tag_name"].as_str().unwrap_or_default();
    Ok((parse(tag) > parse(current)).then(|| tag.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_by_number() {
        assert!(parse("v0.10.0") > parse("0.9.3"));
        assert!(parse("v0.2.0") == parse("0.2.0"));
        assert!(parse("nightly") < parse("0.0.1"));
    }
}
