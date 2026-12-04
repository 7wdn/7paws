use std::{
    error::Error as StdError,
    io::{self, Read},
    time::{Duration, Instant},
};

use serde_json::Value;

pub const REPOSITORY_URL: &str = "https://github.com/7wdn/7paws";
pub const RELEASE_URL: &str = "https://github.com/7wdn/7paws/releases/latest";
pub const TIMEOUT: Duration = Duration::from_secs(8);
const SOURCES: [&str; 2] = [
    "https://data.jsdelivr.com/v1/packages/gh/7wdn/7paws",
    "https://api.github.com/repos/7wdn/7paws/releases/latest",
];
const MAX_RESPONSE: u64 = 512 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckError {
    Timeout,
    Network,
    Service,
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

fn latest(index: usize, value: &Value) -> Option<String> {
    let tag = if index == 0 {
        value
            .get("versions")?
            .as_array()?
            .iter()
            .filter_map(|entry| entry.get("version")?.as_str())
            .filter(|raw| version(raw).is_some())
            .fold(None, |best: Option<&str>, raw| {
                if best.is_none_or(|best| newer(raw, best) == Some(true)) {
                    Some(raw)
                } else {
                    best
                }
            })?
    } else {
        let tag = value.get("tag_name")?.as_str()?;
        version(tag)?;
        tag
    };
    Some(format!("v{}", tag.trim().trim_start_matches(['v', 'V'])))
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
    mut fetch: impl FnMut(&str, Duration) -> Result<Value, CheckError>,
) -> Result<UpdateStatus, CheckError> {
    version(current).ok_or(CheckError::Service)?;
    let deadline = Instant::now() + timeout;
    let mut failure = CheckError::Service;
    for (index, url) in SOURCES.into_iter().enumerate() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(CheckError::Timeout);
        }
        match fetch(url, remaining)
            .and_then(|value| latest(index, &value).ok_or(CheckError::Service))
        {
            Ok(latest) => {
                return Ok(UpdateStatus {
                    newer: newer(&latest, current).ok_or(CheckError::Service)?,
                    latest,
                });
            }
            Err(error) => failure = error,
        }
    }
    if Instant::now() >= deadline {
        Err(CheckError::Timeout)
    } else {
        Err(failure)
    }
}

pub fn check(current: &str) -> Result<UpdateStatus, CheckError> {
    check_with(current, TIMEOUT, request)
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
            latest(
                0,
                &json!({"versions":[{"version":"nightly"},{"version":"0.9.1"},{"version":"v0.10.0"}]})
            ),
            Some("v0.10.0".into())
        );
    }

    #[test]
    fn fallback_only_runs_when_the_mirror_does_not_supply_a_version() {
        let mut visited = Vec::new();
        let status = check_with("0.1.0", TIMEOUT, |url, _| {
            visited.push(url.to_owned());
            if url == SOURCES[0] {
                Err(CheckError::Network)
            } else {
                Ok(json!({"tag_name":"v0.6.0"}))
            }
        })
        .unwrap();
        assert!(status.newer);
        assert_eq!(visited, SOURCES);
        let mut count = 0;
        let status = check_with("0.6.0", TIMEOUT, |_, _| {
            count += 1;
            Ok(json!({"versions":[{"version":"v0.6.0"}]}))
        })
        .unwrap();
        assert!(!status.newer);
        assert_eq!(count, 1);
    }

    #[test]
    fn expired_budget_stops_requests_and_errors_stay_specific() {
        assert_eq!(
            check_with("0.1.0", Duration::ZERO, |_, _| panic!("must not fetch")),
            Err(CheckError::Timeout)
        );
        for error in [
            CheckError::Network,
            CheckError::Service,
            CheckError::Timeout,
        ] {
            assert_eq!(check_with("0.1.0", TIMEOUT, |_, _| Err(error)), Err(error));
        }
        assert_eq!(read_json(&b"not JSON"[..]), Err(CheckError::Service));
        assert_eq!(
            read_json(io::repeat(b'x').take(MAX_RESPONSE + 1)),
            Err(CheckError::Service)
        );
    }
}
