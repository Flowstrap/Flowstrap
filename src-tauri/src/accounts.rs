//! Multi-account DPAPI credential vault, profile verification, avatar proxy,
//! and ephemeral launch ticket issuance. Raw `.ROBLOSECURITY` cookies and
//! authentication tickets never leave Rust or appear in logs/config/backups.

mod login;

use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::Utc;
use rb_linker::vault;
use reqwest::{
    blocking::Client,
    header::{ACCEPT, CONTENT_TYPE, COOKIE, ORIGIN, REFERER},
    redirect::Policy,
    StatusCode, Url,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager};

const MAX_ACCOUNTS: usize = 20;
const MAX_COOKIE_LEN: usize = 16384;
const MAX_NOTE_CHARS: usize = 40;
const MAX_GROUP_CHARS: usize = 24;
const MAX_AVATAR_BYTES: u64 = 192 * 1024;
const MAX_AVATAR_CACHE: usize = 32;
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/135.0.0.0 Safari/537.36";

static TRACKER_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AccountStatus {
    Valid,
    Expired,
    Error,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountSummary {
    pub id: String,
    pub user_id: u64,
    pub username: String,
    pub display_name: String,
    pub note: String,
    pub group: String,
    pub status: AccountStatus,
    pub status_message: String,
    pub avatar: Option<String>,
    pub last_verified_at: Option<String>,
    pub last_used_at: Option<String>,
    pub is_default: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct StoredAccount {
    id: String,
    user_id: u64,
    username: String,
    display_name: String,
    note: String,
    group: String,
    cookie: String,
    status: AccountStatus,
    status_message: String,
    last_verified_at: Option<String>,
    last_used_at: Option<String>,
}

impl StoredAccount {
    fn summary(&self, default_id: Option<&str>, avatar: Option<String>) -> AccountSummary {
        AccountSummary {
            id: self.id.clone(),
            user_id: self.user_id,
            username: self.username.clone(),
            display_name: self.display_name.clone(),
            note: self.note.clone(),
            group: self.group.clone(),
            status: self.status,
            status_message: self.status_message.clone(),
            avatar,
            last_verified_at: self.last_verified_at.clone(),
            last_used_at: self.last_used_at.clone(),
            is_default: default_id == Some(self.id.as_str()),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct AccountVault {
    version: u32,
    default_id: Option<String>,
    accounts: Vec<StoredAccount>,
}

impl Default for AccountVault {
    fn default() -> Self {
        Self {
            version: 1,
            default_id: None,
            accounts: Vec::new(),
        }
    }
}

#[derive(Default)]
struct AvatarCache {
    map: HashMap<u64, String>,
    order: VecDeque<u64>,
}

impl AvatarCache {
    fn get(&self, user_id: u64) -> Option<String> {
        self.map.get(&user_id).cloned()
    }

    fn insert(&mut self, user_id: u64, data_url: String) {
        if !self.map.contains_key(&user_id) {
            if self.order.len() >= MAX_AVATAR_CACHE {
                if let Some(old) = self.order.pop_front() {
                    self.map.remove(&old);
                }
            }
            self.order.push_back(user_id);
        }
        self.map.insert(user_id, data_url);
    }

    fn remove(&mut self, user_id: u64) {
        self.map.remove(&user_id);
        self.order.retain(|id| *id != user_id);
    }
}

#[derive(Default)]
pub struct Accounts {
    vault_lock: Mutex<()>,
    avatars: Mutex<AvatarCache>,
    avatar_inflight: Mutex<HashSet<u64>>,
    pub(crate) login_busy: AtomicBool,
}

#[derive(Debug, Clone)]
struct VerifiedProfile {
    user_id: u64,
    username: String,
    display_name: String,
}

#[derive(Debug)]
enum VerifyError {
    Expired(&'static str),
    Transient(String),
}

fn accounts_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map(|d| d.join("accounts"))
        .map_err(|_| "无法定位账号存储目录")?;
    crate::guard_path(&dir.join("vault.dat"))?;
    Ok(dir)
}

fn vault_path(dir: &Path) -> PathBuf {
    dir.join("vault.dat")
}

fn avatars_dir(dir: &Path) -> PathBuf {
    dir.join("avatars")
}

fn avatar_file_path(dir: &Path, user_id: u64) -> PathBuf {
    avatars_dir(dir).join(format!("{user_id}.png"))
}

fn load_avatar_from_disk(dir: &Path, user_id: u64) -> Option<String> {
    let path = avatar_file_path(dir, user_id);
    crate::guard_path(&path).ok()?;
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_AVATAR_BYTES {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    encode_png_data_url(&bytes)
}

fn save_avatar_to_disk(dir: &Path, user_id: u64, bytes: &[u8]) {
    if bytes.is_empty()
        || bytes.len() as u64 > MAX_AVATAR_BYTES
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
    {
        return;
    }
    let folder = avatars_dir(dir);
    let path = avatar_file_path(dir, user_id);
    if crate::guard_path(&path).is_err() || std::fs::create_dir_all(&folder).is_err() {
        return;
    }
    let tmp = folder.join(format!("{user_id}.tmp"));
    if std::fs::write(&tmp, bytes).is_ok() {
        if std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&path);
            if std::fs::rename(&tmp, &path).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }
}

fn remove_avatar_from_disk(dir: &Path, user_id: u64) {
    let path = avatar_file_path(dir, user_id);
    if crate::guard_path(&path).is_ok() {
        let _ = std::fs::remove_file(&path);
    }
}

fn load_vault(path: &Path) -> Result<AccountVault, String> {
    vault::read(path)
        .map(Option::unwrap_or_default)
        .map_err(|_| "无法解密启动账号仓库，请使用保存时的 Windows 账户。原文件未被覆盖。".into())
}

fn save_vault(path: &Path, data: &AccountVault) -> Result<(), String> {
    vault::write(path, data).map_err(|_| "无法加密保存启动账号仓库".into())
}

fn account_id_for_user(user_id: u64) -> String {
    let digest = Sha256::digest(format!("flowstrap-account:{user_id}").as_bytes());
    let hex: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    format!("acc-{hex}")
}

fn sanitize_label(raw: &str, max_chars: usize) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_string()
}

pub(crate) fn validate_cookie(raw: &str) -> Result<String, String> {
    let value = raw.trim();
    let value = value.strip_prefix(".ROBLOSECURITY=").unwrap_or(value).trim();
    let value = value
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(value)
        .trim();
    if value.is_empty()
        || value.len() > MAX_COOKIE_LEN
        || value.bytes().any(|b| !b.is_ascii_graphic() || b == b';')
    {
        return Err("Roblox 凭据格式不正确，请仅粘贴 .ROBLOSECURITY 的值".into());
    }
    Ok(value.to_string())
}

fn validate_ticket(raw: &str) -> Result<String, String> {
    let value = raw.trim();
    if value.is_empty()
        || value.len() > 4096
        || value
            .bytes()
            .any(|b| !b.is_ascii_graphic() || matches!(b, b'"' | b'+' | b' '))
    {
        return Err("无法读取有效的 Roblox 启动票据".into());
    }
    Ok(value.to_string())
}

fn normalize_proxy_url(raw: &str, default_scheme: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.bytes().any(|b| b.is_ascii_control() || b.is_ascii_whitespace()) {
        return None;
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("{default_scheme}://{trimmed}")
    };
    let parsed = Url::parse(&candidate).ok()?;
    match parsed.scheme() {
        "http" | "https" => {
            parsed.host_str()?;
            Some(parsed.to_string())
        }
        _ => None,
    }
}

fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.contains('=') {
        return normalize_proxy_url(trimmed, "http");
    }
    let mut http_entry = None;
    for part in trimmed.split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();
        if key == "https" {
            if let Some(url) = normalize_proxy_url(val, "http") {
                return Some(url);
            }
        } else if key == "http" && http_entry.is_none() {
            http_entry = normalize_proxy_url(val, "http");
        }
    }
    http_entry
}

#[cfg(windows)]
fn windows_system_proxy() -> Option<String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let reg = crate::system_program("reg.exe").ok()?;
    let output = Command::new(reg)
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut enabled = false;
    let mut server = None;
    for line in text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 3 && cols[0].eq_ignore_ascii_case("ProxyEnable") {
            let val = cols[2].trim();
            enabled = val == "1" || val.eq_ignore_ascii_case("0x1");
        } else if cols.len() >= 3 && cols[0].eq_ignore_ascii_case("ProxyServer") {
            server = Some(cols[2..].join(" "));
        }
    }
    if enabled {
        parse_windows_proxy_server(server.as_deref()?)
    } else {
        None
    }
}

#[cfg(not(windows))]
fn windows_system_proxy() -> Option<String> {
    None
}

fn detect_proxy_url() -> Option<String> {
    for key in [
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        if let Ok(val) = std::env::var(key) {
            if let Some(url) = normalize_proxy_url(&val, "http") {
                return Some(url);
            }
        }
    }
    windows_system_proxy()
}

fn http_error_reason(err: &reqwest::Error) -> &'static str {
    if err.is_timeout() {
        "请求超时"
    } else if err.is_connect() {
        "无法连接服务器"
    } else if err.is_decode() {
        "响应解析失败"
    } else {
        "网络请求异常"
    }
}

fn build_http_client(timeout_secs: u64, proxy_url: Option<&str>) -> Result<Client, String> {
    let mut builder = Client::builder()
        .https_only(true)
        .user_agent(USER_AGENT)
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(timeout_secs));
    if let Some(proxy_raw) = proxy_url {
        let proxy = reqwest::Proxy::all(proxy_raw).map_err(|_| "系统代理地址无效".to_string())?;
        builder = builder.proxy(proxy);
    } else {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(|_| "初始化 Roblox 网络客户端失败".into())
}

enum AccountRoute {
    Proxy { url: String, label: String },
    Direct,
    LazyRelay(String),
}

impl AccountRoute {
    fn label(&self) -> String {
        match self {
            Self::Proxy { label, .. } => label.clone(),
            Self::Direct => "直连".into(),
            Self::LazyRelay(proc_name) => format!("转发层 {proc_name}"),
        }
    }
}

fn push_relay_candidates(routes: &mut Vec<AccountRoute>, preferred: &str, skip_proc: Option<&str>) {
    for candidate in crate::relay::candidate_process_names(preferred).into_iter().take(2) {
        if skip_proc.is_some_and(|s| s.eq_ignore_ascii_case(&candidate)) {
            continue;
        }
        routes.push(AccountRoute::LazyRelay(candidate));
    }
}

fn resolve_account_routes(
    app: &AppHandle,
    net: &crate::relay::NetworkConfig,
    prefer_accelerator: bool,
) -> Vec<AccountRoute> {
    let sys_proxy = detect_proxy_url();
    match net.mode.as_str() {
        "relay" => {
            let mut routes = Vec::with_capacity(2);
            if let Some(ep) = crate::warm_launcher_relay(app, &net.relay_process_name) {
                routes.push(AccountRoute::Proxy {
                    url: ep.proxy_url,
                    label: format!("转发层 {}", ep.process_name),
                });
                push_relay_candidates(&mut routes, &net.relay_process_name, Some(&ep.process_name));
            } else {
                push_relay_candidates(&mut routes, &net.relay_process_name, None);
            }
            routes
        }
        "direct" => vec![AccountRoute::Direct],
        "system" => {
            let mut routes = Vec::with_capacity(2);
            if let Some(p) = sys_proxy {
                routes.push(AccountRoute::Proxy {
                    url: p,
                    label: "系统代理".into(),
                });
            }
            routes.push(AccountRoute::Direct);
            routes
        }
        _ => {
            let mut routes = Vec::with_capacity(4);
            let active_relay = if prefer_accelerator {
                crate::detect_intercepted_launcher_relay(app, &net.relay_process_name)
            } else {
                crate::warm_launcher_relay(app, &net.relay_process_name)
            };
            if let Some(ep) = active_relay {
                let proc_name = ep.process_name.clone();
                routes.push(AccountRoute::Proxy {
                    url: ep.proxy_url,
                    label: format!("转发层 {proc_name}"),
                });
                if prefer_accelerator {
                    push_relay_candidates(&mut routes, &net.relay_process_name, Some(&proc_name));
                }
                if let Some(p) = sys_proxy {
                    routes.push(AccountRoute::Proxy {
                        url: p,
                        label: "系统代理".into(),
                    });
                }
                routes.push(AccountRoute::Direct);
            } else {
                if let Some(p) = sys_proxy {
                    routes.push(AccountRoute::Proxy {
                        url: p,
                        label: "系统代理".into(),
                    });
                }
                routes.push(AccountRoute::Direct);
                push_relay_candidates(&mut routes, &net.relay_process_name, None);
            }
            routes
        }
    }
}

fn client_for_route(
    app: &AppHandle,
    route: &AccountRoute,
    timeout_secs: u64,
) -> Result<Client, String> {
    match route {
        AccountRoute::Proxy { url, .. } => build_http_client(timeout_secs, Some(url.as_str())),
        AccountRoute::Direct => build_http_client(timeout_secs, None),
        AccountRoute::LazyRelay(proc_name) => {
            let ep = crate::ensure_launcher_relay(app, proc_name)?;
            build_http_client(timeout_secs, Some(ep.proxy_url.as_str()))
        }
    }
}

fn send_with_network_routes<F>(
    app: &AppHandle,
    net: &crate::relay::NetworkConfig,
    timeout_secs: u64,
    retry_on_403: bool,
    build_req: F,
) -> Result<reqwest::blocking::Response, String>
where
    F: Fn(&Client) -> reqwest::blocking::RequestBuilder,
{
    let routes = resolve_account_routes(app, net, false);
    let mut last_err = String::from("网络请求异常");
    let mut fallback_403: Option<reqwest::blocking::Response> = None;

    for (idx, route) in routes.iter().enumerate() {
        let has_more = idx + 1 < routes.len();
        let client = match client_for_route(app, route, timeout_secs) {
            Ok(client) => client,
            Err(err) => {
                last_err = err;
                continue;
            }
        };
        match build_req(&client).send() {
            Ok(resp) => {
                if retry_on_403 && resp.status() == StatusCode::FORBIDDEN && has_more {
                    fallback_403 = Some(resp);
                    continue;
                }
                return Ok(resp);
            }
            Err(err) => {
                last_err = http_error_reason(&err).to_string();
            }
        }
    }
    if let Some(resp) = fallback_403 {
        return Ok(resp);
    }
    let route_hint = match net.mode.as_str() {
        "relay" => format!("转发层 {}", net.relay_process_name),
        "direct" => "直连".into(),
        "system" => "系统代理/直连".into(),
        _ => format!("已尝试默认线路与转发层 {}", net.relay_process_name),
    };
    Err(format!("连接 Roblox 接口失败（{last_err}，{route_hint}）"))
}

fn verify_cookie(
    app: &AppHandle,
    net: &crate::relay::NetworkConfig,
    cookie: &str,
) -> Result<VerifiedProfile, VerifyError> {
    let cookie_header = format!(".ROBLOSECURITY={cookie}");
    let resp = send_with_network_routes(app, net, 12, true, |client| {
        client
            .get("https://users.roblox.com/v1/users/authenticated")
            .header(COOKIE, &cookie_header)
            .header(ACCEPT, "application/json")
    })
    .map_err(VerifyError::Transient)?;
    let status = resp.status();
    if status == StatusCode::UNAUTHORIZED {
        return Err(VerifyError::Expired("登录已失效，请重新登录或更新凭据"));
    }
    if !status.is_success() {
        return Err(VerifyError::Transient(format!(
            "Roblox 验证接口返回 HTTP {status}"
        )));
    }
    let body: Value = resp
        .json()
        .map_err(|_| VerifyError::Transient("无法解析 Roblox 账号资料".into()))?;
    let user_id = body["id"]
        .as_u64()
        .filter(|&id| id > 0)
        .ok_or_else(|| VerifyError::Transient("Roblox 返回的用户 ID 无效".into()))?;
    let username = body["name"]
        .as_str()
        .map(|s| sanitize_label(s, 64))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| user_id.to_string());
    let display_name = body["displayName"]
        .as_str()
        .map(|s| sanitize_label(s, 64))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| username.clone());
    Ok(VerifiedProfile {
        user_id,
        username,
        display_name,
    })
}

enum AvatarLookup {
    Ready(String),
    Pending,
    Unavailable,
}

fn parse_avatar_lookup(payload: &Value, user_id: u64) -> AvatarLookup {
    let Some(item) = payload["data"]
        .as_array()
        .and_then(|arr| arr.iter().find(|entry| entry["targetId"].as_u64() == Some(user_id)))
    else {
        return AvatarLookup::Unavailable;
    };
    match item["state"].as_str() {
        Some("Pending") => return AvatarLookup::Pending,
        Some("Completed") => {}
        _ => return AvatarLookup::Unavailable,
    }
    let Some(raw) = item["imageUrl"].as_str() else {
        return AvatarLookup::Unavailable;
    };
    let Ok(url) = Url::parse(raw) else {
        return AvatarLookup::Unavailable;
    };
    let Some(host) = url.host_str().map(|h| h.trim_end_matches('.').to_ascii_lowercase()) else {
        return AvatarLookup::Unavailable;
    };
    if url.scheme() != "https"
        || (host != "rbxcdn.com" && !host.ends_with(".rbxcdn.com"))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.as_str().len() > 512
    {
        return AvatarLookup::Unavailable;
    }
    AvatarLookup::Ready(url.to_string())
}

#[cfg(test)]
fn parse_avatar_url(payload: &Value, user_id: u64) -> Option<String> {
    match parse_avatar_lookup(payload, user_id) {
        AvatarLookup::Ready(url) => Some(url),
        _ => None,
    }
}

fn encode_png_data_url(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty()
        || bytes.len() as u64 > MAX_AVATAR_BYTES
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
    {
        return None;
    }
    Some(format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}

fn fetch_avatar_png(
    app: &AppHandle,
    net: &crate::relay::NetworkConfig,
    user_id: u64,
) -> Option<Vec<u8>> {
    let api = format!(
        "https://thumbnails.roblox.com/v1/users/avatar-headshot?userIds={user_id}&size=150x150&format=Png&isCircular=false"
    );
    let mut img_url = None;
    for attempt in 0..2 {
        let payload: Value = send_with_network_routes(app, net, 10, true, |client| {
            client.get(&api).header(ACCEPT, "application/json")
        })
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .ok()?;
        match parse_avatar_lookup(&payload, user_id) {
            AvatarLookup::Ready(url) => {
                img_url = Some(url);
                break;
            }
            AvatarLookup::Pending if attempt == 0 => {
                std::thread::sleep(Duration::from_millis(1200));
            }
            _ => return None,
        }
    }
    let img_url = img_url?;
    let resp = send_with_network_routes(app, net, 10, false, |client| client.get(&img_url))
        .ok()?
        .error_for_status()
        .ok()?;
    if resp.content_length().is_some_and(|n| n > MAX_AVATAR_BYTES) {
        return None;
    }
    let mut bytes = Vec::new();
    resp.take(MAX_AVATAR_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty()
        || bytes.len() as u64 > MAX_AVATAR_BYTES
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
    {
        return None;
    }
    Some(bytes)
}

fn store_avatar(app: &AppHandle, dir: &Path, user_id: u64, bytes: &[u8]) -> Option<String> {
    let data_url = encode_png_data_url(bytes)?;
    save_avatar_to_disk(dir, user_id, bytes);
    let state = app.state::<Accounts>();
    crate::lock(&state.avatars).insert(user_id, data_url.clone());
    Some(data_url)
}

fn spawn_missing_avatar_fetch(app: AppHandle, dir: PathBuf, user_ids: Vec<u64>) {
    let to_fetch: Vec<u64> = {
        let state = app.state::<Accounts>();
        let mut inflight = crate::lock(&state.avatar_inflight);
        let mut list = Vec::new();
        for id in user_ids {
            if inflight.insert(id) {
                list.push(id);
            }
        }
        list
    };
    if to_fetch.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let net = crate::launcher_network_config(&app);
        let mut updated = false;
        for user_id in to_fetch {
            if let Some(bytes) = fetch_avatar_png(&app, &net, user_id) {
                if store_avatar(&app, &dir, user_id, &bytes).is_some() {
                    updated = true;
                }
            }
            let state = app.state::<Accounts>();
            crate::lock(&state.avatar_inflight).remove(&user_id);
        }
        if updated {
            notify_changed(&app);
        }
    });
}

fn upsert_account(
    vault: &mut AccountVault,
    profile: VerifiedProfile,
    cookie: String,
    note: Option<&str>,
    group: Option<&str>,
    set_default: bool,
    now_iso: String,
) -> Result<StoredAccount, String> {
    let clean_note = note.map(|s| sanitize_label(s, MAX_NOTE_CHARS));
    let clean_group = group.map(|s| sanitize_label(s, MAX_GROUP_CHARS));

    if let Some(existing) = vault
        .accounts
        .iter_mut()
        .find(|acc| acc.user_id == profile.user_id)
    {
        existing.username = profile.username;
        existing.display_name = profile.display_name;
        existing.cookie = cookie;
        existing.status = AccountStatus::Valid;
        existing.status_message.clear();
        existing.last_verified_at = Some(now_iso);
        if let Some(n) = clean_note.filter(|s| !s.is_empty()) {
            existing.note = n;
        }
        if let Some(g) = clean_group.filter(|s| !s.is_empty()) {
            existing.group = g;
        }
        let id = existing.id.clone();
        let snapshot = existing.clone();
        if set_default {
            vault.default_id = Some(id);
        }
        return Ok(snapshot);
    }

    if vault.accounts.len() >= MAX_ACCOUNTS {
        return Err(format!("最多只能保存 {MAX_ACCOUNTS} 个启动账号"));
    }
    let id = account_id_for_user(profile.user_id);
    let stored = StoredAccount {
        id: id.clone(),
        user_id: profile.user_id,
        username: profile.username,
        display_name: profile.display_name,
        note: clean_note.unwrap_or_default(),
        group: clean_group.unwrap_or_default(),
        cookie,
        status: AccountStatus::Valid,
        status_message: String::new(),
        last_verified_at: Some(now_iso),
        last_used_at: None,
    };
    vault.accounts.push(stored.clone());
    if set_default || vault.default_id.is_none() {
        vault.default_id = Some(id);
    }
    Ok(stored)
}

fn summarize_vault(app: &AppHandle, dir: &Path, vault: &AccountVault) -> Vec<AccountSummary> {
    let state = app.state::<Accounts>();
    let mut cache = crate::lock(&state.avatars);
    let default_id = vault.default_id.as_deref();
    vault
        .accounts
        .iter()
        .map(|acc| {
            let avatar = cache.get(acc.user_id).or_else(|| {
                let from_disk = load_avatar_from_disk(dir, acc.user_id)?;
                cache.insert(acc.user_id, from_disk.clone());
                Some(from_disk)
            });
            acc.summary(default_id, avatar)
        })
        .collect()
}

fn notify_changed(app: &AppHandle) {
    let _ = app.emit_to("main", "flowstrap:accounts-changed", ());
}

pub(crate) fn has_account(app: &AppHandle, id: &str) -> Result<bool, String> {
    let state = app.state::<Accounts>();
    let _guard = crate::lock(&state.vault_lock);
    let path = vault_path(&accounts_dir(app)?);
    let vault = load_vault(&path)?;
    Ok(vault.accounts.iter().any(|acc| acc.id == id))
}

pub(crate) fn get_cookie(app: &AppHandle, id: &str) -> Result<String, String> {
    let state = app.state::<Accounts>();
    let _guard = crate::lock(&state.vault_lock);
    let path = vault_path(&accounts_dir(app)?);
    let vault = load_vault(&path)?;
    let acc = vault
        .accounts
        .iter()
        .find(|acc| acc.id == id)
        .ok_or("所选的关联启动账号已不存在，请重新配置")?;
    if acc.cookie.is_empty() {
        return Err("关联启动账号缺少凭据，请重新登录".into());
    }
    Ok(acc.cookie.clone())
}

pub(crate) fn save_cookie_and_notify(
    app: &AppHandle,
    raw_cookie: String,
    note: Option<String>,
    group: Option<String>,
    set_default: bool,
) -> Result<AccountSummary, String> {
    let cookie = validate_cookie(&raw_cookie)?;
    let net = crate::launcher_network_config(app);
    let profile = match verify_cookie(app, &net, &cookie) {
        Ok(profile) => profile,
        Err(VerifyError::Expired(msg)) => return Err(msg.into()),
        Err(VerifyError::Transient(msg)) => return Err(msg),
    };
    let avatar_bytes = fetch_avatar_png(app, &net, profile.user_id);
    let avatar_url = avatar_bytes.as_deref().and_then(encode_png_data_url);
    let now_iso = Utc::now().to_rfc3339();
    let state = app.state::<Accounts>();
    let dir = accounts_dir(app)?;
    let summary = {
        let _guard = crate::lock(&state.vault_lock);
        let path = vault_path(&dir);
        let mut vault = load_vault(&path)?;
        let stored = upsert_account(
            &mut vault,
            profile,
            cookie,
            note.as_deref(),
            group.as_deref(),
            set_default,
            now_iso,
        )?;
        save_vault(&path, &vault)?;
        stored.summary(vault.default_id.as_deref(), avatar_url)
    };
    if let Some(bytes) = avatar_bytes {
        let _ = store_avatar(app, &dir, summary.user_id, &bytes);
    }
    notify_changed(app);
    Ok(summary)
}

fn percent_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 2);
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn is_valid_place_id(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|b| b.is_ascii_digit())
        && value.parse::<u64>().is_ok_and(|n| n > 0 && n.to_string() == value)
}

fn is_valid_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

fn parse_rejoin_uri(raw: &str) -> Result<(String, Option<String>), String> {
    let query = raw
        .split_once('?')
        .map(|(_, q)| q)
        .ok_or("重连链接缺少参数")?;
    let mut place_id = None;
    let mut job_id = None;
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        if k.eq_ignore_ascii_case("placeid") {
            if !is_valid_place_id(v) {
                return Err("重连链接的 Place ID 无效".into());
            }
            place_id = Some(v.to_string());
        } else if k.eq_ignore_ascii_case("gameinstanceid") {
            if !is_valid_uuid(v) {
                return Err("重连链接的房间 ID 无效".into());
            }
            job_id = Some(v.to_string());
        }
    }
    let place = place_id.ok_or("重连链接缺少 Place ID")?;
    Ok((place, job_id))
}

fn build_launch_uri(
    ticket: &str,
    place_id: Option<&str>,
    rejoin_uri: Option<&str>,
    channel: &str,
    now_ms: u128,
    tracker_id: u64,
) -> Result<String, String> {
    let clean_ticket = validate_ticket(ticket)?;
    let clean_channel: String = channel
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(32)
        .collect();
    // Production LIVE must omit `+channel:...`; passing `+channel:LIVE` makes
    // Roblox Player query `/bucket/live/*.dcz` on clientsettingscdn and fail with HTTP 403.
    let channel_segment = if clean_channel.is_empty()
        || clean_channel.eq_ignore_ascii_case("live")
        || clean_channel.eq_ignore_ascii_case("production")
    {
        String::new()
    } else {
        format!("+channel:{clean_channel}")
    };

    if let Some(uri) = rejoin_uri {
        let (place, job) = parse_rejoin_uri(uri)?;
        let launcher_url = match job {
            Some(job_id) => format!(
                "https://www.roblox.com/Game/PlaceLauncher.ashx?request=RequestGameJob&browserTrackerId={tracker_id}&placeId={place}&gameId={job_id}&isPlayTogetherGame=false"
            ),
            None => format!(
                "https://www.roblox.com/Game/PlaceLauncher.ashx?request=RequestGame&browserTrackerId={tracker_id}&placeId={place}&isPlayTogetherGame=false"
            ),
        };
        return Ok(format!(
            "roblox-player:1+launchmode:play+gameinfo:{clean_ticket}+launchtime:{now_ms}+placelauncherurl:{}+browsertrackerid:{tracker_id}+robloxLocale:zh_cn+gameLocale:zh_cn{channel_segment}+LaunchExp:InApp",
            percent_encode(&launcher_url)
        ));
    }

    if let Some(place) = place_id.filter(|s| !s.is_empty()) {
        if !is_valid_place_id(place) {
            return Err("Place ID 无效".into());
        }
        let launcher_url = format!(
            "https://www.roblox.com/Game/PlaceLauncher.ashx?request=RequestGame&browserTrackerId={tracker_id}&placeId={place}&isPlayTogetherGame=false"
        );
        return Ok(format!(
            "roblox-player:1+launchmode:play+gameinfo:{clean_ticket}+launchtime:{now_ms}+placelauncherurl:{}+browsertrackerid:{tracker_id}+robloxLocale:zh_cn+gameLocale:zh_cn{channel_segment}+LaunchExp:InApp",
            percent_encode(&launcher_url)
        ));
    }

    Ok(format!(
        "roblox-player:1+launchmode:app+gameinfo:{clean_ticket}+launchtime:{now_ms}+browsertrackerid:{tracker_id}+robloxLocale:zh_cn+gameLocale:zh_cn{channel_segment}+LaunchExp:InApp"
    ))
}

fn request_auth_ticket_on_client(
    client: &Client,
    cookie_header: &str,
) -> Result<String, TicketRouteError> {
    let mut csrf: Option<String> = None;
    for attempt in 0..3 {
        let mut req = client
            .post("https://auth.roblox.com/v1/authentication-ticket")
            .header(COOKIE, cookie_header)
            .header(REFERER, "https://www.roblox.com/")
            .header(ORIGIN, "https://www.roblox.com")
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json")
            .body("{}");
        if let Some(ref token) = csrf {
            req = req.header("x-csrf-token", token);
        }
        let resp = req
            .send()
            .map_err(|err| TicketRouteError::Network(http_error_reason(&err).to_string()))?;
        let status = resp.status();
        let next_csrf = resp
            .headers()
            .get("x-csrf-token")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let has_challenge = resp.headers().contains_key("rblx-challenge-id");
        if status == StatusCode::UNAUTHORIZED {
            return Err(TicketRouteError::Expired(
                "账号登录已失效，请重新登录或更新凭据",
            ));
        }
        if status == StatusCode::FORBIDDEN && attempt < 2 {
            if let Some(token) = next_csrf.filter(|t| csrf.as_deref() != Some(t.as_str())) {
                csrf = Some(token);
                continue;
            }
        }
        if status == StatusCode::FORBIDDEN {
            return Err(if has_challenge {
                TicketRouteError::Challenge
            } else {
                TicketRouteError::Forbidden
            });
        }
        if !status.is_success() {
            return Err(TicketRouteError::Status(status));
        }
        let ticket = resp
            .headers()
            .get("rbx-authentication-ticket")
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| TicketRouteError::Other("Roblox 未返回启动票据".into()))?;
        return validate_ticket(ticket).map_err(TicketRouteError::Other);
    }
    Err(TicketRouteError::Forbidden)
}

enum TicketRouteError {
    Expired(&'static str),
    Challenge,
    Forbidden,
    Status(StatusCode),
    Network(String),
    Other(String),
}

fn fetch_auth_ticket(
    app: &AppHandle,
    net: &crate::relay::NetworkConfig,
    cookie: &str,
) -> Result<String, VerifyError> {
    let cookie_header = format!(".ROBLOSECURITY={cookie}");
    let routes = resolve_account_routes(app, net, true);
    let mut saw_challenge = false;
    let mut saw_forbidden = false;
    let mut last_error: Option<String> = None;
    let mut tried = Vec::with_capacity(routes.len());

    for route in &routes {
        tried.push(route.label());
        let client = match client_for_route(app, route, 12) {
            Ok(client) => client,
            Err(err) => {
                last_error = Some(err);
                continue;
            }
        };
        match request_auth_ticket_on_client(&client, &cookie_header) {
            Ok(ticket) => return Ok(ticket),
            Err(TicketRouteError::Expired(msg)) => return Err(VerifyError::Expired(msg)),
            Err(TicketRouteError::Challenge) => {
                saw_challenge = true;
            }
            Err(TicketRouteError::Forbidden) => {
                saw_forbidden = true;
            }
            Err(TicketRouteError::Status(status)) => {
                last_error = Some(format!("获取启动票据失败：HTTP {status}"));
            }
            Err(TicketRouteError::Network(reason)) => {
                last_error = Some(format!("连接 Roblox 接口失败（{reason}）"));
            }
            Err(TicketRouteError::Other(msg)) => {
                last_error = Some(msg);
            }
        }
    }

    let summary = tried.join(" → ");
    if saw_challenge {
        return Err(VerifyError::Transient(format!(
            "Roblox 触发了安全验证（Challenge），请通过官方登录窗口重新登录该账号（已尝试：{summary}）"
        )));
    }
    if saw_forbidden {
        return Err(VerifyError::Transient(format!(
            "获取启动票据失败：HTTP 403 Forbidden（已尝试：{summary}；请确认加速器已加速 Roblox，或重新登录该账号）"
        )));
    }
    Err(VerifyError::Transient(
        last_error.unwrap_or_else(|| format!("获取启动票据失败（已尝试：{summary}）")),
    ))
}

fn mark_expired(app: &AppHandle, account_id: &str, msg: &str) {
    let state = app.state::<Accounts>();
    let _guard = crate::lock(&state.vault_lock);
    let Ok(dir) = accounts_dir(app) else { return };
    let path = vault_path(&dir);
    let Ok(mut vault) = load_vault(&path) else {
        return;
    };
    if let Some(acc) = vault.accounts.iter_mut().find(|a| a.id == account_id) {
        acc.status = AccountStatus::Expired;
        acc.status_message = msg.to_string();
        let _ = save_vault(&path, &vault);
        drop(_guard);
        notify_changed(app);
    }
}

pub(crate) fn issue_launch_uri(
    app: &AppHandle,
    account_id: &str,
    place_id: Option<&str>,
    rejoin_uri: Option<&str>,
    channel: &str,
    net: &crate::relay::NetworkConfig,
) -> Result<String, String> {
    let cookie = get_cookie(app, account_id)?;
    let ticket = match fetch_auth_ticket(app, net, &cookie) {
        Ok(ticket) => ticket,
        Err(VerifyError::Expired(msg)) => {
            mark_expired(app, account_id, msg);
            return Err(msg.into());
        }
        Err(VerifyError::Transient(msg)) => return Err(msg),
    };
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let seq = TRACKER_SEQ.fetch_add(1, Ordering::Relaxed);
    let tracker_id = ((now_ms as u64) % 900_000_000_000) + 100_000_000_000 + seq;
    let uri = build_launch_uri(&ticket, place_id, rejoin_uri, channel, now_ms, tracker_id)?;

    // Record last_used_at without failing the launch if writing metadata fails.
    let state = app.state::<Accounts>();
    if let Ok(_guard) = state.vault_lock.lock() {
        if let Ok(dir) = accounts_dir(app) {
            let path = vault_path(&dir);
            if let Ok(mut vault) = load_vault(&path) {
                if let Some(acc) = vault.accounts.iter_mut().find(|a| a.id == account_id) {
                    acc.last_used_at = Some(Utc::now().to_rfc3339());
                    acc.status = AccountStatus::Valid;
                    acc.status_message.clear();
                    let _ = save_vault(&path, &vault);
                }
            }
        }
    }
    notify_changed(app);
    Ok(uri)
}

#[tauri::command]
pub async fn accounts_list(app: AppHandle) -> Result<Vec<AccountSummary>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Accounts>();
        let dir = accounts_dir(&app)?;
        let list = {
            let _guard = crate::lock(&state.vault_lock);
            let path = vault_path(&dir);
            let vault = load_vault(&path)?;
            summarize_vault(&app, &dir, &vault)
        };
        let missing: Vec<u64> = list
            .iter()
            .filter(|acc| acc.avatar.is_none())
            .map(|acc| acc.user_id)
            .collect();
        if !missing.is_empty() {
            spawn_missing_avatar_fetch(app.clone(), dir, missing);
        }
        Ok(list)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn accounts_add_cookie(
    app: AppHandle,
    cookie: String,
    note: Option<String>,
    group: Option<String>,
    set_default: bool,
) -> Result<AccountSummary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        save_cookie_and_notify(&app, cookie, note, group, set_default)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn accounts_update_meta(
    app: AppHandle,
    id: String,
    note: String,
    group: String,
) -> Result<AccountSummary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Accounts>();
        let summary = {
            let _guard = crate::lock(&state.vault_lock);
            let path = vault_path(&accounts_dir(&app)?);
            let mut vault = load_vault(&path)?;
            let default_id = vault.default_id.clone();
            let acc = vault
                .accounts
                .iter_mut()
                .find(|a| a.id == id)
                .ok_or("未找到该启动账号")?;
            acc.note = sanitize_label(&note, MAX_NOTE_CHARS);
            acc.group = sanitize_label(&group, MAX_GROUP_CHARS);
            let avatar = crate::lock(&state.avatars).get(acc.user_id);
            let summary = acc.summary(default_id.as_deref(), avatar);
            save_vault(&path, &vault)?;
            summary
        };
        notify_changed(&app);
        Ok(summary)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn accounts_set_default(
    app: AppHandle,
    id: Option<String>,
) -> Result<Vec<AccountSummary>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Accounts>();
        let list = {
            let _guard = crate::lock(&state.vault_lock);
            let dir = accounts_dir(&app)?;
            let path = vault_path(&dir);
            let mut vault = load_vault(&path)?;
            match id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(target) => {
                    if !vault.accounts.iter().any(|a| a.id == target) {
                        return Err("未找到该启动账号".into());
                    }
                    vault.default_id = Some(target.to_string());
                }
                None => vault.default_id = None,
            }
            save_vault(&path, &vault)?;
            summarize_vault(&app, &dir, &vault)
        };
        notify_changed(&app);
        Ok(list)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn accounts_refresh(
    app: AppHandle,
    id: Option<String>,
) -> Result<Vec<AccountSummary>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Accounts>();
        let dir = accounts_dir(&app)?;
        let targets: Vec<(String, u64, String)> = {
            let _guard = crate::lock(&state.vault_lock);
            let path = vault_path(&dir);
            let vault = load_vault(&path)?;
            let filter = id.as_deref().map(str::trim).filter(|s| !s.is_empty());
            vault
                .accounts
                .iter()
                .filter(|acc| filter.is_none_or(|f| acc.id == f))
                .map(|acc| (acc.id.clone(), acc.user_id, acc.cookie.clone()))
                .collect()
        };
        if targets.is_empty() && id.as_deref().is_some_and(|s| !s.trim().is_empty()) {
            return Err("未找到该启动账号".into());
        }

        let net = crate::launcher_network_config(&app);
        let mut updates = Vec::with_capacity(targets.len());
        for (acc_id, user_id, cookie) in targets {
            let verified = verify_cookie(&app, &net, &cookie);
            let avatar_bytes = fetch_avatar_png(&app, &net, user_id);
            updates.push((acc_id, user_id, verified, avatar_bytes));
        }

        let list = {
            let _guard = crate::lock(&state.vault_lock);
            let path = vault_path(&dir);
            let mut vault = load_vault(&path)?;
            let now_iso = Utc::now().to_rfc3339();
            for (acc_id, user_id, result, avatar_bytes) in updates {
                if let Some(bytes) = avatar_bytes {
                    let _ = store_avatar(&app, &dir, user_id, &bytes);
                }
                if let Some(acc) = vault.accounts.iter_mut().find(|a| a.id == acc_id) {
                    match result {
                        Ok(profile) => {
                            acc.username = profile.username;
                            acc.display_name = profile.display_name;
                            acc.status = AccountStatus::Valid;
                            acc.status_message.clear();
                            acc.last_verified_at = Some(now_iso.clone());
                        }
                        Err(VerifyError::Expired(msg)) => {
                            acc.status = AccountStatus::Expired;
                            acc.status_message = msg.to_string();
                            acc.last_verified_at = Some(now_iso.clone());
                        }
                        Err(VerifyError::Transient(msg)) => {
                            acc.status = AccountStatus::Error;
                            acc.status_message = msg;
                        }
                    }
                }
            }
            save_vault(&path, &vault)?;
            summarize_vault(&app, &dir, &vault)
        };
        notify_changed(&app);
        Ok(list)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn accounts_remove(app: AppHandle, id: String) -> Result<Vec<AccountSummary>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Accounts>();
        let list = {
            let _guard = crate::lock(&state.vault_lock);
            let dir = accounts_dir(&app)?;
            let path = vault_path(&dir);
            let mut vault = load_vault(&path)?;
            let Some(pos) = vault.accounts.iter().position(|a| a.id == id) else {
                return Err("未找到该启动账号".into());
            };
            let removed = vault.accounts.remove(pos);
            crate::lock(&state.avatars).remove(removed.user_id);
            remove_avatar_from_disk(&dir, removed.user_id);
            if vault.default_id.as_deref() == Some(removed.id.as_str()) {
                vault.default_id = vault.accounts.first().map(|a| a.id.clone());
            }
            save_vault(&path, &vault)?;
            summarize_vault(&app, &dir, &vault)
        };
        notify_changed(&app);
        Ok(list)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn accounts_open_login(app: AppHandle) -> Result<(), String> {
    login::open_login_window(app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_validation_strips_prefix_and_rejects_bad_values() {
        assert_eq!(validate_cookie("abc_123").unwrap(), "abc_123");
        assert_eq!(
            validate_cookie("  .ROBLOSECURITY=token.val  ").unwrap(),
            "token.val"
        );
        assert_eq!(validate_cookie(" \"quoted_token\" ").unwrap(), "quoted_token");
        assert!(validate_cookie("").is_err());
        assert!(validate_cookie("a; b=c").is_err());
        assert!(validate_cookie("has space").is_err());
        assert!(validate_cookie("非ASCII").is_err());
        assert!(validate_cookie(&"x".repeat(MAX_COOKIE_LEN + 1)).is_err());
    }

    #[test]
    fn proxy_parser_handles_common_windows_formats() {
        assert_eq!(
            parse_windows_proxy_server("127.0.0.1:7890").as_deref(),
            Some("http://127.0.0.1:7890/")
        );
        assert_eq!(
            parse_windows_proxy_server("http=127.0.0.1:7890;https=127.0.0.1:7891").as_deref(),
            Some("http://127.0.0.1:7891/")
        );
        assert_eq!(parse_windows_proxy_server("socks=127.0.0.1:1080"), None);
        assert_eq!(parse_windows_proxy_server("bad value\n123"), None);
    }

    #[test]
    fn upsert_dedupes_user_and_preserves_metadata_and_summary_omits_cookie() {
        let mut vault = AccountVault::default();
        let profile = VerifiedProfile {
            user_id: 42,
            username: "alice".into(),
            display_name: "Alice".into(),
        };
        let first = upsert_account(
            &mut vault,
            profile.clone(),
            "secret-one".into(),
            Some("主号"),
            Some("日常"),
            true,
            "2026-12-24T00:00:00Z".into(),
        )
        .unwrap();
        assert_eq!(vault.accounts.len(), 1);
        assert_eq!(vault.default_id.as_deref(), Some(first.id.as_str()));

        let updated = upsert_account(
            &mut vault,
            VerifiedProfile {
                display_name: "Alice New".into(),
                ..profile
            },
            "secret-two".into(),
            None,
            None,
            false,
            "2026-12-24T01:00:00Z".into(),
        )
        .unwrap();
        assert_eq!(vault.accounts.len(), 1);
        assert_eq!(updated.note, "主号");
        assert_eq!(updated.group, "日常");
        assert_eq!(updated.cookie, "secret-two");
        assert_eq!(updated.display_name, "Alice New");
        assert_eq!(vault.default_id.as_deref(), Some(first.id.as_str()));

        let summary_json = serde_json::to_string(&updated.summary(vault.default_id.as_deref(), None)).unwrap();
        assert!(!summary_json.contains("secret-two"));
        assert!(!summary_json.contains("cookie"));
        assert!(summary_json.contains("\"isDefault\":true"));
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_vault_roundtrip_hides_plaintext() {
        let dir = tempfile::tempdir().unwrap();
        let path = vault_path(dir.path());
        let mut vault = AccountVault::default();
        upsert_account(
            &mut vault,
            VerifiedProfile {
                user_id: 1001,
                username: "bob".into(),
                display_name: "Bob".into(),
            },
            "test-dpapi-secret-value".into(),
            Some("小号"),
            None,
            true,
            "2026-12-24T00:00:00Z".into(),
        )
        .unwrap();
        save_vault(&path, &vault).unwrap();
        let raw = std::fs::read(&path).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("test-dpapi-secret-value"));
        let loaded = load_vault(&path).unwrap();
        assert_eq!(loaded.accounts.len(), 1);
        assert_eq!(loaded.accounts[0].cookie, "test-dpapi-secret-value");
    }

    #[test]
    fn sanitize_and_avatar_validation() {
        assert_eq!(sanitize_label("  abc\0def  ", 4), "abcd");
        let ok = serde_json::json!({
            "data": [{
                "targetId": 7,
                "state": "Completed",
                "imageUrl": "https://tr.rbxcdn.com/30DAY-AvatarHeadshot/150/150/AvatarHeadshot/Png/noFilter"
            }]
        });
        assert!(parse_avatar_url(&ok, 7).is_some());
        let root_domain = serde_json::json!({
            "data": [{
                "targetId": 7,
                "state": "Completed",
                "imageUrl": "https://rbxcdn.com/avatar.png"
            }]
        });
        assert!(parse_avatar_url(&root_domain, 7).is_some());
        let pending = serde_json::json!({
            "data": [{ "targetId": 7, "state": "Pending", "imageUrl": "" }]
        });
        assert!(matches!(parse_avatar_lookup(&pending, 7), AvatarLookup::Pending));
        let bad_host = serde_json::json!({
            "data": [{ "targetId": 7, "state": "Completed", "imageUrl": "https://evil.example/a.png" }]
        });
        assert!(parse_avatar_url(&bad_host, 7).is_none());
        let png = b"\x89PNG\r\n\x1a\n1234";
        assert!(encode_png_data_url(png).unwrap().starts_with("data:image/png;base64,"));
        assert!(encode_png_data_url(b"<svg></svg>").is_none());

        let tmp = tempfile::tempdir().unwrap();
        save_avatar_to_disk(tmp.path(), 7, png);
        assert!(load_avatar_from_disk(tmp.path(), 7).unwrap().starts_with("data:image/png;base64,"));
        save_avatar_to_disk(tmp.path(), 8, b"<svg></svg>");
        assert!(load_avatar_from_disk(tmp.path(), 8).is_none());
        remove_avatar_from_disk(tmp.path(), 7);
        assert!(load_avatar_from_disk(tmp.path(), 7).is_none());
    }

    #[test]
    fn launch_uri_formats_home_place_and_rejoin() {
        let home = build_launch_uri("TICKET_123", None, None, "LIVE", 1000, 2000).unwrap();
        assert!(home.starts_with("roblox-player:1+launchmode:app+gameinfo:TICKET_123+"));
        assert!(!home.contains("placelauncherurl"));
        assert!(!home.contains("+channel:"));

        let play = build_launch_uri("TICKET_123", Some("6516141723"), None, "LIVE", 1000, 2000).unwrap();
        assert!(play.starts_with("roblox-player:1+launchmode:play+gameinfo:TICKET_123+"));
        assert!(play.contains("RequestGame"));
        assert!(play.contains("6516141723"));
        assert!(!play.contains("+channel:"));

        let rejoin = build_launch_uri(
            "TICKET_123",
            None,
            Some("roblox://experiences/start?placeId=6516141723&gameInstanceId=11111111-2222-3333-4444-555555555555"),
            "zlive",
            1000,
            2000,
        )
        .unwrap();
        assert!(rejoin.contains("RequestGameJob"));
        assert!(rejoin.contains("+channel:zlive+"));
        assert!(build_launch_uri("bad ticket", None, None, "LIVE", 1000, 2000).is_err());
        assert!(build_launch_uri("TICKET", Some("not-a-number"), None, "LIVE", 1000, 2000).is_err());
    }
}
