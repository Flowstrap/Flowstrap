//! Daily builds come only from successful main-branch CI. GitHub is the sole
//! source of run identity and archive digest. Both download services are
//! untrusted transports for the same public Actions ZIP, never metadata.
use super::download::{prefer_proxy, Failure, GH_PROXY};
use super::*;
use serde_json::Value;
use std::cell::Cell;
use std::io::{Seek, Write};
use tempfile::NamedTempFile;

const REPO: &str = "Flowstrap/Flowstrap";
const RUNS: &str = "https://api.github.com/repos/Flowstrap/Flowstrap/actions/workflows/ci.yml/runs?branch=main&status=success&per_page=20";
const PUBLIC: &str = "https://github.com/Flowstrap/Flowstrap/actions/workflows/ci.yml?query=branch%3Amain+event%3Apush+is%3Asuccess";
const NIGHTLY: &str = "https://nightly.link/Flowstrap/Flowstrap/actions/artifacts/";
const PREFIX: &str = "flowstrap-windows-nsis-v";
const INVALID: &str = "无法确认 Daily 构建来源或校验值";

pub(super) fn build(version: &Version) -> Option<(u64, u64)> {
    let mut stamp = version.build.rsplit('.');
    let day = stamp.next()?;
    if day.len() != 10 {
        return None;
    }
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    let attempt = stamp.next()?.parse().ok()?;
    let run = stamp.next()?.parse().ok()?;
    (stamp.next()? == "daily" && run > 0 && attempt > 0).then_some((run, attempt))
}

struct Run {
    id: u64,
    number: u64,
    attempt: Option<u64>,
}

fn trusted_run(run: &Value) -> Option<Run> {
    if run["path"] != ".github/workflows/ci.yml"
        || run["head_branch"] != "main"
        || run["repository"]["full_name"] != REPO
        || run["head_repository"]["full_name"] != REPO
        || !matches!(run["event"].as_str(), Some("push" | "workflow_dispatch"))
        || run["status"] != "completed"
        || run["conclusion"] != "success"
    {
        return None;
    }
    Some(Run {
        id: run["id"].as_u64()?,
        number: run["run_number"].as_u64()?,
        attempt: Some(run["run_attempt"].as_u64()?),
    })
}

fn get(client: &Client, url: &str) -> Result<String, String> {
    let mut body = String::new();
    client
        .get(url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("获取 GitHub 构建失败：{}", e.without_url()))?
        .take(4 * 1024 * 1024 + 1)
        .read_to_string(&mut body)
        .map_err(crate::io_error)?;
    if body.len() > 4 * 1024 * 1024 {
        return Err(INVALID.into());
    }
    Ok(body)
}

fn info(
    current: &str,
    run: &Run,
    artifact_id: u64,
    name: &str,
    digest: &str,
    size: u64,
) -> Result<UpdateInfo, String> {
    let version = name.strip_prefix(PREFIX).ok_or(INVALID)?;
    let parsed = Version::parse(version).map_err(|_| INVALID)?;
    let (number, attempt) = build(&parsed).ok_or(INVALID)?;
    if artifact_id == 0
        || run.id == 0
        || number != run.number
        || run.attempt.is_some_and(|a| a != attempt)
        || version.len() > 100
        || size > MAX_INSTALLER_BYTES
    {
        return Err(INVALID.into());
    }
    let sha256 = parse_digest(digest.strip_prefix("sha256:").ok_or(INVALID)?)?;
    let update_available = is_newer(version, current);
    let url = format!("{NIGHTLY}{artifact_id}.zip");
    let name = installer_name(version)?;
    if !name.ends_with("_x64-setup.exe") {
        return Err("Daily 暂仅提供 Windows x64 版本".into());
    }
    Ok(UpdateInfo {
        channel: Channel::Daily,
        published: true,
        current_version: current.into(),
        latest_version: version.into(),
        update_available,
        installer: update_available.then_some(InstallerAsset {
            name,
            url,
            size,
            sha256,
        }),
    })
}

fn unpublished(current: &str) -> UpdateInfo {
    UpdateInfo {
        channel: Channel::Daily,
        published: false,
        current_version: current.into(),
        latest_version: current.into(),
        update_available: false,
        installer: None,
    }
}

fn api(client: &Client, current: &str) -> Result<UpdateInfo, String> {
    let list: Value = serde_json::from_str(&get(client, RUNS)?).map_err(|_| INVALID)?;
    let Some(run) = list["workflow_runs"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .filter_map(trusted_run)
        .max_by_key(|r| r.number)
    else {
        return Ok(unpublished(current));
    };
    let url = format!(
        "https://api.github.com/repos/{REPO}/actions/runs/{}/artifacts",
        run.id
    );
    let response: Value = serde_json::from_str(&get(client, &url)?).map_err(|_| INVALID)?;
    api_info(&response, &run, current)
}

fn api_info(response: &Value, run: &Run, current: &str) -> Result<UpdateInfo, String> {
    for artifact in response["artifacts"].as_array().ok_or(INVALID)? {
        if artifact["expired"] != false {
            continue;
        }
        let name = artifact["name"].as_str().ok_or(INVALID)?;
        let Some(version) = name.strip_prefix(PREFIX).and_then(parse_version) else {
            continue;
        };
        // Rerunning a workflow can leave artifacts from an earlier attempt.
        if !build(&version).is_some_and(|(n, a)| n == run.number && Some(a) == run.attempt) {
            continue;
        }
        if artifact["workflow_run"]["id"] != run.id
            || artifact["workflow_run"]["head_branch"] != "main"
        {
            return Err(INVALID.into());
        }
        let size = artifact["size_in_bytes"]
            .as_u64()
            .filter(|n| *n >= 1024)
            .ok_or(INVALID)?;
        return info(
            current,
            run,
            artifact["id"].as_u64().ok_or(INVALID)?,
            name,
            artifact["digest"].as_str().ok_or(INVALID)?,
            size,
        );
    }
    Ok(unpublished(current))
}

// As with the release feed, public REST limits can be exhausted on shared IPs.
// Parse only GitHub's workflow data and the matching artifact table row, not
// commit titles, summaries, arbitrary links or addresses supplied by a mirror.
fn web_run(page: &str) -> Option<Run> {
    let raw = page
        .split_once(r#"<script type="application/json" data-target="react-app.embeddedData">"#)?
        .1
        .split_once("</script>")?
        .0;
    let data: Value = serde_json::from_str(raw).ok()?;
    let runs = data
        .pointer("/payload/workflowRunsRoute/workflowRuns")?
        .as_array()?;
    runs.iter()
        .filter_map(|r| {
            let id = r["id"].as_str()?.parse::<u64>().ok()?;
            if r["workflowFilePath"] != ".github/workflows/ci.yml"
                || r["branch"]["name"] != "refs/heads/main"
                || r["description"]["action"] != "pushed"
                || r["state"]["status"] != "WORKFLOW_RUN_STATUS_COMPLETED"
                || r["state"]["conclusion"] != "WORKFLOW_RUN_CONCLUSION_SUCCESS"
                || r["runUrl"] != format!("https://github.com/{REPO}/actions/runs/{id}")
            {
                return None;
            }
            Some(Run {
                id,
                number: r["runNumber"].as_u64()?,
                attempt: None,
            })
        })
        .max_by_key(|r| r.number)
}

fn web_info(page: &str, run: &Run, current: &str) -> Result<UpdateInfo, String> {
    let row =
        regex::Regex::new(r#"(?s)<tr role="row" data-artifact-id="([0-9]+)">(.*?)</tr>"#).unwrap();
    let name =
        regex::Regex::new(r#">\s*(flowstrap-windows-nsis-v[0-9A-Za-z.+-]+)\s*</span>"#).unwrap();
    let digest = regex::Regex::new(
        r#"<code id="artifact-([0-9]+)-hash"[^>]*>(sha256:[a-fA-F0-9]{64})</code>"#,
    )
    .unwrap();
    let mut latest = None;
    for entry in row.captures_iter(page) {
        let Some(n) = name.captures(&entry[2]) else {
            continue;
        };
        let hash = digest.captures(&entry[2]).ok_or(INVALID)?;
        if entry[1] != hash[1] {
            return Err(INVALID.into());
        }
        // The UI rounds sizes, so bind the exact bytes to GitHub's SHA-256
        // and enforce both HTTP content length and the absolute cap instead.
        let id = entry[1].parse().map_err(|_| INVALID)?;
        let candidate = info(current, run, id, &n[1], &hash[2], 0)?;
        if latest
            .as_ref()
            .is_none_or(|old: &UpdateInfo| is_newer(&candidate.latest_version, &old.latest_version))
        {
            latest = Some(candidate);
        }
    }
    latest.ok_or_else(|| INVALID.into())
}

pub(super) fn check(client: &Client, current: &str) -> Result<UpdateInfo, String> {
    api(client, current).or_else(|_| {
        let run = web_run(&get(client, PUBLIC)?).ok_or(INVALID)?;
        let page = get(
            client,
            &format!("https://github.com/{REPO}/actions/runs/{}", run.id),
        )?;
        web_info(&page, &run, current)
    })
}

fn storage(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|h| {
            h.strip_prefix("productionresultssa")
                .and_then(|s| s.strip_suffix(".blob.core.windows.net"))
                .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
        })
}

type Route = (&'static str, String);

fn routes(url: &str, proxy_first: bool) -> Result<[Route; 2], String> {
    // Reconstruct the public archive endpoint from the numeric ID, never
    // forward a signed redirect, arbitrary API URL or credentials to a proxy.
    let id = url
        .strip_prefix(NIGHTLY)
        .and_then(|s| s.strip_suffix(".zip"))
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&id| id > 0 && url == format!("{NIGHTLY}{id}.zip"))
        .ok_or(INVALID)?;
    let proxy = format!("{GH_PROXY}https://api.github.com/repos/{REPO}/actions/artifacts/{id}/zip");
    let mut routes = [("nightly.link", url.to_owned()), ("GH Proxy", proxy)];
    if proxy_first {
        routes.swap(0, 1);
    }
    Ok(routes)
}

pub(super) fn download(
    asset: &InstallerAsset,
    version: &str,
    dir: &Path,
    progress: &mut impl FnMut(u8) -> Result<(), String>,
) -> Result<(NamedTempFile, InstallerAsset), String> {
    let urls = routes(&asset.url, prefer_proxy())?;
    let request = reqwest::Client::builder()
        .user_agent(format!("Flowstrap/{version}"))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() == 1 && storage(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("Daily 下载重定向异常")
            }
        }))
        .referer(false)
        .https_only(true)
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|_| INVALID)?;
    let file = tauri::async_runtime::block_on(fetch(&request, &urls, asset, dir, progress))?;
    progress(97)?;
    extract(file, asset, dir)
}

#[derive(Debug)]
struct VerifiedArchive(File);

async fn fetch(
    client: &reqwest::Client,
    urls: &[Route; 2],
    asset: &InstallerAsset,
    dir: &Path,
    progress: &mut impl FnMut(u8) -> Result<(), String>,
) -> Result<VerifiedArchive, String> {
    let mut errors = Vec::new();
    for (label, url) in urls {
        // Cancellation and local I/O failures must not start another transfer.
        progress(0)?;
        let percent = Cell::new(0);
        let task = receive(client, url, asset, dir, &percent);
        tokio::pin!(task);
        let result = loop {
            tokio::select! {
                result = &mut task => break result,
                _ = tokio::time::sleep(Duration::from_millis(150)) => progress(percent.get())?,
            }
        };
        match result {
            Ok(file) => return Ok(file),
            Err(Failure::Disk(e)) => return Err(crate::io_error(e)),
            Err(Failure::Source(e)) => errors.push(format!("{label}：{e}")),
        }
    }
    Err(format!("Daily 下载失败（{}）", errors.join("；")))
}

async fn receive(
    client: &reqwest::Client,
    url: &str,
    asset: &InstallerAsset,
    dir: &Path,
    percent: &Cell<u8>,
) -> Result<VerifiedArchive, Failure> {
    use Failure::{Disk, Source};
    let mut response = client
        .get(url)
        .header("Accept-Encoding", "identity")
        .send()
        .await
        .map_err(|e| Source(e.without_url().to_string()))?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(Source(format!("HTTP {}", response.status().as_u16())));
    }
    // A mirror may use chunked transfer. In that case only GitHub's exact
    // API size is acceptable; the HTML fallback reports a rounded size.
    let size = response.content_length().unwrap_or(asset.size);
    if !(1024..=MAX_INSTALLER_BYTES).contains(&size) || (asset.size != 0 && size != asset.size) {
        return Err(Source("构建大小不符".into()));
    }
    // Each route gets a new anonymous file. Never mix bytes from different
    // services, or reopen a ZIP by path after checking its digest.
    let mut archive = tempfile::tempfile_in(dir).map_err(Disk)?;
    let mut total = 0;
    while let Some(bytes) = response
        .chunk()
        .await
        .map_err(|_| Source("下载中断".into()))?
    {
        total += bytes.len() as u64;
        if total > size {
            return Err(Source("构建大小不符".into()));
        }
        archive.write_all(&bytes).map_err(Disk)?;
        percent.set((total * 95 / size) as u8);
    }
    if total != size {
        return Err(Source("下载不完整".into()));
    }
    verify_archive(archive, asset)
}

fn verify_archive(mut file: File, asset: &InstallerAsset) -> Result<VerifiedArchive, Failure> {
    use Failure::{Disk, Source};
    let size = file.metadata().map_err(Disk)?.len();
    if !(1024..=MAX_INSTALLER_BYTES).contains(&size) || (asset.size != 0 && size != asset.size) {
        return Err(Source("构建大小不符".into()));
    }
    file.rewind().map_err(Disk)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 256 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(Disk)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    if hash.finalize().as_slice() != asset.sha256 {
        return Err(Source("压缩包 SHA-256 校验失败".into()));
    }
    file.rewind().map_err(Disk)?;
    Ok(VerifiedArchive(file))
}

fn extract(
    VerifiedArchive(file): VerifiedArchive,
    asset: &InstallerAsset,
    dir: &Path,
) -> Result<(NamedTempFile, InstallerAsset), String> {
    let mut buf = vec![0; 256 * 1024];
    let mut zip = zip::ZipArchive::new(file).map_err(|_| "Daily 构建格式错误")?;
    if zip.len() != 1 {
        return Err(INVALID.into());
    }
    let entry = zip.by_index(0).map_err(|_| INVALID)?;
    if !entry.is_file()
        || entry.name() != asset.name
        || !(1024..=MAX_INSTALLER_BYTES).contains(&entry.size())
    {
        return Err(INVALID.into());
    }
    let mut tmp = NamedTempFile::new_in(dir).map_err(crate::io_error)?;
    let mut installer = asset.clone();
    installer.size = entry.size();
    let mut entry = entry.take(installer.size + 1);
    let mut hash = Sha256::new();
    let mut total = 0;
    loop {
        let n = entry.read(&mut buf).map_err(crate::io_error)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        tmp.write_all(&buf[..n]).map_err(crate::io_error)?;
        hash.update(&buf[..n]);
    }
    if total != installer.size {
        return Err(INVALID.into());
    }
    installer.sha256 = hash.finalize().into();
    tmp.as_file_mut().rewind().map_err(crate::io_error)?;
    installer.check_contents(tmp.as_file_mut())?;
    Ok((tmp, installer))
}

#[cfg(test)]
mod tests;
