use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{sync::mpsc, time::Duration};

pub const PROJECT: &str = "https://github.com/eldarsudden/openconnect-ez";
pub const RELEASES: &str = "https://github.com/eldarsudden/openconnect-ez/releases";
const API: &str = "https://api.github.com/repos/eldarsudden/openconnect-ez/releases/latest";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    state: String,
}

pub struct Available {
    pub version: String,
    pub release_url: String,
    pub notes: String,
    pub dmg_url: Option<String>,
    pub checksum_url: Option<String>,
}

#[derive(Default)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    Current,
    Available(Available),
    Error,
}

#[derive(Default)]
pub struct Checker {
    pub status: Status,
    pending: Option<mpsc::Receiver<Result<Option<Available>>>>,
}

impl Checker {
    pub fn start(&mut self, ctx: &eframe::egui::Context) {
        if self.pending.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::sync_channel(1);
        self.pending = Some(receiver);
        self.status = Status::Checking;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(check());
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self) {
        let Some(receiver) = &self.pending else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.status = Status::Error;
                self.pending = None;
                return;
            }
        };
        self.pending = None;
        self.status = match result {
            Ok(Some(update)) => Status::Available(update),
            Ok(None) => Status::Current,
            Err(_) => Status::Error,
        };
    }
}

pub fn check() -> Result<Option<Available>> {
    // One explicit metadata request, no credentials, downloads or retained pool.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .max_idle_connections(0)
        .timeout_global(Some(Duration::from_secs(8)))
        .build()
        .into();
    let json = agent
        .get(API)
        .header(
            "User-Agent",
            concat!("OpenConnect-EZ/", env!("CARGO_PKG_VERSION")),
        )
        .header("Accept", "application/vnd.github+json")
        .call()?
        .body_mut()
        .with_config()
        .limit(256 * 1024)
        .read_to_string()?;
    let arch = if cfg!(target_os = "macos") {
        match std::env::consts::ARCH {
            "aarch64" => Some("arm64"),
            "x86_64" => Some("x86_64"),
            _ => None,
        }
    } else {
        None
    };
    parse(&json, env!("CARGO_PKG_VERSION"), arch)
}

fn parse(json: &str, current: &str, arch: Option<&str>) -> Result<Option<Available>> {
    let release: Release = serde_json::from_str(json)?;
    ensure!(
        !release.draft && !release.prerelease,
        "Expected a stable published release"
    );
    let version = semver::Version::parse(
        release
            .tag_name
            .strip_prefix('v')
            .context("Invalid release tag")?,
    )?;
    ensure!(
        version.pre.is_empty() && version.build.is_empty(),
        "Expected a stable version"
    );
    let release_url = format!("{PROJECT}/releases/tag/{}", release.tag_name);
    ensure!(release.html_url == release_url, "Unexpected release URL");
    if version <= semver::Version::parse(current)? {
        return Ok(None);
    }
    let asset_url = |name: &str| {
        let expected = format!("{PROJECT}/releases/download/{}/{name}", release.tag_name);
        release
            .assets
            .iter()
            .find(|asset| {
                asset.name == name
                    && asset.state == "uploaded"
                    && asset.browser_download_url == expected
            })
            .map(|_| expected)
    };
    let dmg_url =
        arch.and_then(|arch| asset_url(&format!("OpenConnect-EZ-{version}-macOS-{arch}.dmg")));
    let checksum_url = arch
        .and_then(|arch| asset_url(&format!("OpenConnect-EZ-{version}-macOS-{arch}.dmg.sha256")));
    Ok(Some(Available {
        version: version.to_string(),
        release_url,
        notes: release
            .body
            .unwrap_or_default()
            .chars()
            .take(4000)
            .collect(),
        dmg_url: if checksum_url.is_some() {
            dmg_url
        } else {
            None
        },
        checksum_url,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> serde_json::Value {
        serde_json::json!({"tag_name":"v0.4.0", "html_url":format!("{PROJECT}/releases/tag/v0.4.0"),
        "draft":false, "prerelease":false, "body":"Release notes", "assets":[
            {"name":"OpenConnect-EZ-0.4.0-macOS-arm64.dmg", "state":"uploaded",
             "browser_download_url":format!("{PROJECT}/releases/download/v0.4.0/OpenConnect-EZ-0.4.0-macOS-arm64.dmg")},
            {"name":"OpenConnect-EZ-0.4.0-macOS-arm64.dmg.sha256", "state":"uploaded",
             "browser_download_url":format!("{PROJECT}/releases/download/v0.4.0/OpenConnect-EZ-0.4.0-macOS-arm64.dmg.sha256")}
        ]})
    }

    #[test]
    fn updates_compare_versions_and_select_only_the_matching_package() {
        let json = fixture().to_string();
        let update = parse(&json, "0.3.3", Some("arm64")).unwrap().unwrap();
        assert!(update.dmg_url.unwrap().ends_with("-arm64.dmg"));
        assert!(update.checksum_url.is_some());
        assert!(parse(&json, "0.4.0", Some("arm64")).unwrap().is_none());
        assert!(parse(&json, "0.10.0", Some("arm64")).unwrap().is_none());
        assert!(
            parse(&json, "0.3.3", Some("x86_64"))
                .unwrap()
                .unwrap()
                .dmg_url
                .is_none()
        );
    }

    #[test]
    fn updates_reject_untrusted_links_and_unpublished_releases() {
        for field in ["draft", "prerelease"] {
            let mut data = fixture();
            data[field] = true.into();
            assert!(parse(&data.to_string(), "0.3.3", Some("arm64")).is_err());
        }
        let mut data = fixture();
        data["html_url"] = "https://example.com".into();
        assert!(parse(&data.to_string(), "0.3.3", Some("arm64")).is_err());
        let mut data = fixture();
        data["assets"][0]["browser_download_url"] = "https://example.com/app.dmg".into();
        assert!(
            parse(&data.to_string(), "0.3.3", Some("arm64"))
                .unwrap()
                .unwrap()
                .dmg_url
                .is_none()
        );
    }
}
