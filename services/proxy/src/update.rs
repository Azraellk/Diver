//! Looks for a newer version among the releases on GitHub.

use crate::Failure;
use diver_api::Update;
use semver::Version;
use serde::Deserialize;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
}

/// The newest release after the current version. While the current one is a
/// beta, that includes betas; after that, only finished versions count.
fn newer(current: &Version, releases: &[Release]) -> Option<Version> {
    releases
        .iter()
        .filter(|r| !r.draft)
        .filter_map(|r| Version::parse(r.tag_name.trim_start_matches('v')).ok())
        .filter(|v| v > current && (v.pre.is_empty() || !current.pre.is_empty()))
        .max()
}

pub async fn check(http: &reqwest::Client) -> Result<Update, Failure> {
    let base = std::env::var("DIVER_UPDATES").unwrap_or_else(|_| "https://api.github.com".into());
    let name = env!("CARGO_PKG_REPOSITORY").trim_start_matches("https://github.com/");
    let request = http.get(format!("{base}/repos/{name}/releases?per_page=10"));
    let reply = request.send().await.map_err(|_| Failure::Offline)?;
    if reply.status() == 404 {
        return Ok(Update::default());
    }
    let reply = reply.error_for_status().map_err(|_| Failure::Unexpected)?;
    let releases: Vec<Release> = reply.json().await.map_err(|_| Failure::Unexpected)?;
    let current = Version::parse(env!("CARGO_PKG_VERSION")).map_err(|_| Failure::Unexpected)?;
    let found = newer(&current, &releases);
    Ok(Update { version: found.map(|v| v.to_string()).unwrap_or_default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(current: &str, tags: &[&str]) -> Option<String> {
        let all: Vec<Release> = tags
            .iter()
            .map(|t| Release { tag_name: t.trim_end_matches('!').into(), draft: t.ends_with('!') })
            .collect();
        newer(&Version::parse(current).unwrap(), &all).map(|v| v.to_string())
    }

    #[test]
    fn finds_only_newer_versions() {
        assert_eq!(found("0.1.0-beta.1", &["v0.1.0-beta.1", "nonsense"]), None);
        assert_eq!(found("0.1.0-beta.2", &["v0.1.0-beta.10", "v0.1.0-beta.9"]).as_deref(), Some("0.1.0-beta.10"));
        assert_eq!(found("0.1.0-beta.2", &["v0.1.0"]).as_deref(), Some("0.1.0"));
        assert_eq!(found("0.1.0", &["v0.2.0-beta.1", "v0.3.0!", "v0.0.9"]), None);
    }
}
