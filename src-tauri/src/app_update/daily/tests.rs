use super::super::test_server::{full, server};
use super::*;
use serde_json::json;

fn run() -> Value {
    json!({
        "path":".github/workflows/ci.yml", "head_branch":"main", "event":"push",
        "repository":{"full_name":REPO}, "head_repository":{"full_name":REPO},
        "status":"completed", "conclusion":"success", "id":200, "run_number":62, "run_attempt":2
    })
}

#[test]
fn only_completed_main_builds_of_the_official_workflow_are_eligible() {
    let mut manual = run();
    manual["event"] = json!("workflow_dispatch");
    assert!(trusted_run(&manual).is_some());
    for (field, bad) in [
        ("/path", "other.yml"),
        ("/head_branch", "patch"),
        ("/event", "pull_request"),
        ("/repository/full_name", "other/repo"),
        ("/head_repository/full_name", "fork/Flowstrap"),
        ("/conclusion", "failure"),
        ("/status", "in_progress"),
    ] {
        let mut rejected = run();
        *rejected.pointer_mut(field).unwrap() = json!(bad);
        assert!(trusted_run(&rejected).is_none());
    }
    for invalid in [
        "daily.0.2.2026-12-21",
        "daily.10.0.2026-12-21",
        "daily.1.1.2026-02-31",
        "2026-12-21",
        "123",
    ] {
        let version = Version::parse(&format!("1.0.0+{invalid}")).unwrap();
        assert!(build(&version).is_none());
    }
}

const NAME: &str = "flowstrap-windows-nsis-v0.1.6-alpha+daily.62.2.2026-12-21";
const CURRENT: &str = "0.1.6-alpha+daily.62.1.2026-12-21";

#[test]
#[cfg(target_arch = "x86_64")]
fn artifact_must_match_run_attempt_and_digest() {
    let run = trusted_run(&run()).unwrap();
    let mut artifact = json!({
        "name": NAME,"id":300, "size_in_bytes":8192, "expired":false,
        "workflow_run":{"id":200,"head_branch":"main"},"digest":format!("sha256:{}", "ab".repeat(32))
    });
    let parse = |a: &Value| api_info(&json!({"artifacts":[a]}), &run, CURRENT);
    let info = parse(&artifact).unwrap();
    assert!(info.published && info.update_available);
    assert_eq!(info.channel, Channel::Daily);
    let asset = info.installer.unwrap();
    assert_eq!(asset.sha256, [0xab; 32]);
    assert_eq!(
        asset.url,
        "https://nightly.link/Flowstrap/Flowstrap/actions/artifacts/300.zip"
    );
    assert_eq!(
        asset.name,
        "Flowstrap_0.1.6-alpha+daily.62.2.2026-12-21_x64-setup.exe"
    );
    for name in [NAME.replace("62.2", "62.1"), NAME.replace("62.2", "63.2")] {
        assert!(super::info(
            CURRENT,
            &run,
            300,
            &name,
            &format!("sha256:{}", "ab".repeat(32)),
            8192
        )
        .is_err());
    }
    artifact["expired"] = json!(true);
    assert!(!parse(&artifact).unwrap().published);
    artifact["expired"] = json!(false);
    artifact["workflow_run"]["id"] = json!(222);
    assert!(parse(&artifact).is_err());
    artifact["workflow_run"]["id"] = json!(200);
    artifact["digest"] = json!("sha256:bad");
    assert!(parse(&artifact).is_err());
}

#[test]
#[cfg(target_arch = "x86_64")]
fn github_page_fallback_binds_the_hash_to_the_artifact_row() {
    let page = r#"<script type="application/json" data-target="react-app.embeddedData">{"payload":{"workflowRunsRoute":{"workflowRuns":[{
    "runNumber":62,"id":"200","workflowFilePath":".github/workflows/ci.yml",
    "runUrl":"https://github.com/Flowstrap/Flowstrap/actions/runs/200",
    "state":{"status":"WORKFLOW_RUN_STATUS_COMPLETED","conclusion":"WORKFLOW_RUN_CONCLUSION_SUCCESS"},
    "branch":{"name":"refs/heads/main"},"description":{"action":"pushed"}
    }]}}}</script>"#;
    let run = web_run(page).unwrap();
    assert!(web_run(&page.replace("pushed", "opened")).is_none());
    assert!(web_run(&page.replace("refs/heads/main", "refs/heads/other")).is_none());
    let row = format!(
        r#"<tr role="row" data-artifact-id="300"><td><span class="text-bold"> {NAME} </span></td>
    <td><code id="artifact-300-hash" style="">sha256:{}</code></td></tr>"#,
        "df".repeat(32)
    );
    let asset = web_info(&row, &run, CURRENT).unwrap().installer.unwrap();
    assert_eq!(asset.sha256, [0xdf; 32]);
    assert!(web_info(&row.replace("300-hash", "111-hash"), &run, CURRENT).is_err());
    assert!(web_info(&row.replace("62.2", "67.2"), &run, CURRENT).is_err());
}

#[test]
fn redirects_only_reach_actions_storage() {
    let ok = |url: &str| storage(&reqwest::Url::parse(url).unwrap());
    assert!(ok(
        "https://productionresultssa19.blob.core.windows.net/xyz"
    ));
    for url in [
        "https://other.blob.core.windows.net/xyz",
        "http://productionresultssa19.blob.core.windows.net/xyz",
        "https://productionresultssa0.blob.core.windows.net.example.com/",
        "https://productionresultssa0.blob.core.windows.net:333/",
    ] {
        assert!(!ok(url));
    }
}

#[test]
fn routes_only_use_the_same_public_artifact_id() {
    let direct = format!("{NIGHTLY}17398385930.zip");
    let cdn = flowstrap_cdn_url(&direct);
    let proxy = "https://gh-proxy.org/https://api.github.com/repos/Flowstrap/Flowstrap/actions/artifacts/17398385930/zip";
    let global = routes(&direct, false).unwrap();
    assert_eq!(global.len(), 3);
    assert_eq!(global[0], ("Flowstrap CDN", cdn.clone()));
    assert_eq!(global[1], ("nightly.link", direct.clone()));
    assert_eq!(global[2], ("GH Proxy", proxy.to_owned()));
    assert_eq!(
        routes(&direct, true).unwrap(),
        vec![global[0].clone(), global[2].clone(), global[1].clone()]
    );
    for url in [
        proxy.to_owned(),
        format!("{NIGHTLY}0.zip"),
        format!("{NIGHTLY}../300.zip"),
        format!("{NIGHTLY}123.zip?param=1"),
        direct.replace("/Flowstrap/", "/fork/"),
        direct.replace("nightly.link/", "nightly.link.example.com/"),
    ] {
        assert!(routes(&url, true).is_err());
    }
}

fn local_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
}

fn archive_asset(bytes: &[u8]) -> InstallerAsset {
    InstallerAsset {
        name: "setup.exe".into(),
        url: format!("{NIGHTLY}300.zip"),
        size: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
    }
}

#[tokio::test]
async fn daily_restarts_on_the_other_route_after_500_interruption_or_corruption() {
    use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file(
        "setup.exe",
        SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
    )
    .unwrap();
    let mut setup = vec![0; 4096];
    setup[..2].copy_from_slice(b"MZ");
    zip.write_all(&setup).unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    let client = local_client();
    for case in 0..3 {
        let dir = tempfile::tempdir().unwrap();
        let mut asset = archive_asset(&bytes);
        // The public HTML fallback cannot supply the exact byte count.
        if case == 0 {
            asset.size = 0;
        }
        let len = bytes.len();
        let (first, a) = server(1, move |_, _, c| match case {
            0 => c
                .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n")
                .unwrap(),
            1 => write!(c, "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\n\r\nPK").unwrap(),
            _ => full(c, &vec![0; len]),
        });
        let good = bytes.clone();
        let (second, b) = server(1, move |_, headers, c| {
            assert!(!headers.contains("range:") && headers.contains("accept-encoding: identity"));
            full(c, &good);
        });
        let routes = [("nightly.link", first), ("GH Proxy", second)];
        let file = fetch(
            &client,
            &routes,
            &asset,
            dir.path(),
            Duration::from_secs(2),
            &mut |_| Ok(()),
        )
        .await
        .unwrap();
        let (tmp, _) = extract(file, &asset, dir.path()).unwrap();
        assert_eq!(std::fs::read(tmp.path()).unwrap(), setup);
        a.join().unwrap();
        b.join().unwrap();
    }
}

#[tokio::test]
async fn failed_routes_report_both_statuses_and_cancellation_does_not_retry() {
    let client = local_client();
    let dir = tempfile::tempdir().unwrap();
    let asset = archive_asset(&[0; 2048]);
    let (a, task) = server(2, |i, _, c| {
        let status = if i == 0 { 502 } else { 500 };
        write!(
            c,
            "HTTP/1.1 {status} Error\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
        )
        .unwrap();
    });
    let urls = [("GH Proxy", a.clone()), ("nightly.link", a)];
    let error = fetch(
        &client,
        &urls,
        &asset,
        dir.path(),
        Duration::from_secs(2),
        &mut |_| Ok(()),
    )
    .await
    .unwrap_err();
    assert!(error.contains("GH Proxy：HTTP 502") && error.contains("nightly.link：HTTP 500"));
    assert!(!error.contains("http://"));
    task.join().unwrap();
    let error = fetch(
        &client,
        &urls,
        &asset,
        dir.path(),
        Duration::from_secs(2),
        &mut |_| Err("取消".into()),
    )
    .await
    .unwrap_err();
    assert_eq!(error, "取消");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn only_a_single_verified_exactly_named_setup_is_extracted() {
    use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};
    let dir = tempfile::tempdir().unwrap();
    let mut data = vec![0; 4096];
    data[..2].copy_from_slice(b"MZ");
    let package = |names: &[&str], payload: &[u8]| {
        let mut zip = ZipWriter::new(tempfile::tempfile_in(dir.path()).unwrap());
        for name in names {
            zip.start_file(
                *name,
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(payload).unwrap();
        }
        let mut zip = zip.finish().unwrap();
        zip.rewind().unwrap();
        let mut bytes = Vec::new();
        zip.read_to_end(&mut bytes).unwrap();
        (zip, archive_asset(&bytes))
    };
    let unpack = |file, asset: &InstallerAsset| {
        extract(verify_archive(file, asset).unwrap(), asset, dir.path())
    };
    let (file, asset) = package(&["setup.exe"], &data);
    let (mut exe, verified) = unpack(file, &asset).unwrap();
    exe.as_file_mut().rewind().unwrap();
    verified.check_contents(exe.as_file_mut()).unwrap();
    let (file, mut bad) = package(&["setup.exe"], &data);
    bad.sha256[0] ^= 1;
    assert!(verify_archive(file, &bad).is_err());
    for names in [
        vec!["other.exe"],
        vec!["dir/setup.exe"],
        vec!["../setup.exe"],
        vec!["setup.exe", "second.exe"],
    ] {
        let (file, asset) = package(&names, &data);
        assert!(unpack(file, &asset).is_err());
    }
    let (file, asset) = package(&["setup.exe"], &[0; 4096]);
    assert!(unpack(file, &asset).is_err());
}

#[tokio::test]
async fn daily_uses_parallel_range_downloads_and_races_slow_primary() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file(
        "setup.exe",
        SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
    )
    .unwrap();
    let mut setup = vec![0x42u8; (PARALLEL_THRESHOLD as usize) + 8192];
    setup[..2].copy_from_slice(b"MZ");
    zip.write_all(&setup).unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    let asset = archive_asset(&bytes);
    let client = local_client();

    // Case 1: 4-way parallel Range download on a >= 4 MiB Daily archive.
    let range_hits = Arc::new(AtomicUsize::new(0));
    let hits = range_hits.clone();
    let payload = bytes.clone();
    let (fast_url, fast_server) = server(4, move |_, headers, c| {
        let range = headers
            .lines()
            .find_map(|l| l.strip_prefix("range: bytes="))
            .expect("expected Range header for >= 4 MiB Daily archive");
        let (s, e) = range.split_once('-').unwrap();
        let start: usize = s.parse().unwrap();
        let end_inc: usize = e.parse().unwrap();
        hits.fetch_add(1, Ordering::Relaxed);
        let slice = &payload[start..=end_inc];
        let total = payload.len();
        write!(
            c,
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end_inc}/{total}\r\nContent-Length: {}\r\n\r\n",
            slice.len()
        )
        .unwrap();
        c.write_all(slice).unwrap();
    });
    let dir = tempfile::tempdir().unwrap();
    let routes = [("nightly.link", fast_url), ("GH Proxy", "http://127.0.0.1:1".into())];
    let file = fetch(
        &client,
        &routes,
        &asset,
        dir.path(),
        Duration::from_secs(2),
        &mut |_| Ok(()),
    )
    .await
    .unwrap();
    assert_eq!(range_hits.load(Ordering::Relaxed), 4);
    let (tmp, _) = extract(file, &asset, dir.path()).unwrap();
    assert_eq!(std::fs::read(tmp.path()).unwrap().len(), setup.len());
    fast_server.join().unwrap();

    // Case 2: Slow primary route is bypassed by fast backup after grace period.
    let (slow_url, slow_server) = server(1, move |_, _, _c| {
        std::thread::sleep(Duration::from_millis(600));
    });
    let backup_payload = bytes.clone();
    let (backup_url, backup_server) = server(1, move |_, _, c| {
        full(c, &backup_payload);
    });
    let dir2 = tempfile::tempdir().unwrap();
    let routes2 = [("nightly.link", slow_url), ("GH Proxy", backup_url)];
    let file2 = fetch(
        &client,
        &routes2,
        &asset,
        dir2.path(),
        Duration::from_millis(80),
        &mut |_| Ok(()),
    )
    .await
    .unwrap();
    let (tmp2, _) = extract(file2, &asset, dir2.path()).unwrap();
    assert_eq!(std::fs::read(tmp2.path()).unwrap().len(), setup.len());
    backup_server.join().unwrap();
    slow_server.join().unwrap();
}
