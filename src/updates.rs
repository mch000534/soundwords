//! Tells the user about new versions. It only reads which release is the latest, and leaves downloading and
//! installing it to them.

use std::fmt;
use std::process::Command;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, ensure};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::app::State;
use crate::language::t;
use crate::tray;

pub const WEBSITE: &str = env!("CARGO_PKG_REPOSITORY");

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u64; 3]);

impl Version {
    /// Reads `1.2.3`, or the tag `v1.2.3`. Anything else is not a version that everyone should get.
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
        let mut number = || {
            let part = parts.next()?;
            let digits = part.bytes().all(|byte| byte.is_ascii_digit());
            digits.then(|| part.parse().ok())?
        };
        let version = [number()?, number()?, number()?];
        parts.next().is_none().then_some(Self(version))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

/// What the last check found.
#[derive(Debug, Clone, Copy, Default)]
pub struct Found {
    checked: bool,
    newer: Option<Version>,
}

/// The same for the settings window.
#[derive(Clone, Serialize)]
pub struct Shown {
    checked: bool,
    version: Option<String>,
    /// Whether the user does not want to hear about this version.
    skipped: bool,
}

pub fn shown(state: &State) -> Shown {
    let found = *state.update.lock().unwrap();
    let version = found.newer.map(|version| version.to_string());
    Shown {
        checked: found.checked,
        skipped: version
            .as_ref()
            .is_some_and(|version| *version == state.settings().skipped_update),
        version,
    }
}

/// The new version to tell the user about.
pub fn news(state: &State) -> Option<String> {
    let shown = shown(state);
    shown.version.filter(|_| !shown.skipped)
}

fn tell(app: &AppHandle) {
    let _ = app.emit("update", shown(&app.state::<State>()));
    tray::sync(app);
}

/// Checks soon after the app has started and then daily, unless the user has turned that off.
pub fn watch(app: &AppHandle) {
    const DAY: Duration = Duration::from_secs(24 * 60 * 60);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // After logging in, the network takes a moment.
        tokio::time::sleep(Duration::from_secs(10)).await;
        let mut last: Option<SystemTime> = None;
        loop {
            // An error means that the clock has been set back.
            let due = last.is_none_or(|last| last.elapsed().is_ok_and(|elapsed| elapsed >= DAY));
            if due && app.state::<State>().settings().check_updates {
                match check(&app).await {
                    Ok(()) => last = Some(SystemTime::now()),
                    // Being offline is not worth a message. It tries again in an hour.
                    Err(error) => eprintln!("updates: {error:#}"),
                }
            }
            tokio::time::sleep(Duration::from_secs(60 * 60)).await;
        }
    });
}

pub async fn check(app: &AppHandle) -> Result<()> {
    let repository = WEBSITE.trim_start_matches("https://github.com/");
    let latest = latest(&format!(
        "https://api.github.com/repos/{repository}/releases/latest"
    ))
    .await
    .context(t("無法檢查新版本", "Could not check for a new version"))?;
    let current = Version::parse(env!("CARGO_PKG_VERSION"));
    *app.state::<State>().update.lock().unwrap() = Found {
        checked: true,
        newer: latest.filter(|latest| Some(*latest) > current),
    };
    tell(app);
    Ok(())
}

/// The latest release for everyone, or `None` if there is none.
async fn latest(url: &str) -> Result<Option<Version>> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
        #[serde(default)]
        draft: bool,
        #[serde(default)]
        prerelease: bool,
    }

    let response = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(20))
        // GitHub wants a name. The version or anything about the user is none of its business.
        .user_agent("SoundWords")
        .build()?
        .get(url)
        .send()
        .await
        .map_err(reqwest::Error::without_url)?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let release: Release = response.error_for_status()?.json().await?;
    Ok(Version::parse(&release.tag_name).filter(|_| !release.draft && !release.prerelease))
}

/// Stops telling the user about the version that was found.
pub fn skip(app: &AppHandle) -> Result<()> {
    let state = app.state::<State>();
    if let Some(version) = shown(&state).version {
        crate::app::change_settings(app, |settings| settings.skipped_update = version)?;
        tell(app);
    }
    Ok(())
}

/// Opens the page of the version that was found, where it can be downloaded.
pub fn open(app: &AppHandle) -> Result<()> {
    match shown(&app.state::<State>()).version {
        Some(version) => browse(&format!("{WEBSITE}/releases/tag/v{version}")),
        None => browse(&format!("{WEBSITE}/releases/latest")),
    }
}

pub fn browse(url: &str) -> Result<()> {
    let status = Command::new("open").arg(url).status();
    ensure!(
        status.is_ok_and(|status| status.success()),
        t("無法打開 GitHub 頁面", "Could not open the GitHub page")
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    #[test]
    fn versions_are_compared_by_number() {
        let version = |text| Version::parse(text).unwrap();
        assert!(version("v0.10.0") > version("0.9.0"));
        assert!(version("1.0.0") > version("0.99.99"));
        assert!(version("0.8.3") > version("0.8.2"));
        assert_eq!(version("v0.8.3"), version("0.8.3"));
        assert_eq!(version("v0.10.2").to_string(), "0.10.2");
        for text in ["", "v1", "1.2", "1.2.3.4", "1.2.3-beta", "1.+2.3", "1..3"] {
            assert_eq!(Version::parse(text), None, "{text}");
        }
        assert!(Version::parse(env!("CARGO_PKG_VERSION")).is_some());
        assert!(WEBSITE.starts_with("https://github.com/"));
    }

    /// Answers one request, and returns what `latest` made of it and what it had sent.
    async fn answer(status: &str, body: &str) -> (Result<Option<Version>>, String) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/latest", listener.local_addr().unwrap());
        let reply = format!(
            "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        let server = async {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = vec![0; 4096];
            let read = socket.read(&mut request).await.unwrap();
            socket.write_all(reply.as_bytes()).await.unwrap();
            String::from_utf8_lossy(&request[..read]).into_owned()
        };
        tokio::join!(latest(&url), server)
    }

    #[tokio::test]
    async fn only_finished_releases_count() {
        let (found, request) = answer("200 OK", r#"{"tag_name":"v9.8.7"}"#).await;
        assert_eq!(found.unwrap(), Version::parse("9.8.7"));
        assert!(!request.contains(env!("CARGO_PKG_VERSION")), "{request}");
        for body in [
            r#"{"tag_name":"v9.8.7","draft":true}"#,
            r#"{"tag_name":"v9.8.7","prerelease":true}"#,
            r#"{"tag_name":"nightly"}"#,
        ] {
            assert_eq!(answer("200 OK", body).await.0.unwrap(), None, "{body}");
        }
        assert_eq!(answer("404 Not Found", "{}").await.0.unwrap(), None);
        assert!(answer("403 Forbidden", "{}").await.0.is_err());
        assert!(answer("200 OK", "<html>").await.0.is_err());
    }
}
