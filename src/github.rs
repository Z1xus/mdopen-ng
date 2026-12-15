use crate::paths::{LIMIT, encode, valid};
use keyring::Entry;
use serde::Deserialize;
use std::io::{self, ErrorKind};
use std::time::{Duration, Instant};
use ureq::Agent;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn client() -> Agent {
    Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .user_agent(concat!("mdopen-ng/", env!("CARGO_PKG_VERSION")))
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into()
}

fn credential() -> keyring::Result<Entry> {
    Entry::new("mdopen-ng", "github.com")
}

#[derive(Deserialize)]
struct Device {
    device_code: String,
    user_code: String,
    expires_in: u64,
    interval: u64,
}

#[derive(Deserialize)]
struct Grant {
    access_token: Option<String>,
    error: Option<String>,
}

pub fn login(id: Option<String>, browser: Option<&str>) -> Result<String> {
    let configured = std::env::var("MDOPEN_GITHUB_CLIENT_ID").ok();
    let client_id = [
        id.as_deref(),
        configured.as_deref(),
        option_env!("MDOPEN_GITHUB_CLIENT_ID"),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .find(|s| !s.is_empty())
    .unwrap_or("Iv23liyEBJFEa1MRmBfD");
    if !client_id
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-' || c == b'_')
    {
        return Err("invalid GitHub App client ID".into());
    }
    let store = credential()?;
    let agent = client();
    let device: Device = agent
        .post("https://github.com/login/device/code")
        .header("Accept", "application/json")
        .send_form([("client_id", client_id)])?
        .body_mut()
        .read_json()?;
    let until = Instant::now() + Duration::from_secs(device.expires_in);
    let mut wait = Duration::from_secs(device.interval.max(1));
    let url = "https://github.com/login/device";
    eprintln!("Open {url} and enter {}", device.user_code);
    if let Some(program) = browser {
        let _ = if program.is_empty() {
            open::that_detached(url)
        } else {
            open::with_detached(url, program)
        };
    }
    while Instant::now() + wait < until {
        std::thread::sleep(wait);
        let grant: Grant = agent
            .post("https://github.com/login/oauth/access_token")
            .header("Accept", "application/json")
            .send_form([
                ("client_id", client_id),
                ("device_code", device.device_code.as_str()),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ])?
            .body_mut()
            .read_json()?;
        if let Some(token) = grant.access_token {
            store.set_password(&token)?;
            eprintln!("Saved the GitHub login in your system credential store.");
            return Ok(token);
        }
        match grant.error.as_deref() {
            Some("authorization_pending") => continue,
            Some("slow_down") => wait += Duration::from_secs(5),
            Some("access_denied") => return Err("authorization declined".into()),
            Some("expired_token") => break,
            _ => {
                return Err(
                    "GitHub declined the login. Check the client ID and device flow settings"
                        .into(),
                );
            }
        }
    }
    Err("device code expired".into())
}

pub fn logout() -> Result<()> {
    match credential()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(err.into()),
    }
}

pub struct Repository {
    agent: Agent,
    name: String,
    reference: Option<String>,
    token: Option<String>,
}

impl Repository {
    pub fn new(
        name: String,
        reference: Option<String>,
        private: bool,
        browser: Option<&str>,
    ) -> Result<Self> {
        if !crate::paths::repository(&name) {
            return Err("expected OWNER/REPO".into());
        }
        if reference
            .as_deref()
            .is_some_and(|s| s.is_empty() || !valid(s) || s.starts_with('/'))
        {
            return Err("invalid Git ref".into());
        }
        let token = if private {
            Some(match credential()?.get_password() {
                Ok(token) => token,
                Err(keyring::Error::NoEntry) => login(None, browser)?,
                Err(error) => return Err(error.into()),
            })
        } else {
            None
        };
        Ok(Self {
            agent: client(),
            name,
            reference,
            token,
        })
    }

    pub fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        let path = encode(path);
        let repo = &self.name;
        let request = if let Some(token) = &self.token {
            let req = self
                .agent
                .get(format!(
                    "https://api.github.com/repos/{repo}/contents/{path}"
                ))
                .header("Accept", "application/vnd.github.raw+json")
                .header("Authorization", format!("Bearer {token}"));
            if let Some(reference) = &self.reference {
                req.query("ref", reference)
            } else {
                req
            }
        } else {
            let reference = encode(self.reference.as_deref().unwrap_or("HEAD"));
            self.agent.get(format!(
                "https://raw.githubusercontent.com/{repo}/{reference}/{path}"
            ))
        };
        let mut response = request.call().map_err(|error| match error {
            ureq::Error::StatusCode(401 | 403) => io::Error::new(
                ErrorKind::PermissionDenied,
                "GitHub denied access. Check app installation and sign in again",
            ),
            ureq::Error::StatusCode(404) if self.token.is_some() => io::Error::new(
                ErrorKind::NotFound,
                "repository, ref or file unavailable. Check access at https://github.com/apps/mdopen-ng/installations/new",
            ),
            ureq::Error::StatusCode(404) => {
                io::Error::new(ErrorKind::NotFound, "repository, ref or file unavailable")
            }
            _ => io::Error::other("GitHub download failed"),
        })?;
        if !response.status().is_success() {
            return Err(io::Error::other("unexpected GitHub response"));
        }
        response
            .body_mut()
            .with_config()
            .limit(LIMIT)
            .read_to_vec()
            .map_err(io::Error::other)
    }
}
