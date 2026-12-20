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
        let asset = InstallerAsset {
            name: "setup.exe".into(),
            url: String::new(),
            size: bytes.len() as u64,
            sha256: Sha256::digest(bytes).into(),
        };
        (zip, asset)
    };
    let (file, asset) = package(&["setup.exe"], &data);
    let (mut exe, verified) = extract(file, &asset, dir.path()).unwrap();
    exe.as_file_mut().rewind().unwrap();
    verified.check_contents(exe.as_file_mut()).unwrap();
    let (file, mut bad) = package(&["setup.exe"], &data);
    bad.sha256[0] ^= 1;
    assert!(extract(file, &bad, dir.path()).is_err());
    for names in [
        vec!["other.exe"],
        vec!["dir/setup.exe"],
        vec!["../setup.exe"],
        vec!["setup.exe", "second.exe"],
    ] {
        let (file, asset) = package(&names, &data);
        assert!(extract(file, &asset, dir.path()).is_err());
    }
    let (file, asset) = package(&["setup.exe"], &[0; 4096]);
    assert!(extract(file, &asset, dir.path()).is_err());
}
