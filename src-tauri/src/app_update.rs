//! GitHub Releases update check and verified installer handoff shared by the
//! main Flowstrap launcher and the Windows NSIS setup wizard.
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::{
    cmp::Ordering,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

pub const GITHUB_REPO: &str = "Flowstrap/Flowstrap";
const LATEST_API_URL: &str = "https://api.github.com/repos/Flowstrap/Flowstrap/releases/latest";
const MAX_INSTALLER_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub asset_name: Option<String>,
    pub download_url: Option<String>,
    pub asset_size: Option<u64>,
    pub published_at: Option<String>,
    pub notes: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

fn http_client(current_version: &str, timeout: Duration) -> Result<Client, String> {
    Client::builder()
        .user_agent(format!("Flowstrap/{current_version}"))
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .map_err(|e| format!("初始化网络客户端失败：{e}"))
}

pub fn is_allowed_github_url(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    matches!(
        parsed.host_str(),
        Some(
            "github.com"
                | "api.github.com"
                | "objects.githubusercontent.com"
                | "release-assets.githubusercontent.com"
        )
    )
}

fn parse_version(raw: &str) -> Option<([u64; 3], bool, String)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match trimmed.split_once('-') {
        Some((c, p)) => (c, p.to_string()),
        None => (trimmed, String::new()),
    };
    let core = core.split('+').next().unwrap_or(core);
    let mut parts = [0u64; 3];
    let mut count = 0usize;
    for seg in core.split('.') {
        if count >= 3 {
            break;
        }
        parts[count] = seg.parse::<u64>().ok()?;
        count += 1;
    }
    if count == 0 {
        return None;
    }
    Some((parts, pre.is_empty(), pre))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some((l_num, l_stable, l_pre)), Some((c_num, c_stable, c_pre))) => {
            match l_num.cmp(&c_num) {
                Ordering::Greater => true,
                Ordering::Less => false,
                Ordering::Equal => match (l_stable, c_stable) {
                    (true, false) => true,
                    (false, true) => false,
                    (true, true) => false,
                    (false, false) => l_pre > c_pre,
                },
            }
        }
        _ => false,
    }
}

fn pick_installer_asset(assets: &[GithubAsset]) -> Option<&GithubAsset> {
    let candidates: Vec<&GithubAsset> = assets
        .iter()
        .filter(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.ends_with(".exe")
                && !lower.contains("uninstall")
                && is_allowed_github_url(&a.browser_download_url)
        })
        .collect();
    candidates
        .iter()
        .copied()
        .find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.contains("setup") && (lower.contains("x64") || lower.contains("64"))
        })
        .or_else(|| {
            candidates
                .iter()
                .copied()
                .find(|a| a.name.to_ascii_lowercase().contains("setup"))
        })
        .or_else(|| candidates.first().copied())
}

pub fn check_latest(current_version: &str) -> Result<UpdateInfo, String> {
    let client = http_client(current_version, Duration::from_secs(12))?;
    let resp = client
        .get(LATEST_API_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|e| format!("无法连接 GitHub 检查更新：{e}"))?;

    if resp.status().as_u16() == 404 {
        return Ok(UpdateInfo {
            current_version: current_version.to_string(),
            latest_version: current_version.to_string(),
            update_available: false,
            release_url: format!("https://github.com/{GITHUB_REPO}/releases"),
            asset_name: None,
            download_url: None,
            asset_size: None,
            published_at: None,
            notes: String::new(),
        });
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub 返回异常状态：HTTP {}", resp.status().as_u16()));
    }

    let release: GithubRelease = resp
        .json()
        .map_err(|e| format!("解析 GitHub 版本信息失败：{e}"))?;

    if release.draft || release.prerelease {
        return Ok(UpdateInfo {
            current_version: current_version.to_string(),
            latest_version: current_version.to_string(),
            update_available: false,
            release_url: format!("https://github.com/{GITHUB_REPO}/releases"),
            asset_name: None,
            download_url: None,
            asset_size: None,
            published_at: None,
            notes: String::new(),
        });
    }

    let latest_clean = release.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    let update_available = is_newer(&latest_clean, current_version);
    let asset = pick_installer_asset(&release.assets);
    let release_url = if is_allowed_github_url(&release.html_url) {
        release.html_url
    } else {
        format!("https://github.com/{GITHUB_REPO}/releases")
    };

    Ok(UpdateInfo {
        current_version: current_version.to_string(),
        latest_version: latest_clean,
        update_available,
        release_url,
        asset_name: asset.map(|a| a.name.clone()),
        download_url: asset.map(|a| a.browser_download_url.clone()),
        asset_size: asset.map(|a| a.size),
        published_at: release.published_at,
        notes: release.body.unwrap_or_default(),
    })
}

fn safe_exe_name(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Flowstrap-setup.exe");
    let clean: String = base
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    if clean.to_ascii_lowercase().ends_with(".exe") && clean.len() > 4 {
        clean
    } else {
        "Flowstrap-setup.exe".into()
    }
}

pub fn download_installer(
    current_version: &str,
    download_url: &str,
    asset_name: &str,
    mut on_progress: impl FnMut(u64, Option<u64>) -> Result<(), String>,
) -> Result<PathBuf, String> {
    if !is_allowed_github_url(download_url) {
        return Err("拒绝非 GitHub 官方域名的更新下载地址".into());
    }
    let client = http_client(current_version, Duration::from_secs(300))?;
    let mut resp = client
        .get(download_url)
        .send()
        .map_err(|e| format!("下载新版安装包失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("下载新版安装包失败：HTTP {}", resp.status().as_u16()));
    }
    let total = resp.content_length();
    if let Some(len) = total {
        if len == 0 || len > MAX_INSTALLER_BYTES {
            return Err("下载的安装包大小异常，已中止".into());
        }
    }

    let dir = tempfile::Builder::new()
        .prefix("flowstrap-update-")
        .tempdir()
        .map_err(|e| format!("无法创建临时更新目录：{e}"))?
        .keep();
    let dest = dir.join(safe_exe_name(asset_name));
    let mut file = File::create_new(&dest).map_err(|e| format!("无法创建安装包文件：{e}"))?;

    let mut buf = vec![0u8; 256 * 1024];
    let mut downloaded = 0u64;
    let mut header = [0u8; 2];
    let mut header_len = 0usize;

    let write_res = (|| -> Result<(), String> {
        loop {
            let n = resp.read(&mut buf).map_err(|e| format!("读取下载流失败：{e}"))?;
            if n == 0 {
                break;
            }
            if header_len < 2 {
                let take = (2 - header_len).min(n);
                header[header_len..header_len + take].copy_from_slice(&buf[..take]);
                header_len += take;
            }
            downloaded = downloaded
                .checked_add(n as u64)
                .ok_or("安装包体积溢出")?;
            if downloaded > MAX_INSTALLER_BYTES {
                return Err("安装包体积超过安全上限，已中止".into());
            }
            file.write_all(&buf[..n])
                .map_err(|e| format!("写入安装包失败：{e}"))?;
            on_progress(downloaded, total)?;
        }
        file.sync_all().map_err(|e| format!("刷新安装包失败：{e}"))?;
        if downloaded < 1024 || header != *b"MZ" {
            return Err("下载的文件不是有效的 Windows 安装程序".into());
        }
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_dir_all(&dir);
        return Err(err);
    }
    Ok(dest)
}

pub fn spawn_installer(installer_exe: &Path, args: &[String]) -> Result<(), String> {
    crate::guard_path(installer_exe)?;
    let mut cmd = Command::new(installer_exe);
    for arg in args {
        cmd.arg(arg);
    }
    cmd.spawn()
        .map_err(|e| format!("无法启动新版安装程序：{e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_tags_and_prereleases() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(is_newer("0.1.1", "0.1.0"));
        assert!(is_newer("0.2.0", "0.2.0-rc.1"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0-beta.1", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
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

    #[test]
    fn installer_asset_picker_prefers_x64_setup_exe() {
        let assets = vec![
            GithubAsset {
                name: "Flowstrap_0.2.0_portable.zip".into(),
                browser_download_url: "https://github.com/Flowstrap/Flowstrap/releases/download/v0.2.0/Flowstrap_0.2.0_portable.zip".into(),
                size: 100,
            },
            GithubAsset {
                name: "Flowstrap_0.2.0_x64-setup.exe".into(),
                browser_download_url: "https://github.com/Flowstrap/Flowstrap/releases/download/v0.2.0/Flowstrap_0.2.0_x64-setup.exe".into(),
                size: 200,
            },
        ];
        let picked = pick_installer_asset(&assets).unwrap();
        assert_eq!(picked.name, "Flowstrap_0.2.0_x64-setup.exe");
    }
}
