use serde::Serialize;
use std::time::Duration;

pub const GITHUB_API: &str = "https://api.github.com";
const REPO: &str = "isatimur/ai-usage-meter";
const USER_AGENT: &str = "ai-usage-meter";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Update {
    pub version: String,
    pub url: String,
}

#[derive(Debug)]
pub enum UpdateError {
    Transport(String),
    Http(u16),
    Shape,
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport(e) => write!(f, "GitHub unreachable: {e}"),
            Self::Http(c) => write!(f, "GitHub returned HTTP {c}"),
            Self::Shape => write!(f, "GitHub returned an unexpected answer"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Version(u32, u32, u32);

impl Version {
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
        let mut number = || {
            parts
                .next()
                .filter(|p| p.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|p| p.parse().ok())
        };
        let version = Self(number()?, number()?, number()?);
        parts.next().is_none().then_some(version)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

pub fn parse_latest(body: &str) -> Result<String, UpdateError> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|_| UpdateError::Shape)?;
    v["tag_name"]
        .as_str()
        .and_then(Version::parse)
        .map(|version| version.to_string())
        .ok_or(UpdateError::Shape)
}

pub fn update_for(current: &str, latest: &str) -> Option<Update> {
    let latest = Version::parse(latest)?;
    (latest > Version::parse(current)?).then(|| Update {
        version: latest.to_string(),
        url: format!("https://github.com/{REPO}/releases/tag/v{latest}"),
    })
}

pub fn fetch_latest_with(base: &str) -> Result<String, UpdateError> {
    let url = format!(
        "{}/repos/{REPO}/releases/latest",
        base.trim_end_matches('/')
    );
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(10)))
        .user_agent(USER_AGENT)
        .build()
        .into();
    let mut resp = agent
        .get(&url)
        .call()
        .map_err(|e| UpdateError::Transport(e.to_string()))?;
    let code = resp.status().as_u16();
    if !(200..=299).contains(&code) {
        return Err(UpdateError::Http(code));
    }
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| UpdateError::Transport(e.to_string()))?;
    parse_latest(&body)
}
