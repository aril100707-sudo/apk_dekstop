use crate::models::UpdateInfo;
use reqwest::Client;
use serde::Deserialize;
use std::time::Duration;

const REPO_OWNER: &str = "aril100707-sudo";
const REPO_NAME: &str = "apk_dekstop";

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: String,
}

pub fn parse_semver(raw: &str) -> (u64, u64, u64) {
    let cleaned = raw.trim().trim_start_matches(['v', 'V']);
    let main_part = cleaned.split(['-', '+']).next().unwrap_or(cleaned);
    let mut nums = main_part
        .split('.')
        .map(|p| p.trim().parse::<u64>().unwrap_or(0));
    (
        nums.next().unwrap_or(0),
        nums.next().unwrap_or(0),
        nums.next().unwrap_or(0),
    )
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    parse_semver(latest) > parse_semver(current)
}

pub async fn check_github_update() -> UpdateInfo {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let api_url = format!(
        "https://api.github.com/repos/{REPO_OWNER}/{REPO_NAME}/releases/latest"
    );
    let fallback_url = format!("https://github.com/{REPO_OWNER}/{REPO_NAME}/releases");

    let client = match Client::builder()
        .timeout(Duration::from_secs(6))
        .user_agent("YTBG-Player-UpdateCheck/0.1")
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return UpdateInfo {
                current_version: current,
                latest_version: String::new(),
                has_update: false,
                release_url: fallback_url,
                release_name: String::new(),
                release_notes: String::new(),
                published_at: String::new(),
                checked: false,
                error: Some(format!("HTTP client error: {e}")),
            };
        }
    };

    match client.get(&api_url).send().await {
        Ok(resp) => {
            if resp.status().as_u16() == 404 {
                // No published GitHub releases yet — completely normal before first v* tag
                return UpdateInfo {
                    current_version: current.clone(),
                    latest_version: current,
                    has_update: false,
                    release_url: fallback_url,
                    release_name: String::new(),
                    release_notes: String::new(),
                    published_at: String::new(),
                    checked: true,
                    error: None,
                };
            }
            if !resp.status().is_success() {
                return UpdateInfo {
                    current_version: current,
                    latest_version: String::new(),
                    has_update: false,
                    release_url: fallback_url,
                    release_name: String::new(),
                    release_notes: String::new(),
                    published_at: String::new(),
                    checked: false,
                    error: Some(format!("GitHub API HTTP {}", resp.status().as_u16())),
                };
            }
            match resp.json::<GithubRelease>().await {
                Ok(rel) => {
                    let has_update = is_newer_version(&current, &rel.tag_name);
                    let snippet = rel
                        .body
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .take(4)
                        .collect::<Vec<_>>()
                        .join(" · ");
                    UpdateInfo {
                        current_version: current,
                        latest_version: rel.tag_name.clone(),
                        has_update,
                        release_url: if rel.html_url.is_empty() {
                            fallback_url
                        } else {
                            rel.html_url
                        },
                        release_name: if rel.name.is_empty() {
                            rel.tag_name
                        } else {
                            rel.name
                        },
                        release_notes: snippet,
                        published_at: rel.published_at,
                        checked: true,
                        error: None,
                    }
                }
                Err(e) => UpdateInfo {
                    current_version: current,
                    latest_version: String::new(),
                    has_update: false,
                    release_url: fallback_url,
                    release_name: String::new(),
                    release_notes: String::new(),
                    published_at: String::new(),
                    checked: false,
                    error: Some(format!("Parse release error: {e}")),
                },
            }
        }
        Err(e) => UpdateInfo {
            current_version: current,
            latest_version: String::new(),
            has_update: false,
            release_url: fallback_url,
            release_name: String::new(),
            release_notes: String::new(),
            published_at: String::new(),
            checked: false,
            error: Some(format!("Tidak bisa cek update: {e}")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.0", "0.2.0"));
        assert!(is_newer_version("0.9.9", "v1.0.0"));
        assert!(!is_newer_version("0.1.0", "v0.1.0"));
        assert!(!is_newer_version("1.2.0", "v1.1.9"));
        assert!(!is_newer_version("0.2.0", "v0.2.0-beta.1"));
    }
}
