use std::{
    error::Error as StdError,
    io::{self, Read},
    time::{Duration, Instant},
};

use serde_json::Value;

pub const REPOSITORY_URL: &str = "https://github.com/7wdn/7paws";
pub const RELEASE_URL: &str = "https://github.com/7wdn/7paws/releases";
pub const TIMEOUT: Duration = Duration::from_secs(8);
const RELEASES_API: &str = "https://api.github.com/repos/7wdn/7paws/releases?per_page=100";
const MAX_RESPONSE: u64 = 512 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckError {
    Timeout,
    Network,
    Service,
    NoNativeRelease,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateStatus {
    pub latest: String,
    pub newer: bool,
}

fn version(raw: &str) -> Option<Vec<u64>> {
    if raw.len() > 64 {
        return None;
    }
    let raw = raw.trim().trim_start_matches(['v', 'V']);
    let base = raw.split(['-', '+']).next()?;
    let parts: Vec<_> = base
        .split('.')
        .map(str::parse::<u64>)
        .collect::<Result<_, _>>()
        .ok()?;
    (parts.len() >= 2 && parts.len() <= 4).then_some(parts)
}

fn newer(remote: &str, current: &str) -> Option<bool> {
    let a = version(remote)?;
    let b = version(current)?;
    for i in 0..a.len().max(b.len()) {
        let (a, b) = (
            a.get(i).copied().unwrap_or(0),
            b.get(i).copied().unwrap_or(0),
        );
        if a != b {
            return Some(a > b);
        }
    }
    Some(false)
}

fn latest_native(value: &Value) -> Result<String, CheckError> {
    let releases = value.as_array().ok_or(CheckError::Service)?;
    let latest = releases
        .iter()
        .filter_map(|release| {
            let tag = release.get("tag_name")?.as_str()?;
            let assets = release.get("assets")?.as_array()?;
            let has_native_asset = assets.iter().any(|asset| {
                asset
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|name| name.contains("-gpui") || name.contains("-native"))
            });
            has_native_asset.then_some(tag)
        })
        .filter(|tag| version(tag).is_some())
        .fold(None, |best: Option<&str>, tag| {
            if best.is_none_or(|best| newer(tag, best) == Some(true)) {
                Some(tag)
            } else {
                best
            }
        })
        .ok_or(CheckError::NoNativeRelease)?;
    Ok(format!("v{}", latest.trim().trim_start_matches(['v', 'V'])))
}

fn read_json(reader: impl Read) -> Result<Value, CheckError> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_RESPONSE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| {
            if e.kind() == io::ErrorKind::TimedOut {
                CheckError::Timeout
            } else {
                CheckError::Network
            }
        })?;
    if bytes.len() as u64 > MAX_RESPONSE {
        return Err(CheckError::Service);
    }
    serde_json::from_slice(&bytes).map_err(|_| CheckError::Service)
}

fn request(url: &str, remaining: Duration) -> Result<Value, CheckError> {
    let agent = ureq::AgentBuilder::new()
        .timeout(remaining)
        .timeout_connect(remaining)
        .user_agent(concat!("7paws/", env!("CARGO_PKG_VERSION")))
        .redirects(0)
        .try_proxy_from_env(true)
        .build();
    let response = agent
        .get(url)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|error| match error {
            ureq::Error::Status(407, _) => CheckError::Network,
            ureq::Error::Status(_, _) => CheckError::Service,
            ureq::Error::Transport(error) => {
                let mut source: Option<&(dyn StdError + 'static)> = Some(&error);
                while let Some(error) = source {
                    if error
                        .downcast_ref::<io::Error>()
                        .is_some_and(|e| e.kind() == io::ErrorKind::TimedOut)
                    {
                        return CheckError::Timeout;
                    }
                    source = error.source();
                }
                CheckError::Network
            }
        })?;
    if response
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok())
        .is_some_and(|n| n > MAX_RESPONSE)
    {
        return Err(CheckError::Service);
    }
    read_json(response.into_reader())
}

fn check_with(
    current: &str,
    timeout: Duration,
    fetch: impl FnOnce(Duration) -> Result<Value, CheckError>,
) -> Result<UpdateStatus, CheckError> {
    version(current).ok_or(CheckError::Service)?;
    let deadline = Instant::now() + timeout;
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(CheckError::Timeout);
    }
    let latest = latest_native(&fetch(remaining)?)?;
    Ok(UpdateStatus {
        newer: newer(&latest, current).ok_or(CheckError::Service)?,
        latest,
    })
}

pub fn check(current: &str) -> Result<UpdateStatus, CheckError> {
    check_with(current, TIMEOUT, |remaining| {
        request(RELEASES_API, remaining)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn versions_are_compared_numerically_and_invalid_tags_are_ignored() {
        assert_eq!(newer("v0.10.0", "0.9.9"), Some(true));
        assert_eq!(newer("v1.2", "1.2.0"), Some(false));
        assert_eq!(newer("V1.2.0-alpha", "1.2.0"), Some(false));
        for invalid in ["nightly", "v", "1.bad.3", "1"] {
            assert!(version(invalid).is_none());
        }
        assert_eq!(
            latest_native(&json!([
                {"tag_name":"v0.8.0","assets":[{"name":"7paws_0.8.0_x64-native.zip"}]},
                {"tag_name":"v0.10.0","assets":[{"name":"7paws_0.10.0_x64-setup.exe"}]},
                {"tag_name":"v0.9.0","assets":[{"name":"7paws_0.9.0_arm64-native.dmg"}]}
            ])),
            Ok("v0.9.0".into())
        );
        assert_eq!(
            latest_native(
                &json!([{"tag_name":"v0.10.0","assets":[{"name":"7paws_0.10.0_x64-setup.exe"}]}])
            ),
            Err(CheckError::NoNativeRelease)
        );
    }

    #[test]
    fn only_native_assets_can_be_offered_as_an_update() {
        let releases = json!([
            {"tag_name":"v0.7.0","assets":[{"name":"7paws_0.7.0_x64-native.zip"}]},
            {"tag_name":"v0.9.0","assets":[{"name":"7paws_0.9.0_x64-setup.exe"}]}
        ]);
        let status = check_with("0.6.0", TIMEOUT, |_| Ok(releases)).unwrap();
        assert_eq!(status.latest, "v0.7.0");
        assert!(status.newer);

        let status = check_with("0.7.0", TIMEOUT, |_| {
            Ok(json!([{"tag_name":"v0.7.0","assets":[{"name":"7paws_0.7.0_x64-native.zip"}]}]))
        })
        .unwrap();
        assert!(!status.newer);
    }

    #[test]
    fn gpui_installers_and_portable_bundles_are_selected_over_tauri_releases() {
        for asset in [
            "7paws_0.6.0_x64-gpui-setup.exe",
            "7paws_0.6.0_arm64-gpui-portable.zip",
        ] {
            let releases = json!([
                {"tag_name":"v0.5.0","assets":[{"name":"7paws_0.5.0_x64-native-setup.exe"}]},
                {"tag_name":"v0.6.0-gpui.1","assets":[{"name":asset}]},
                {"tag_name":"v0.9.0","assets":[{"name":"7paws_0.9.0_x64-setup.exe"}]}
            ]);
            let status = check_with("0.5.0", TIMEOUT, |_| Ok(releases)).unwrap();
            assert_eq!(status.latest, "v0.6.0-gpui.1");
            assert!(status.newer);
        }
    }

    #[test]
    fn expired_budget_stops_requests_and_errors_stay_specific() {
        assert_eq!(
            check_with("0.1.0", Duration::ZERO, |_| panic!("must not fetch")),
            Err(CheckError::Timeout)
        );
        for error in [
            CheckError::Network,
            CheckError::Service,
            CheckError::Timeout,
            CheckError::NoNativeRelease,
        ] {
            assert_eq!(check_with("0.1.0", TIMEOUT, |_| Err(error)), Err(error));
        }
        assert_eq!(read_json(&b"not JSON"[..]), Err(CheckError::Service));
        assert_eq!(
            read_json(io::repeat(b'x').take(MAX_RESPONSE + 1)),
            Err(CheckError::Service)
        );
    }
}
