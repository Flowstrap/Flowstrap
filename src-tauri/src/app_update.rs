//! Only the native release resolver chooses the executable, size and digest.
//! Both the launcher and the NSIS wizard use this exact download path.
mod daily;
mod download;
#[cfg(test)]
mod test_server;
use reqwest::blocking::Client;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const RELEASES_API_URL: &str =
    "https://api.github.com/repos/Flowstrap/Flowstrap/releases?per_page=20";
const STABLE_API_URL: &str = "https://api.github.com/repos/Flowstrap/Flowstrap/releases/latest";
const RELEASE_FEED: &str = "https://github.com/Flowstrap/Flowstrap/releases.atom";
const ASSET_BASE: &str = "https://github.com/Flowstrap/Flowstrap/releases/download";
const FLOWSTRAP_CDN_ENDPOINT: &str = "https://dl.flowstrap.app/api/proxy";
const MAX_INSTALLER_BYTES: u64 = 512 * 1024 * 1024;

pub(crate) fn flowstrap_cdn_url(target: &str) -> String {
    let mut url =
        reqwest::Url::parse(FLOWSTRAP_CDN_ENDPOINT).expect("valid Flowstrap CDN endpoint");
    url.query_pairs_mut().append_pair("url", target);
    url.into()
}

fn send_cdn_first(
    client: &Client,
    method: reqwest::Method,
    url: &str,
    accept: Option<&str>,
    accept_not_found: bool,
) -> Result<reqwest::blocking::Response, reqwest::Error> {
    let send = |target: &str| {
        let mut req = client.request(method.clone(), target);
        if let Some(value) = accept {
            req = req.header("Accept", value);
        }
        req.send()
    };
    let cdn = flowstrap_cdn_url(url);
    if let Ok(response) = send(&cdn) {
        if response.status().is_success()
            || (accept_not_found && response.status() == reqwest::StatusCode::NOT_FOUND)
        {
            return Ok(response);
        }
    }
    send(url)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Channel {
    Daily,
    Alpha,
    Stable,
}

impl Default for Channel {
    fn default() -> Self {
        if env!("CARGO_PKG_VERSION_PRE").is_empty() {
            Self::Stable
        } else {
            Self::Alpha
        }
    }
}
impl Channel {
    pub fn for_version(version: &Version) -> Self {
        if daily::build(version).is_some() {
            Self::Daily
        } else if version.pre.is_empty() {
            Self::Stable
        } else {
            Self::Alpha
        }
    }

    pub fn from_config(config: &serde_json::Value) -> Result<Self, String> {
        serde_json::from_value(config["appUpdateChannel"].clone())
            .map_err(|_| "启动器更新频道无效".into())
    }
}

#[derive(Default)]
pub(crate) struct Updates {
    pub channel: Channel,
    pub generation: u64,
    pub pending: Option<(UpdateInfo, VerifiedInstaller)>,
}
impl Updates {
    pub fn ensure_current(&self, generation: u64) -> Result<(), String> {
        if self.generation == generation {
            Ok(())
        } else {
            Err("更新频道已更改".into())
        }
    }

    pub fn select(&mut self, channel: Channel) {
        if self.channel != channel {
            self.channel = channel;
            self.generation += 1;
            self.pending = None;
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub channel: Channel,
    pub published: bool,
    current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub installer: Option<InstallerAsset>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallerAsset {
    name: String,
    size: u64,
    #[serde(skip)]
    url: String,
    #[serde(skip)]
    sha256: [u8; 32],
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    digest: Option<String>,
}

fn http_client(current_version: &str, timeout: Duration) -> Result<Client, String> {
    Client::builder()
        .user_agent(format!("Flowstrap/{current_version}"))
        .https_only(true)
        .timeout(timeout)
        .redirect(github_redirects())
        .build()
        .map_err(|e| format!("初始化网络客户端失败：{e}"))
}

fn github_redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 || !is_allowed_github_url(attempt.url().as_str()) {
            attempt.error("更新地址重定向异常")
        } else {
            attempt.follow()
        }
    })
}

fn is_allowed_github_url(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    parsed.scheme() == "https"
        && parsed.port().is_none()
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && matches!(
            parsed.host_str(),
            Some(
                "github.com"
                    | "api.github.com"
                    | "objects.githubusercontent.com"
                    | "release-assets.githubusercontent.com"
            )
        )
}

fn parse_version(raw: &str) -> Option<Version> {
    Version::parse(raw.strip_prefix(['v', 'V']).unwrap_or(raw)).ok()
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    parse_version(latest)
        .zip(parse_version(current))
        .is_some_and(|(new, old)| match new.cmp_precedence(&old) {
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Less => false,
            // Only a Daily stamp participates in ordering. The NSIS handoff
            // uses this same check against the registered installed version.
            std::cmp::Ordering::Equal => daily::build(&new) > daily::build(&old),
        })
}

fn pick_latest_release(releases: &[GithubRelease], channel: Channel) -> Option<&GithubRelease> {
    releases
        .iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let v = parse_version(&r.tag_name)?;
            if daily::build(&v).is_some() {
                return None;
            }
            let allowed = match channel {
                Channel::Stable => !r.prerelease && v.pre.is_empty(),
                Channel::Alpha => {
                    v.pre.split('.').next() == Some("alpha")
                        || (v.major == 0 && v.pre.is_empty() && r.prerelease)
                }
                Channel::Daily => false,
            };
            allowed.then_some((v, r))
        })
        .max_by(|a, b| a.0.cmp_precedence(&b.0))
        .map(|(_, r)| r)
}

fn checksum(text: &str, name: &str) -> Option<String> {
    let mut matching = text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| {
            let (hash, file) = line.split_once("  ")?;
            (file == name).then_some(hash)
        });
    let hash = matching.next()?;
    matching.next().is_none().then(|| hash.to_owned())
}

fn installer_name(tag: &str) -> Result<String, String> {
    let version = parse_version(tag).ok_or("版本号无效")?;
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "x86" => "x86",
        "aarch64" => "arm64",
        _ => return Err("不支持当前处理器架构".into()),
    };
    Ok(format!("Flowstrap_{version}_{arch}-setup.exe"))
}

fn pick_installer_asset(
    release: &GithubRelease,
    fetch_sums: impl FnOnce(&str) -> Result<String, String>,
) -> Result<Option<InstallerAsset>, String> {
    let tag = &release.tag_name;
    let name = installer_name(tag)?;
    let find = |name: &str| {
        release.assets.iter().find(|a| {
            a.name == name && a.browser_download_url == format!("{ASSET_BASE}/{tag}/{name}")
        })
    };
    // Release Please publishes the tag before the Windows build has finished.
    let Some(asset) = find(&name) else {
        return Ok(None);
    };
    if !(1024..=MAX_INSTALLER_BYTES).contains(&asset.size) {
        return Err("安装包大小异常".into());
    }
    let hash = if let Some(digest) = &asset.digest {
        digest
            .strip_prefix("sha256:")
            .ok_or("不支持的安装包摘要")?
            .to_owned()
    } else {
        let Some(sums) = find("SHA256SUMS.txt") else {
            return Ok(None);
        };
        checksum(&fetch_sums(&sums.browser_download_url)?, &name).ok_or("校验清单与安装包不符")?
    };
    let sha256 = parse_digest(&hash)?;
    Ok(Some(InstallerAsset {
        name,
        size: asset.size,
        url: asset.browser_download_url.clone(),
        sha256,
    }))
}

fn parse_digest(hash: &str) -> Result<[u8; 32], String> {
    if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("安装包 SHA-256 格式无效".into());
    }
    let mut sha256 = [0; 32];
    for (i, byte) in sha256.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hash[i * 2..i * 2 + 2], 16)
            .map_err(|_| "安装包 SHA-256 格式无效")?;
    }
    Ok(sha256)
}

fn stable_release(client: &Client) -> Result<Vec<GithubRelease>, String> {
    let response = send_cdn_first(
        client,
        reqwest::Method::GET,
        STABLE_API_URL,
        Some("application/vnd.github+json"),
        true,
    )
    .map_err(|e| e.without_url().to_string())?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(vec![]);
    }
    let release = response
        .error_for_status()
        .and_then(|r| r.json::<GithubRelease>())
        .map_err(|e| format!("检查正式版失败：{}", e.without_url()))?;
    Ok(vec![release])
}

fn release_list(client: &Client) -> Result<Vec<GithubRelease>, String> {
    send_cdn_first(
        client,
        reqwest::Method::GET,
        RELEASES_API_URL,
        Some("application/vnd.github+json"),
        false,
    )
    .and_then(|r| r.error_for_status())
    .and_then(|r| r.json())
    .map_err(|e| format!("检查 GitHub 版本失败：{}", e.without_url()))
}

fn feed_tags(feed: &str) -> Vec<GithubRelease> {
    // Match only GitHub's own entry links, not text in escaped release notes.
    let links = regex::Regex::new(r#"(?m)^[ \t]*<link rel="alternate" type="text/html" href="https://github\.com/Flowstrap/Flowstrap/releases/tag/([vV]?[0-9][0-9A-Za-z.+-]{0,79})"\s*/>"#).unwrap();
    links
        .captures_iter(feed)
        .filter_map(|c| {
            if parse_version(&c[1])?.pre.is_empty() {
                return None;
            }
            Some(GithubRelease {
                tag_name: c[1].to_owned(),
                draft: false,
                prerelease: true,
                assets: vec![],
            })
        })
        .collect()
}

// Shared networks can exhaust the public REST quota. The GitHub release feed
// doesn't mark prereleases, so never use it for stable-only channels. Rebuild
// URLs locally and still require GitHub's own size and checksum, not a mirror's.
fn feed_fallback(client: &Client, current: &str) -> Result<Vec<GithubRelease>, String> {
    let mut text = String::new();
    send_cdn_first(client, reqwest::Method::GET, RELEASE_FEED, None, false)
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.without_url().to_string())?
        .take(2 * 1024 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(crate::io_error)?;
    if text.len() > 2 * 1024 * 1024 {
        return Err("版本列表过大".into());
    }
    // The feed does not expose GitHub's prerelease flag. Only an explicit
    // Alpha tag is safe to classify when the REST quota is exhausted.
    let candidates = feed_tags(&text);
    let Some(candidate) = pick_latest_release(&candidates, Channel::Alpha) else {
        return Ok(vec![]);
    };
    let tag = &candidate.tag_name;
    let mut release = GithubRelease {
        tag_name: tag.clone(),
        draft: false,
        prerelease: true,
        assets: Vec::new(),
    };
    if is_newer(tag, current) {
        let name = installer_name(tag)?;
        let url = format!("{ASSET_BASE}/{tag}/{name}");
        let response = send_cdn_first(client, reqwest::Method::HEAD, &url, None, true)
            .map_err(|e| e.without_url().to_string())?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(vec![release]);
        }
        let response = response
            .error_for_status()
            .map_err(|e| e.without_url().to_string())?;
        let size = response
            .headers()
            .get("Content-Length")
            .and_then(|v| v.to_str().ok()?.parse().ok())
            .ok_or("无法确认安装包大小")?;
        release.assets.push(GithubAsset {
            name,
            browser_download_url: url,
            size,
            digest: None,
        });
        release.assets.push(GithubAsset {
            name: "SHA256SUMS.txt".into(),
            browser_download_url: format!("{ASSET_BASE}/{tag}/SHA256SUMS.txt"),
            size: 0,
            digest: None,
        });
    }
    Ok(vec![release])
}

// The standalone setup has no launcher config. Stay on its own track.
pub fn check_latest(current_version: &str) -> Result<UpdateInfo, String> {
    let version = parse_version(current_version).ok_or("当前版本无效")?;
    check_channel(current_version, Channel::for_version(&version))
}

pub(crate) fn check_channel(current_version: &str, channel: Channel) -> Result<UpdateInfo, String> {
    let client = http_client(current_version, Duration::from_secs(15))?;
    let releases = match channel {
        Channel::Daily => return daily::check(&client, current_version),
        Channel::Stable => stable_release(&client)?,
        Channel::Alpha => release_list(&client)
            .or_else(|error| feed_fallback(&client, current_version).map_err(|_| error))?,
    };
    let release = pick_latest_release(&releases, channel);
    let latest_version = release
        .map(|r| r.tag_name.trim_start_matches(['v', 'V']))
        .unwrap_or(current_version);
    let update_available = is_newer(latest_version, current_version);
    let installer = if let Some(r) = release.filter(|_| update_available) {
        pick_installer_asset(r, |url| {
            let mut text = String::new();
            send_cdn_first(&client, reqwest::Method::GET, url, None, false)
                .and_then(|r| r.error_for_status())
                .map_err(|e| format!("下载校验清单失败：{}", e.without_url()))?
                .take(65537)
                .read_to_string(&mut text)
                .map_err(crate::io_error)?;
            if text.len() > 65536 {
                return Err("校验清单过大".into());
            }
            Ok(text)
        })?
    } else {
        None
    };
    Ok(UpdateInfo {
        channel,
        published: release.is_some(),
        current_version: current_version.into(),
        latest_version: latest_version.into(),
        update_available,
        installer,
    })
}

/// The read handle denies writes and deletion on Windows until CreateProcess.
/// No path or hash is ever taken from an IPC argument or a previous session.
pub struct VerifiedInstaller {
    path: PathBuf,
    _file: File,
}

impl InstallerAsset {
    fn verify(&self, path: &Path) -> Result<VerifiedInstaller, String> {
        crate::guard_path(path)?;
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1); // FILE_SHARE_READ
        }
        let mut file = options.open(path).map_err(crate::io_error)?;
        self.check_contents(&mut file)?;
        Ok(VerifiedInstaller {
            path: path.into(),
            _file: file,
        })
    }

    fn check_contents(&self, file: &mut File) -> Result<(), String> {
        let mut header = [0; 2];
        file.read_exact(&mut header).map_err(crate::io_error)?;
        if header != *b"MZ" || file.metadata().map_err(crate::io_error)?.len() != self.size {
            return Err("安装包格式或大小不符".into());
        }
        let mut hash = Sha256::new();
        hash.update(header);
        let mut buf = vec![0; 256 * 1024];
        loop {
            let n = file.read(&mut buf).map_err(crate::io_error)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        if hash.finalize().as_slice() != self.sha256 {
            return Err("安装包 SHA-256 校验失败，已停止更新".into());
        }
        Ok(())
    }
}

impl UpdateInfo {
    pub fn download(
        &self,
        data: &Path,
        mut progress: impl FnMut(u8) -> Result<(), String>,
    ) -> Result<VerifiedInstaller, String> {
        let asset = self.installer.as_ref().ok_or("安装包尚未发布")?;
        let dir = data.join("updates");
        let dest = dir.join("Flowstrap-setup.exe");
        crate::guard_path(&dest)?;
        progress(0)?;
        fs::create_dir_all(&dir).map_err(crate::io_error)?;
        let (tmp, installer) = if self.channel == Channel::Daily {
            daily::download(asset, &self.current_version, &dir, &mut progress)?
        } else {
            // The release digest covers the EXE directly. Daily's digest
            // covers the whole archive and must never validate an EXE cache.
            if let Ok(verified) = asset.verify(&dest) {
                return Ok(verified);
            }
            (
                tauri::async_runtime::block_on(download::fetch(
                    asset,
                    &self.current_version,
                    &dir,
                    &mut progress,
                ))?,
                asset.clone(),
            )
        };
        progress(100)?;
        tmp.as_file().sync_all().map_err(crate::io_error)?;
        drop(
            tmp.persist(&dest)
                .map_err(|e| format!("保存安装包失败：{e}"))?,
        );
        installer.verify(&dest)
    }
}

impl VerifiedInstaller {
    pub fn command(&self) -> Result<Command, String> {
        crate::guard_path(&self.path)?;
        Ok(Command::new(&self.path))
    }

    pub fn launch_update(&self, restart: bool) -> Result<(), String> {
        let mut cmd = self.command()?;
        cmd.args(["/S", "/UPDATE"]);
        if restart {
            cmd.arg("/R");
        }
        cmd.spawn().map_err(|e| format!("无法启动更新程序：{e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_release(tag: &str, prerelease: bool, draft: bool) -> GithubRelease {
        GithubRelease {
            tag_name: tag.into(),
            draft,
            prerelease,
            assets: vec![],
        }
    }

    #[test]
    fn semver_comparison_handles_tags_and_prereleases() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(is_newer("0.1.1", "0.1.0"));
        assert!(is_newer("0.1.1-alpha.1", "0.1.0"));
        assert!(is_newer("0.1.1-alpha.10", "0.1.1-alpha.2"));
        assert!(is_newer("0.2.0", "0.2.0-rc.1"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0-beta.1", "0.1.0"));
        assert!(!is_newer("0.1.1-alpha.2", "0.1.1-alpha.10"));
        assert!(!is_newer("0.0.9", "0.1.0"));
    }

    #[test]
    fn daily_builds_are_ordered_without_downgrading_releases() {
        let first = "0.1.6-alpha+daily.98.1.2026-12-21";
        let rerun = "0.1.6-alpha+daily.98.2.2026-12-21";
        let next = "0.1.6-alpha+daily.100.1.2026-12-21";
        for (new, old) in [
            (first, "0.1.6-alpha"),
            (first, "0.1.6-alpha+2026-12-21"),
            (rerun, first),
            (next, rerun),
            ("0.1.6", next),
            ("0.1.7-alpha", next),
        ] {
            assert!(is_newer(new, old));
            assert!(!is_newer(old, new));
            assert!(!is_newer(new, new));
        }
        assert!(!is_newer("0.1.6-alpha+123", "0.1.6-alpha"));
        for (raw, expected) in [
            (next, Channel::Daily),
            ("0.1.6-alpha", Channel::Alpha),
            ("1.0.0", Channel::Stable),
        ] {
            assert_eq!(
                Channel::for_version(&Version::parse(raw).unwrap()),
                expected
            );
        }
    }

    #[test]
    fn channel_settings_are_validated_independently_of_roblox() {
        use serde_json::json;
        let old = crate::normalize_config(json!({"deployment":{"channel":"LIVE"}})).unwrap();
        assert_eq!(Channel::from_config(&old).unwrap(), Channel::default());
        for name in ["daily", "alpha", "stable"] {
            let config = crate::normalize_config(json!({"appUpdateChannel": name})).unwrap();
            assert_eq!(config["deployment"]["channel"], "LIVE");
            assert_eq!(config["appUpdateChannel"], name);
        }
        for invalid in [json!("beta"), json!("LIVE"), json!(true), json!(null)] {
            assert!(crate::normalize_config(json!({"appUpdateChannel":invalid})).is_err());
        }
    }

    #[test]
    fn channels_are_explicit_and_never_silently_fall_back() {
        let releases = vec![
            sample_release("v0.1.1-alpha.1", true, false),
            sample_release("v0.1.1-alpha.2", true, false),
            sample_release("v0.2.0-alpha.1", true, true),
        ];
        let picked = pick_latest_release(&releases, Channel::Alpha).unwrap();
        assert_eq!(picked.tag_name, "v0.1.1-alpha.2");

        let stable_releases = vec![
            sample_release("v1.0.0", false, false),
            sample_release("v1.1.0-alpha.1", true, false),
        ];
        let picked_stable = pick_latest_release(&stable_releases, Channel::Stable).unwrap();
        assert_eq!(picked_stable.tag_name, "v1.0.0");
        assert!(pick_latest_release(&releases, Channel::Stable).is_none());
        assert!(pick_latest_release(&stable_releases, Channel::Daily).is_none());
        assert_eq!(
            pick_latest_release(&stable_releases, Channel::Alpha)
                .unwrap()
                .tag_name,
            "v1.1.0-alpha.1"
        );
        let stable = [
            sample_release("v1.1.1", false, false),
            sample_release("v1.1.2-beta", true, false),
            sample_release("v2.0.0-alpha+daily.1.1.2026-12-21", true, false),
        ];
        assert!(pick_latest_release(&stable, Channel::Alpha).is_none());
    }

    #[test]
    fn github_feed_fallback_never_promotes_an_unmarked_build_to_stable() {
        let tags = feed_tags(
            r#"<feed>
          <link rel="alternate" type="text/html" href="https://github.com/Flowstrap/Flowstrap/releases/tag/v0.4.2-alpha"/>
          <link rel="alternate" type="text/html" href="https://github.com/Flowstrap/Flowstrap/releases/tag/v0.4.3"/>
          <link rel="alternate" type="text/html" href="https://github.com/other/repo/releases/tag/v8.0.0"/>
          <link rel="alternate" type="text/html" href="https://github.com/Flowstrap/Flowstrap/releases/tag/v9.0.0?x=1"/>
        </feed>"#,
        );
        assert_eq!(tags.len(), 1);
        assert_eq!(
            pick_latest_release(&tags, Channel::Alpha).unwrap().tag_name,
            "v0.4.2-alpha"
        );
        assert!(pick_latest_release(&tags, Channel::Stable).is_none());
    }

    #[test]
    fn github_url_allowlist_blocks_untrusted_hosts() {
        assert!(is_allowed_github_url(
            "https://github.com/Flowstrap/Flowstrap/releases/download/v0.2.0/Flowstrap_0.2.0_x64-setup.exe"
        ));
        assert!(is_allowed_github_url(
            "https://release-assets.githubusercontent.com/12345/Flowstrap.exe"
        ));
        assert!(!is_allowed_github_url(
            "http://github.com/Flowstrap/Flowstrap/releases/latest"
        ));
        assert!(!is_allowed_github_url(
            "https://evil.example.com/Flowstrap_0.2.0_x64-setup.exe"
        ));
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn release_must_have_a_matching_setup_and_digest() {
        let mut r = sample_release("v0.2.0", false, false);
        let pick =
            |r: &GithubRelease| pick_installer_asset(r, |_| panic!("unexpected checksum fetch"));
        assert!(pick(&r).unwrap().is_none());
        let asset = |name: &str| GithubAsset {
            name: name.into(),
            browser_download_url: format!("{ASSET_BASE}/v0.2.0/{name}"),
            size: 8192,
            digest: Some(format!("sha256:{}", "ab".repeat(32))),
        };
        let name = "Flowstrap_0.2.0_x64-setup.exe";
        r.assets = vec![
            asset("other.exe"),
            asset("Flowstrap_0.2.0_arm64-setup.exe"),
            asset(name),
        ];
        r.assets[2].browser_download_url =
            format!("https://github.com/other/repo/releases/download/v0.2.0/{name}");
        assert!(pick(&r).unwrap().is_none());
        r.assets[2] = asset(name);
        assert_eq!(pick(&r).unwrap().unwrap().name, name);
        r.assets[2].digest = Some("sha256:abc".into());
        assert!(pick(&r).is_err());
        r.assets[2].digest = None;
        assert!(pick(&r).unwrap().is_none());
        r.assets.push(asset("SHA256SUMS.txt"));
        let sums = format!("\u{feff}{}  {name}\r\n", "df".repeat(32));
        assert_eq!(
            pick_installer_asset(&r, |_| Ok(sums.clone()))
                .unwrap()
                .unwrap()
                .sha256,
            [0xdf; 32]
        );
        assert!(checksum(&sums.repeat(2), name).is_none());
        assert!(!is_newer("v1.0.0.9", "0.1.0"));
        assert!(!is_newer("0.1.2+123", "0.1.2"));
    }

    #[test]
    fn cached_setup_is_verified_and_locked_before_handoff() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("updates").join("Flowstrap-setup.exe");
        fs::create_dir(path.parent().unwrap()).unwrap();
        let mut data = vec![0; 4096];
        data[..2].copy_from_slice(b"MZ");
        let asset = InstallerAsset {
            name: "test.exe".into(),
            size: data.len() as u64,
            url: String::new(),
            sha256: Sha256::digest(&data).into(),
        };
        fs::write(&path, &data).unwrap();
        let info = UpdateInfo {
            channel: Channel::Stable,
            published: true,
            current_version: "0.1.0".into(),
            latest_version: "0.2.0".into(),
            update_available: true,
            installer: Some(asset),
        };
        let verified = info.download(dir.path(), |_| Ok(())).unwrap();
        assert_eq!(verified.command().unwrap().get_program(), path.as_os_str());
        #[cfg(windows)]
        assert!(fs::write(&path, b"other").is_err());
        let mut updates = Updates {
            channel: Channel::Stable,
            pending: Some((info.clone(), verified)),
            ..Updates::default()
        };
        let original = updates.generation;
        updates.select(Channel::Stable);
        assert!(updates.ensure_current(original).is_ok() && updates.pending.is_some());
        updates.select(Channel::Daily);
        assert!(updates.pending.is_none());
        updates.select(Channel::Stable);
        assert!(updates.ensure_current(original).is_err());
        let asset = info.installer.unwrap();
        data[2048] = 9;
        fs::write(&path, &data).unwrap();
        assert!(asset.verify(&path).is_err());
        fs::write(&path, &data[..2048]).unwrap();
        assert!(asset.verify(&path).is_err());
    }

    #[test]
    #[ignore = "downloads a real release into a temporary directory, never executes it"]
    fn verify_published_installer_without_running_it() {
        let dir = tempfile::tempdir().unwrap();
        let info = check_latest("0.0.0").unwrap();
        let staged = info.download(dir.path(), |_| Ok(())).unwrap();
        assert!(staged.path.starts_with(dir.path()));
        println!("Verified {}", info.installer.unwrap().name);
    }
}
