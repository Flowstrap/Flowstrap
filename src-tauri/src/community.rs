//! Read-only discovery. Only packages returned by a successful lookup can be installed.
use super::*;
use reqwest::Url;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    io::{Cursor, Read},
    net::{IpAddr, ToSocketAddrs},
};

const BLOX: &str = "selvoxel/corestrap";
const SKY: &str = "purplesstrat/skyboxes";
const GAMEBANANA: &str = "gamebanana/roblox";
const GAMEBANANA_GAME_ID: u64 = 2879;
const MAX_DOWNLOAD: u64 = 64 << 20;
const MAX_THUMBNAIL: u64 = 4 << 20;
const MAX_FILE: u64 = 32 << 20;
const MAX_TOTAL: u64 = 256 << 20;
const MAX_FILES: usize = 2048;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Receipt {
    pub name: String,
    pub source: String,
    pub id: String,
    pub version: String,
    digest: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewImage {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

#[derive(Clone, PartialEq)]
enum PreviewTarget {
    GameBanana(Url),
    GithubBlob { repo_id: u64, sha: String },
    Https(Url),
}

#[derive(Default)]
struct Gallery {
    thumb: Option<PreviewImage>,
    images: Vec<PreviewImage>,
    targets: BTreeMap<String, PreviewTarget>,
}
impl Gallery {
    fn add(
        &mut self,
        thumb: bool,
        target: PreviewTarget,
        caption: Option<String>,
        width: Option<u32>,
        height: Option<u32>,
    ) {
        let id = if thumb {
            "thumb".into()
        } else {
            format!("img-{}", self.images.len())
        };
        self.targets.insert(id.clone(), target);
        let image = PreviewImage {
            id,
            caption,
            width,
            height,
        };
        if thumb {
            self.thumb = Some(image)
        } else {
            self.images.push(image)
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    source: String,
    id: String,
    name: String,
    description: String,
    author: String,
    category: String,
    version: String,
    size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thumbnail: Option<PreviewImage>,
    previews: Vec<PreviewImage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    likes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    views: Option<u64>,
    #[serde(skip)]
    preview_targets: BTreeMap<String, PreviewTarget>,
    payload: Payload,
    update: bool,
}
#[derive(Clone)]
enum Payload {
    Github(BTreeMap<String, String>), // fixed Player path -> Git blob id
    Zip { url: Url, sha256: String },
    GameBanana { mod_id: u64, profile_url: String },
}

// Expose the review information, not a client-editable installation plan.
impl Serialize for Payload {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Github(blobs) => json!({"paths": blobs.keys().collect::<Vec<_>>() }),
            Self::Zip { url, sha256 } => json!({"host":url.host_str(), "sha256":sha256}),
            Self::GameBanana {
                mod_id,
                profile_url,
            } => {
                json!({"host": "gamebanana.com", "modId": mod_id, "profileUrl": profile_url})
            }
        }
        .serialize(serializer)
    }
}

#[derive(Default)]
pub struct Catalog {
    packages: Mutex<BTreeMap<String, Vec<Package>>>,
    thumbs: Mutex<ThumbCache>,
}
#[derive(Default)]
struct ThumbCache {
    map: HashMap<String, (PreviewTarget, String)>,
    order: VecDeque<String>,
}
impl ThumbCache {
    fn insert(&mut self, key: String, target: PreviewTarget, data: String) {
        if !self.map.contains_key(&key) {
            if self.order.len() >= 160 {
                if let Some(old) = self.order.pop_front() {
                    self.map.remove(&old);
                }
            }
            self.order.push_back(key.clone());
        }
        self.map.insert(key, (target, data));
    }
}
fn detect_image_mime(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        b if b.starts_with(b"\x89PNG\r\n\x1a\n") => Some("image/png"),
        b if b.starts_with(b"\xff\xd8\xff") => Some("image/jpeg"),
        b if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") => Some("image/webp"),
        b if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") => Some("image/gif"),
        _ => None,
    }
}
#[tauri::command]
pub async fn fetch_mod_thumbnail(
    app: AppHandle,
    source: String,
    id: String,
    preview_id: String,
) -> Result<String, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Catalog>();
        let target = lock(&state.packages)
            .get(&source)
            .and_then(|ps| ps.iter().find(|p| p.id == id))
            .and_then(|p| p.preview_targets.get(&preview_id))
            .cloned()
            .ok_or("预览图不存在")?;
        let key = format!("{source}\0{id}\0{preview_id}");
        if let Some((old, data)) = lock(&state.thumbs).map.get(&key) {
            if old == &target {
                return Ok(data.clone());
            }
        }
        let bytes = match &target {
            PreviewTarget::GameBanana(url) => download_gamebanana(url, MAX_THUMBNAIL)?,
            PreviewTarget::GithubBlob { repo_id, sha } => {
                let url = checked_url(&format!(
                    "https://api.github.com/repositories/{repo_id}/git/blobs/{sha}"
                ))?;
                download_accelerated(&url, MAX_THUMBNAIL, |bytes| verify_blob(bytes, sha))?
            }
            PreviewTarget::Https(url) => download_progress(url, MAX_THUMBNAIL, &mut |_, _| {})?,
        };
        let mime = detect_image_mime(&bytes).ok_or("不支持的预览图片格式")?;
        let data = format!("data:{mime};base64,{}", STANDARD.encode(&bytes));
        lock(&state.thumbs).insert(key, target, data.clone());
        Ok(data)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageDetails {
    pub description: Option<String>,
    pub size: Option<u64>,
    pub file_name: Option<String>,
    pub download_count: Option<u64>,
    pub previews: Vec<PreviewImage>,
}

fn strip_html_text(raw: &str) -> String {
    let mut plain = String::new();
    let mut rest = raw;
    while let Some((text, tail)) = rest.split_once('<') {
        plain.push_str(text);
        let Some((tag, next)) = tail.split_once('>') else {
            rest = "";
            break;
        };
        let name = tag
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_end_matches('/')
            .to_ascii_lowercase();
        if matches!(
            name.as_str(),
            "br" | "/p"
                | "/li"
                | "/div"
                | "/h1"
                | "/h2"
                | "/h3"
                | "/h4"
                | "/h5"
                | "/h6"
                | "/tr"
                | "/blockquote"
                | "/pre"
        ) {
            plain.push('\n')
        }
        rest = next;
    }
    plain.push_str(rest);
    let decoded = plain
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    let mut out = String::new();
    for line in decoded.lines() {
        let mut words = line.split_whitespace();
        if let Some(first) = words.next() {
            if !out.is_empty() {
                out.push('\n')
            }
            out.push_str(first);
            for word in words {
                out.push(' ');
                out.push_str(word)
            }
        }
    }
    out.chars().take(4000).collect::<String>().trim_end().into()
}

fn parse_gamebanana_details(bytes: &[u8]) -> Result<(PackageDetails, Gallery), String> {
    let profile: GbProfile =
        serde_json::from_slice(bytes).map_err(|_| "无法解析 GameBanana 资源详情")?;
    let file = select_gamebanana_zip_file(&profile.files);
    let g = gallery(profile.media);
    Ok((
        PackageDetails {
            description: profile
                .text
                .as_deref()
                .map(strip_html_text)
                .filter(|v| !v.is_empty()),
            size: file.map(|f| f.file_size).filter(|n| *n > 0),
            file_name: file.map(|f| f.file_name.clone()),
            download_count: file.and_then(|f| f.downloads),
            previews: g.images.clone(),
        },
        g,
    ))
}

#[tauri::command]
pub async fn fetch_mod_details(
    app: AppHandle,
    source: String,
    id: String,
) -> Result<PackageDetails, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Catalog>();
        let (mod_id, version) = {
            let packages = lock(&state.packages);
            let p = packages
                .get(&source)
                .and_then(|ps| ps.iter().find(|p| p.id == id))
                .ok_or("资源不存在")?;
            let Payload::GameBanana { mod_id, .. } = &p.payload else {
                return Ok(PackageDetails {
                    description: None,
                    size: p.size,
                    file_name: None,
                    download_count: None,
                    previews: p.previews.clone(),
                });
            };
            (*mod_id, p.version.clone())
        };
        let url = checked_url(&format!(
            "https://gamebanana.com/apiv11/Mod/{mod_id}/ProfilePage"
        ))?;
        let (mut details, mut g) = parse_gamebanana_details(&download_gamebanana(&url, 2 << 20)?)?;
        let mut packages = lock(&state.packages);
        let p = packages
            .get_mut(&source)
            .and_then(|ps| ps.iter_mut().find(|p| p.id == id && p.version == version))
            .ok_or("资源列表已更新，请重试")?;
        if !g.images.is_empty() {
            if let Some(thumb) = p.preview_targets.get("thumb") {
                g.targets.insert("thumb".into(), thumb.clone());
            }
            if p.thumbnail.is_none() {
                p.thumbnail = g.thumb
            }
            p.previews = g.images;
            p.preview_targets = g.targets;
        } else {
            details.previews = p.previews.clone()
        }
        p.size = details.size.or(p.size);
        details.size = p.size;
        Ok(details)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn folder(source: &str, id: &str) -> String {
    format!(
        "community-{}",
        &hash(format!("{source}\0{id}").as_bytes())[..32]
    )
}
fn valid_hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit())
}
pub fn managed(dir: &Path) -> bool {
    dir.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("community-"))
        .is_some_and(|suffix| valid_hex(suffix, 32))
}
fn public_ip(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v) => {
            let [a, b, ..] = v.octets();
            !v.is_private()
                && !v.is_loopback()
                && !v.is_link_local()
                && !v.is_documentation()
                && a != 0
                && a < 224
                && !(a == 100 && (64..128).contains(&b))
                && !(a == 198 && (18..=19).contains(&b))
                && !(a == 192 && b == 0)
        }
        IpAddr::V6(v) => {
            (v.segments()[0] & 0xe000) == 0x2000
                && v.segments()[0] != 0x2002
                && !(v.segments()[0] == 0x2001
                    && (v.segments()[1] < 0x200 || v.segments()[1] == 0xdb8))
        }
    }
}
fn checked_url(raw: &str) -> Result<Url, String> {
    let url = Url::parse(raw).map_err(|_| "清单或下载地址无效")?;
    let host = url.host_str().unwrap_or_default().trim_end_matches('.');
    if raw.len() > 2048
        || url.as_str().len() > 2048
        || url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
        || !host.contains('.')
        || host.ends_with(".local")
        || host.ends_with(".localhost")
        || host.parse::<IpAddr>().is_ok()
    {
        return Err("请使用公网 HTTPS 域名，不含凭据、片段或自定义端口".into());
    }
    Ok(url)
}

pub fn validate_settings(value: &Value) -> Result<(), String> {
    let sources = value["sources"].as_array().ok_or("Mod 清单源格式错误")?;
    if sources.len() > 8 || !value["autoCheck"].is_boolean() {
        return Err("Mod 设置无效，最多添加 8 个清单源".into());
    }
    let mut seen = HashSet::new();
    for source in sources {
        if !seen.insert(checked_url(source.as_str().ok_or("清单地址格式错误")?)?) {
            return Err("清单源重复".into());
        }
    }
    Ok(())
}

fn is_github_mirror_host(host: &str) -> bool {
    matches!(
        host.trim_end_matches('.').to_ascii_lowercase().as_str(),
        "dl.flowstrap.app"
            | "fastly.jsdelivr.net"
            | "cdn.jsdelivr.net"
            | "gh-proxy.org"
            | "cdn.gh-proxy.org"
            | "hk.gh-proxy.org"
    )
}

fn is_flowstrap_proxy_target(url: &Url) -> bool {
    let host = url
        .host_str()
        .unwrap_or_default()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let path = url.path();
    match host.as_str() {
        "github.com" => {
            path.starts_with("/Flowstrap/Flowstrap/releases/download/")
                || path.starts_with("/Flowstrap/Flowstrap-Mobile/releases/download/")
                || path.starts_with("/Flowstrap/Flowstrap/archive/")
                || path.starts_with("/Flowstrap/Flowstrap-Mobile/archive/")
        }
        "raw.githubusercontent.com" => {
            path.starts_with("/Flowstrap/Flowstrap/")
                || path.starts_with("/Flowstrap/Flowstrap-Mobile/")
                || path.starts_with("/klikos-modloader/marketplace/")
        }
        "api.github.com" => {
            path.starts_with("/repos/Flowstrap/Flowstrap/releases")
                || path.starts_with("/repos/Flowstrap/Flowstrap/actions/")
                || path.starts_with("/repos/Flowstrap/Flowstrap-Mobile/releases")
                || path.starts_with("/repos/Flowstrap/Flowstrap-Mobile/actions/")
                || path.starts_with("/repos/klikos-modloader/marketplace/git/trees/")
                || path.starts_with("/repos/klikos-modloader/marketplace/contents/")
                || path.starts_with("/repositories/520583586/git/")
                || path.starts_with("/repositories/1320240172/git/")
        }
        _ => false,
    }
}

fn flowstrap_proxy_url(url: &Url) -> Option<Url> {
    if !is_flowstrap_proxy_target(url) {
        return None;
    }
    let mut proxy = Url::parse("https://dl.flowstrap.app/api/proxy").ok()?;
    proxy.query_pairs_mut().append_pair("url", url.as_str());
    Some(proxy)
}

fn github_mirror_candidates(url: &Url) -> Vec<Url> {
    let host = url
        .host_str()
        .unwrap_or_default()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let mut routes = Vec::new();
    if let Some(proxy) = flowstrap_proxy_url(url) {
        routes.push(proxy);
    }
    let mut push = |raw: String| {
        if let Ok(parsed) = checked_url(&raw) {
            if !routes.contains(&parsed) {
                routes.push(parsed);
            }
        }
    };
    match host.as_str() {
        "raw.githubusercontent.com" => {
            let trimmed = url.path().trim_start_matches('/');
            let parts: Vec<&str> = trimmed.splitn(4, '/').collect();
            if url.query().is_none()
                && parts.len() == 4
                && parts[..3].iter().all(|p| !p.is_empty())
                && !parts[3].is_empty()
            {
                let (owner, repo, rev, rest) = (parts[0], parts[1], parts[2], parts[3]);
                push(format!(
                    "https://fastly.jsdelivr.net/gh/{owner}/{repo}@{rev}/{rest}"
                ));
                push(format!("https://gh-proxy.org/{url}"));
                push(format!(
                    "https://cdn.jsdelivr.net/gh/{owner}/{repo}@{rev}/{rest}"
                ));
                push(format!("https://cdn.gh-proxy.org/{url}"));
            } else {
                push(format!("https://gh-proxy.org/{url}"));
                push(format!("https://cdn.gh-proxy.org/{url}"));
            }
        }
        "api.github.com" => {
            push(format!("https://gh-proxy.org/{url}"));
            push(format!("https://hk.gh-proxy.org/{url}"));
        }
        "github.com" => {
            push(format!("https://gh-proxy.org/{url}"));
            push(format!("https://cdn.gh-proxy.org/{url}"));
        }
        _ => {}
    }
    if !routes.contains(url) {
        routes.push(url.clone());
    }
    routes
}

fn download_accelerated<T>(
    url: &Url,
    limit: u64,
    parse: impl Fn(Vec<u8>) -> Result<T, String>,
) -> Result<T, String> {
    download_accelerated_progress(url, limit, &mut |_, _| {}, parse)
}

fn download_accelerated_progress<T>(
    url: &Url,
    limit: u64,
    on_bytes: &mut dyn FnMut(u64, Option<u64>),
    parse: impl Fn(Vec<u8>) -> Result<T, String>,
) -> Result<T, String> {
    let mut last_err = None;
    for candidate in github_mirror_candidates(url) {
        match download_progress(&candidate, limit, on_bytes).and_then(&parse) {
            Ok(value) => return Ok(value),
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.unwrap_or_else(|| "下载失败".into()))
}

// Resolve once and pin the addresses for untrusted hosts. Do not follow redirects
// (including HTTP downgrades), use ambient credentials, or resolve again via a proxy.
fn download_progress(
    url: &Url,
    limit: u64,
    on_bytes: &mut dyn FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, String> {
    let host = url.host_str().ok_or("地址缺少域名")?;
    let addrs: Vec<_> = (host, 443)
        .to_socket_addrs()
        .map_err(|_| "无法解析域名")?
        .collect();
    if addrs.is_empty() || addrs.iter().any(|a| !public_ip(a.ip())) {
        return Err("拒绝非公网地址".into());
    }
    let client = Client::builder()
        .https_only(true)
        .no_proxy()
        .resolve_to_addrs(host, &addrs)
        .user_agent(concat!("Flowstrap/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(if limit <= 4 << 20 { 15 } else { 60 }))
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .get(url.clone())
        .header(
            "Accept",
            if (host == "api.github.com" || is_github_mirror_host(host))
                && url.path().contains("/git/blobs/")
            {
                "application/vnd.github.raw+json"
            } else {
                "*/*"
            },
        )
        .send()
        .map_err(|e| format!("{host} 请求失败：{}", e.without_url()))?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(format!("{host}：HTTP {}", response.status()));
    }
    let total = response.content_length();
    if total.is_some_and(|n| n > limit) {
        return Err("下载内容超出大小限制".into());
    }
    bounded_progress(response, limit, total, on_bytes)
}
fn bounded(reader: impl Read, limit: u64) -> Result<Vec<u8>, String> {
    bounded_progress(reader, limit, None, &mut |_, _| {})
}
fn bounded_progress(
    mut reader: impl Read,
    limit: u64,
    total: Option<u64>,
    on_bytes: &mut dyn FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    let mut buf = [0u8; 32768];
    let mut last_emit = 0u64;
    on_bytes(0, total);
    loop {
        let n = reader.read(&mut buf).map_err(io_error)?;
        if n == 0 {
            break;
        }
        if (data.len() as u64) + (n as u64) > limit {
            return Err("资源为空或超出大小限制".into());
        }
        data.extend_from_slice(&buf[..n]);
        let loaded = data.len() as u64;
        if loaded - last_emit >= 65536 {
            last_emit = loaded;
            on_bytes(loaded, total);
        }
    }
    if data.is_empty() {
        return Err("资源为空或超出大小限制".into());
    }
    on_bytes(data.len() as u64, total.or(Some(data.len() as u64)));
    Ok(data)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    schema_version: u32,
    mods: Vec<Entry>,
}
#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    thumbnail: Option<String>,
    #[serde(default)]
    previews: Vec<String>,
    id: String,
    name: String,
    version: String,
    category: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    description: String,
    url: String,
    sha256: String,
}
fn manifest(source: &str, bytes: &[u8]) -> Result<Vec<Package>, String> {
    let index: Index = serde_json::from_slice(bytes).map_err(|e| format!("清单解析失败：{e}"))?;
    if index.schema_version != 1 || index.mods.len() > 200 {
        return Err("需要版本 1 的清单，最多 200 个资源包".into());
    }
    let mut ids = HashSet::new();
    index
        .mods
        .into_iter()
        .map(|m| {
            if m.id.is_empty()
                || m.id.len() > 80
                || !m
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                || !ids.insert(m.id.clone())
                || m.name.trim().is_empty()
                || m.name.len() > 180
                || m.author.len() > 160
                || m.category.trim().is_empty()
                || m.category.len() > 60
                || m.description.len() > 4096
                || m.version.len() > 64
                || semver::Version::parse(&m.version).is_err()
                || !valid_hex(&m.sha256, 64)
            {
                return Err("清单条目无效，请检查 ID、名称、分类、语义版本和 SHA-256".into());
            }
            if m.previews.len() > 8 {
                return Err("预览图最多 8 张".into());
            }
            let mut g = Gallery::default();
            let mut urls = m
                .previews
                .iter()
                .map(|v| v.trim())
                .filter(|v| !v.is_empty())
                .map(checked_url)
                .collect::<Result<Vec<_>, _>>()?;
            if let Some(url) = m
                .thumbnail
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(checked_url)
                .transpose()?
                .or_else(|| urls.first().cloned())
            {
                if urls.is_empty() {
                    urls.push(url.clone())
                }
                g.add(true, PreviewTarget::Https(url), None, None, None);
                for u in urls {
                    g.add(false, PreviewTarget::Https(u), None, None, None)
                }
            }
            Ok(Package {
                thumbnail: g.thumb,
                previews: g.images,
                preview_targets: g.targets,
                likes: None,
                views: None,
                source: source.into(),
                id: m.id,
                name: m.name,
                description: m.description,
                author: m.author,
                category: m.category,
                version: m.version,
                size: None,
                update: false,
                payload: Payload::Zip {
                    url: checked_url(&m.url)?,
                    sha256: m.sha256.to_ascii_lowercase(),
                },
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct Tree {
    tree: Vec<Blob>,
    truncated: bool,
}
#[derive(Deserialize)]
struct Blob {
    path: String,
    mode: String,
    sha: String,
    size: Option<u64>,
}
fn github(source: &str, bytes: &[u8]) -> Result<Vec<Package>, String> {
    let tree: Tree = serde_json::from_slice(bytes).map_err(|_| "无法读取 GitHub 文件列表")?;
    if tree.truncated {
        return Err("GitHub 文件列表不完整".into());
    }
    let files: BTreeMap<_, _> = tree
        .tree
        .into_iter()
        .filter(|b| {
            b.mode == "100644"
                && valid_hex(&b.sha, 40)
                && b.size.is_some_and(|s| (1..=MAX_FILE).contains(&s))
        })
        .map(|b| (b.path.clone(), b))
        .collect();
    let mut packages = Vec::new();
    let mut add =
        |id: &str, name: &str, category: &str, desc: &str, paths: Vec<(String, String)>| {
            let mut blobs = BTreeMap::new();
            let mut size = 0;
            for (path, target) in paths {
                let Some(b) = files.get(&path) else { return };
                blobs.insert(target, b.sha.clone());
                size += b.size.unwrap();
            }
            if size > MAX_DOWNLOAD {
                return;
            }
            let version = hash(&serde_json::to_vec(&blobs).unwrap());
            let mut g = Gallery::default();
            if matches!(id, "cursor-2006" | "cursor-2013") {
                for (file, caption) in [
                    ("ArrowCursor.png", "默认指针"),
                    ("ArrowFarCursor.png", "悬停指针"),
                ] {
                    let sha =
                        blobs[&format!("content/textures/Cursors/KeyboardMouse/{file}")].clone();
                    let target = PreviewTarget::GithubBlob {
                        repo_id: repo_id(BLOX),
                        sha,
                    };
                    if g.thumb.is_none() {
                        g.add(true, target.clone(), None, None, None)
                    }
                    g.add(false, target, Some(caption.into()), None, None);
                }
            }
            packages.push(Package {
                thumbnail: g.thumb,
                previews: g.images,
                preview_targets: g.targets,
                likes: None,
                views: None,
                source: source.into(),
                id: id.into(),
                name: name.into(),
                category: category.into(),
                description: desc.into(),
                author: source.split('/').next().unwrap().into(),
                version,
                size: Some(size),
                payload: Payload::Github(blobs),
                update: false,
            });
        };
    if source == BLOX {
        for year in [2006, 2013] {
            add(
                &format!("cursor-{year}"),
                &format!("经典光标 · {year}"),
                "光标",
                "替换默认箭头和远距离指针。建议只启用一套光标。",
                ["ArrowCursor.png", "ArrowFarCursor.png"]
                    .map(|f| {
                        (
                            format!("Bloxstrap/Resources/Mods/Cursor/From{year}/{f}"),
                            format!("content/textures/Cursors/KeyboardMouse/{f}"),
                        )
                    })
                    .to_vec(),
            );
        }
        add(
            "sounds-classic",
            "经典角色音效",
            "音效",
            "将脚步、跳跃和起身动作换回旧版音效。",
            [
                ("OldWalk", "action_footsteps_plastic"),
                ("OldJump", "action_jump"),
                ("OldGetUp", "action_get_up"),
            ]
            .map(|(file, dest)| {
                (
                    format!("Bloxstrap/Resources/Mods/Sounds/{file}.mp3"),
                    format!("content/sounds/{dest}.mp3"),
                )
            })
            .to_vec(),
        );
    } else {
        for name in files
            .keys()
            .filter_map(|p| p.strip_suffix("/sky512_bk.tex"))
            .filter(|s| !s.is_empty() && !s.contains('/') && s.len() <= 100)
            .take(200)
        {
            add(
                name,
                name,
                "天空盒",
                "替换默认天空的六面贴图。使用自定义天空的体验可能不受影响。",
                ["bk", "dn", "ft", "lf", "rt", "up"]
                    .map(|side| {
                        (
                            format!("{name}/sky512_{side}.tex"),
                            format!("content/sky/sky512_{side}.tex"),
                        )
                    })
                    .to_vec(),
            );
        }
    }
    if packages.is_empty() {
        return Err("上游没有匹配的完整资源包".into());
    }
    Ok(packages)
}
fn repo_id(source: &str) -> u64 {
    if source == BLOX {
        520583586
    } else {
        1320240172
    }
}
fn is_gamebanana_host(host: &str) -> bool {
    let host = host.trim_end_matches('.');
    host.eq_ignore_ascii_case("gamebanana.com")
        || host.to_ascii_lowercase().ends_with(".gamebanana.com")
}

fn download_gamebanana(initial_url: &Url, limit: u64) -> Result<Vec<u8>, String> {
    download_gamebanana_progress(initial_url, limit, &mut |_, _| {})
}

fn download_gamebanana_progress(
    initial_url: &Url,
    limit: u64,
    on_bytes: &mut dyn FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, String> {
    let client = Client::builder()
        .https_only(true)
        .user_agent(concat!("Flowstrap/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(if limit <= 4 << 20 { 15 } else { 60 }))
        .build()
        .map_err(|e| e.to_string())?;

    let mut current = initial_url.clone();
    for _ in 0..=3 {
        let host = current.host_str().ok_or("地址缺少域名")?;
        if !is_gamebanana_host(host) {
            return Err("拒绝跳转到非 GameBanana 域名".into());
        }
        let response = client
            .get(current.clone())
            .header("Accept", "*/*")
            .send()
            .map_err(|e| format!("{host} 请求失败：{}", e.without_url()))?;
        if response.status().is_redirection() {
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or("GameBanana 重定向缺少目标地址")?;
            let next = current
                .join(location)
                .map_err(|_| "GameBanana 重定向地址无效")?;
            current = checked_url(next.as_str())?;
            continue;
        }
        if response.status() != reqwest::StatusCode::OK {
            return Err(format!("{host}：HTTP {}", response.status()));
        }
        let total = response.content_length();
        if total.is_some_and(|n| n > limit) {
            return Err("下载内容超出大小限制".into());
        }
        return bounded_progress(response, limit, total, on_bytes);
    }
    Err("GameBanana 重定向次数过多".into())
}

fn gamebanana_category(raw: &str, sub: &str) -> String {
    match sub.trim().to_ascii_lowercase().as_str() {
        "skybox" | "skyboxes" => return "天空盒".into(),
        "cursor" | "cursors" => return "光标".into(),
        "font" | "fonts" => return "字体".into(),
        "sound" | "sounds" | "audio" => return "音效".into(),
        _ => {}
    }
    match raw.trim().to_ascii_lowercase().as_str() {
        "textures" => "材质".into(),
        "guis" | "ui" => "界面".into(),
        "sounds" | "audio" => "音效".into(),
        "skyboxes" => "天空盒".into(),
        "game files" => "游戏资源".into(),
        "other/misc" | "misc" | "" => "其他".into(),
        _ => raw.trim().chars().take(40).collect(),
    }
}

#[derive(Deserialize)]
struct GbSubfeed {
    #[serde(rename = "_aRecords", default)]
    records: Vec<GbRecord>,
}

#[derive(Deserialize)]
struct GbRecord {
    #[serde(rename = "_tsDateModified", default)]
    modified: Option<u64>,
    #[serde(rename = "_bHasFiles", default)]
    has_files: Option<bool>,
    #[serde(rename = "_sInitialVisibility", default)]
    visibility: String,
    #[serde(rename = "_aSubCategory", default)]
    sub: Option<GbNamed>,
    #[serde(rename = "_nLikeCount", default)]
    likes: Option<u64>,
    #[serde(rename = "_nViewCount", default)]
    views: Option<u64>,
    #[serde(rename = "_aPreviewMedia", default)]
    media: Option<GbPreviewMedia>,
    #[serde(rename = "_idRow")]
    id: u64,
    #[serde(rename = "_sName", default)]
    name: String,
    #[serde(rename = "_sModelName", default)]
    model_name: String,
    #[serde(rename = "_sProfileUrl", default)]
    profile_url: String,
    #[serde(rename = "_tsDateAdded", default)]
    date_added: Option<u64>,
    #[serde(rename = "_tsDateUpdated", default)]
    date_updated: Option<u64>,
    #[serde(rename = "_aSubmitter", default)]
    submitter: Option<GbNamed>,
    #[serde(rename = "_aRootCategory", default)]
    root_category: Option<GbNamed>,
}

#[derive(Deserialize)]
struct GbNamed {
    #[serde(rename = "_sName", default)]
    name: String,
}

#[derive(Deserialize)]
struct GbPreviewMedia {
    #[serde(rename = "_aImages", default)]
    images: Vec<GbImage>,
}
#[derive(Deserialize)]
struct GbImage {
    #[serde(rename = "_sBaseUrl", default)]
    base: String,
    #[serde(rename = "_sFile", default)]
    file: Option<String>,
    #[serde(rename = "_sFile530", default)]
    large: Option<String>,
    #[serde(rename = "_sFile220", default)]
    small: Option<String>,
    #[serde(rename = "_wFile530", default)]
    lw: Option<u32>,
    #[serde(rename = "_hFile530", default)]
    lh: Option<u32>,
    #[serde(rename = "_wFile220", default)]
    sw: Option<u32>,
    #[serde(rename = "_hFile220", default)]
    sh: Option<u32>,
    #[serde(rename = "_sCaption", default)]
    caption: Option<String>,
}
fn gb_url(raw: &str) -> Option<Url> {
    checked_url(raw)
        .ok()
        .filter(|u| is_gamebanana_host(u.host_str().unwrap_or_default()))
}
fn gallery(media: Option<GbPreviewMedia>) -> Gallery {
    let mut g = Gallery::default();
    let Some(media) = media else { return g };
    for i in media.images {
        let Some(base) = gb_url(&i.base).filter(|u| u.query().is_none()) else {
            continue;
        };
        let variant = |file: Option<String>, w, h| {
            let f = file?;
            if f.is_empty()
                || f.contains("..")
                || f.contains(['/', '\\', '?', '#'])
                || f.chars().any(|c| c.is_whitespace() || c.is_control())
            {
                return None;
            }
            let mut url = base.clone();
            url.path_segments_mut().ok()?.pop_if_empty().push(&f);
            Some((PreviewTarget::GameBanana(gb_url(url.as_str())?), w, h))
        };
        let large = variant(i.large, i.lw, i.lh);
        let small = variant(i.small, i.sw, i.sh);
        let full = variant(i.file, None, None);
        let caption = i
            .caption
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        if g.thumb.is_none() {
            if let Some((t, w, h)) = large.as_ref().or(small.as_ref()).or(full.as_ref()) {
                g.add(true, t.clone(), caption.clone(), *w, *h)
            }
        }
        if let Some((t, w, h)) = large.or(full).or(small) {
            g.add(false, t, caption, w, h)
        }
        if g.images.len() == 8 {
            break;
        }
    }
    g
}
#[derive(Deserialize)]
struct GbProfile {
    #[serde(rename = "_sText", default)]
    text: Option<String>,
    #[serde(rename = "_aPreviewMedia", default)]
    media: Option<GbPreviewMedia>,
    #[serde(rename = "_aFiles", default)]
    files: Vec<GbFile>,
}

#[derive(Deserialize)]
struct GbFile {
    #[serde(rename = "_nDownloadCount", default)]
    downloads: Option<u64>,
    #[serde(rename = "_sFile", default)]
    file_name: String,
    #[serde(rename = "_nFilesize", default)]
    file_size: u64,
    #[serde(rename = "_sDownloadUrl", default)]
    download_url: String,
    #[serde(rename = "_sMd5Checksum", default)]
    md5: String,
}

fn parse_gamebanana_subfeed(bytes: &[u8]) -> Result<Vec<Package>, String> {
    let feed: GbSubfeed =
        serde_json::from_slice(bytes).map_err(|_| "无法解析 GameBanana 资源列表")?;
    let mut packages = Vec::new();
    for rec in feed.records {
        if rec.id == 0
            || rec.has_files == Some(false)
            || rec.visibility.eq_ignore_ascii_case("hide")
            || (!rec.model_name.is_empty() && !rec.model_name.eq_ignore_ascii_case("Mod"))
        {
            continue;
        }
        let name = rec.name.trim();
        if name.is_empty() {
            continue;
        }
        let author = rec
            .submitter
            .map(|s| s.name.trim().to_string())
            .unwrap_or_default();
        let cat_raw = rec.root_category.map(|c| c.name).unwrap_or_default();
        let category = gamebanana_category(&cat_raw, &rec.sub.map(|v| v.name).unwrap_or_default());
        let stamp = rec
            .modified
            .max(rec.date_updated)
            .max(rec.date_added)
            .unwrap_or(0);
        let g = gallery(rec.media);
        let profile_url = if rec.profile_url.starts_with("https://gamebanana.com/") {
            rec.profile_url
        } else {
            format!("https://gamebanana.com/mods/{}", rec.id)
        };
        packages.push(Package {
            thumbnail: g.thumb,
            previews: g.images,
            preview_targets: g.targets,
            likes: rec.likes,
            views: rec.views,
            source: GAMEBANANA.into(),
            id: format!("gb-{}", rec.id),
            name: name.chars().take(180).collect(),
            description: format!("来自 GameBanana（{category}）· 点击查看预览与详情"),
            author: author.chars().take(120).collect(),
            category,
            version: format!("gb-{stamp}"),
            size: None,
            payload: Payload::GameBanana {
                mod_id: rec.id,
                profile_url,
            },
            update: false,
        });
    }
    Ok(packages)
}

fn select_gamebanana_zip_file(files: &[GbFile]) -> Option<&GbFile> {
    files.iter().find(|f| {
        f.file_name.to_ascii_lowercase().ends_with(".zip")
            && f.file_size <= MAX_DOWNLOAD
            && gb_url(&f.download_url).is_some()
    })
}
fn pick_gamebanana_zip(bytes: &[u8]) -> Result<(Url, Option<String>), String> {
    let profile: GbProfile =
        serde_json::from_slice(bytes).map_err(|_| "无法解析 GameBanana 资源详情")?;
    let file = select_gamebanana_zip_file(&profile.files).ok_or(
        "该 GameBanana 资源没有可用的 ZIP 压缩包（如仅提供 RAR/7z，请手动下载解压后导入）",
    )?;
    let url = checked_url(&file.download_url)?;
    if !is_gamebanana_host(url.host_str().unwrap_or_default()) {
        return Err("GameBanana 下载地址域名无效".into());
    }
    let md5 = valid_hex(&file.md5, 32).then(|| file.md5.to_ascii_lowercase());
    Ok((url, md5))
}

fn verify_blob(bytes: Vec<u8>, sha: &str) -> Result<Vec<u8>, String> {
    use sha1::{Digest, Sha1};
    let mut git = Sha1::new();
    git.update(format!("blob {}\0", bytes.len()));
    git.update(&bytes);
    if format!("{:x}", git.finalize()) != sha {
        return Err("GitHub 文件校验失败".into());
    }
    Ok(bytes)
}
fn md5_hex(bytes: &[u8]) -> String {
    use md5::{Digest, Md5};
    Md5::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn extract_gamebanana(
    stage: &Path,
    bytes: &[u8],
    expected_md5: Option<&str>,
) -> Result<(), String> {
    if let Some(expected) = expected_md5 {
        if md5_hex(bytes) != expected {
            return Err("GameBanana 压缩包 MD5 校验不符".into());
        }
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("无效 ZIP：{e}"))?;
    if zip.is_empty() || zip.len() > MAX_FILES {
        return Err("压缩包为空或条目过多".into());
    }
    let mut seen = HashSet::new();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| e.to_string())?;

        if entry.is_dir() {
            continue;
        }
        let kind = entry.unix_mode().unwrap_or(0) & 0o170000;
        if entry.encrypted() || entry.is_symlink() || !matches!(kind, 0 | 0o100000) {
            return Err("ZIP 含加密或链接条目，已拒绝安装".into());
        }
        let raw_norm = entry.name().replace('\\', "/");
        if raw_norm.len() > 260
            || raw_norm.contains(['<', '>', '"', '|', '?', '*', '~'])
            || raw_norm.chars().any(char::is_control)
        {
            return Err("ZIP 含不安全文件名".into());
        }
        let segments: Vec<&str> = raw_norm.split('/').filter(|s| !s.is_empty()).collect();
        if segments.iter().any(|s| *s == "." || *s == "..") {
            return Err("ZIP 含路径穿越条目，已拒绝安装".into());
        }
        let Some(root_idx) = segments
            .iter()
            .position(|s| s.eq_ignore_ascii_case("content") || s.eq_ignore_ascii_case("shaders"))
        else {
            // Skip wrapper README / preview files outside content/ or shaders/.
            continue;
        };
        let mut rel_parts = Vec::with_capacity(segments.len() - root_idx);
        rel_parts.push(segments[root_idx].to_ascii_lowercase());
        for seg in &segments[root_idx + 1..] {
            rel_parts.push((*seg).to_string());
        }
        let rel_str = rel_parts.join("/");
        let rel_path = Path::new(&rel_str);
        if !normal_path(rel_path) || rel_parts.len() > 24 || !resources::allowed(rel_path) {
            continue;
        }
        if !seen.insert(rel_str.to_lowercase()) {
            return Err("ZIP 存在重复资源路径".into());
        }
        let size = entry.size();
        if size == 0 || size > MAX_FILE || total + size > MAX_TOTAL {
            return Err(format!("资源为空或超出大小限制：{rel_str}"));
        }
        let dest = stage.join(rel_path);
        guard_path(&dest)?;
        let data = bounded(entry, size)?;
        if data.len() as u64 != size {
            return Err("ZIP 文件长度不符".into());
        }
        write_bytes(&dest, &data)?;
        total += size;
    }
    if total == 0 {
        return Err("压缩包内未找到可直接覆盖的 content/ 或 shaders/ 资源（若是独立字体 .ttf/.otf，请在「已安装 → 游戏字体」导入）".into());
    }
    Ok(())
}

fn discover(source: &str) -> Result<Vec<Package>, String> {
    if matches!(source, BLOX | SKY) {
        let url = checked_url(&format!(
            "https://api.github.com/repositories/{}/git/trees/HEAD?recursive=1",
            repo_id(source)
        ))?;
        download_accelerated(&url, 4 << 20, |bytes| github(source, &bytes))
    } else if source == GAMEBANANA {
        let mut all = Vec::new();
        let mut seen = HashSet::new();
        for page in 1..=3 {
            let url = checked_url(&format!(
                "https://gamebanana.com/apiv11/Game/{GAMEBANANA_GAME_ID}/Subfeed?_nPage={page}&_csvModelInclusions=Mod"
            ))?;
            let bytes = match download_gamebanana(&url, 2 << 20) {
                Ok(b) => b,
                Err(err) if page == 1 => return Err(err),
                Err(_) => break,
            };
            let batch = parse_gamebanana_subfeed(&bytes)?;
            if batch.is_empty() {
                break;
            }
            for item in batch {
                if seen.insert(item.id.clone()) {
                    all.push(item);
                }
            }
        }
        if all.is_empty() {
            return Err("GameBanana 暂未返回可用资源包".into());
        }
        Ok(all)
    } else {
        let url = checked_url(source)?;
        download_accelerated(&url, 1 << 20, |bytes| manifest(url.as_str(), &bytes))
    }
}

impl Package {
    fn newer_than(&self, old: &Receipt) -> bool {
        match &self.payload {
            Payload::Github(_) | Payload::GameBanana { .. } => self.version != old.version,
            Payload::Zip { .. } => semver::Version::parse(&old.version).is_ok_and(|prior| {
                semver::Version::parse(&self.version)
                    .is_ok_and(|next| next.cmp_precedence(&prior).is_gt())
            }),
        }
    }
    #[cfg(test)]
    fn unpack(&self, stage: &Path) -> Result<(), String> {
        self.unpack_with_progress(stage, &mut |_, _, _| {})
    }
    fn unpack_with_progress(
        &self,
        stage: &Path,
        emit: &mut dyn FnMut(&str, u64, Option<u64>),
    ) -> Result<(), String> {
        match &self.payload {
            Payload::Github(blobs) => {
                let total_expected = self.size;
                let mut completed = 0u64;
                emit("downloading", 0, total_expected);
                for (dest, sha) in blobs {
                    let url = checked_url(&format!(
                        "https://api.github.com/repositories/{}/git/blobs/{sha}",
                        repo_id(&self.source)
                    ))?;
                    let base = completed;
                    let bytes = download_accelerated_progress(
                        &url,
                        MAX_FILE,
                        &mut |loaded, _| emit("downloading", base + loaded, total_expected),
                        |bytes| verify_blob(bytes, sha),
                    )?;
                    completed += bytes.len() as u64;
                    emit("downloading", completed, total_expected);
                    write_bytes(&stage.join(dest), &bytes)?;
                }
                emit("installing", completed, total_expected.or(Some(completed)));
            }
            Payload::Zip { url, sha256 } => {
                emit("downloading", 0, self.size);
                let bytes = download_accelerated_progress(
                    url,
                    MAX_DOWNLOAD,
                    &mut |loaded, total| emit("downloading", loaded, total.or(self.size)),
                    |bytes| {
                        if hash(&bytes) != *sha256 {
                            return Err("ZIP 的 SHA-256 与清单不符".into());
                        }
                        Ok(bytes)
                    },
                )?;
                emit("extracting", bytes.len() as u64, Some(bytes.len() as u64));
                extract(stage, &bytes, sha256)?;
            }
            Payload::GameBanana { mod_id, .. } => {
                emit("fetching", 0, None);
                let profile_api = checked_url(&format!(
                    "https://gamebanana.com/apiv11/Mod/{mod_id}/ProfilePage"
                ))?;
                let profile_bytes = download_gamebanana(&profile_api, 2 << 20)?;
                let (zip_url, expected_md5) = pick_gamebanana_zip(&profile_bytes)?;
                emit("downloading", 0, None);
                let zip_bytes =
                    download_gamebanana_progress(&zip_url, MAX_DOWNLOAD, &mut |loaded, total| {
                        emit("downloading", loaded, total)
                    })?;
                emit(
                    "extracting",
                    zip_bytes.len() as u64,
                    Some(zip_bytes.len() as u64),
                );
                extract_gamebanana(stage, &zip_bytes, expected_md5.as_deref())?;
            }
        }
        self.record(stage)
    }
    fn record(&self, stage: &Path) -> Result<(), String> {
        let files = resources::collect(stage)?;
        let receipt = Receipt {
            name: self.name.clone(),
            source: self.source.clone(),
            id: self.id.clone(),
            version: self.version.clone(),
            digest: fingerprint(stage, &files)?,
        };
        write_json_atomic(
            &stage.join("mod.json"),
            &json!({"description":self.description,"community":receipt}),
        )
    }
}
fn extract(stage: &Path, bytes: &[u8], expected: &str) -> Result<(), String> {
    if hash(bytes) != expected {
        return Err("ZIP 的 SHA-256 与清单不符".into());
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("无效 ZIP：{e}"))?;
    if zip.is_empty() || zip.len() > MAX_FILES {
        return Err("压缩包为空或条目过多".into());
    }
    let mut seen = HashSet::new();
    let mut total = 0;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let raw = entry.name().strip_suffix('/').unwrap_or(entry.name());
        let path = Path::new(raw);
        let kind = entry.unix_mode().unwrap_or(0) & 0o170000;
        if entry.encrypted()
            || entry.is_symlink()
            || !matches!(kind, 0 | 0o040000 | 0o100000)
            || !normal_path(path)
            || raw.len() > 220
            || raw.contains(['\\', '<', '>', '"', '|', '?', '*', '~'])
            || raw.chars().any(char::is_control)
            || raw.split('/').any(|s| s.is_empty() || s == ".")
            || path.components().count() > 24
            || !matches!(raw.split('/').next(), Some("content" | "shaders"))
            || !seen.insert(raw.to_lowercase())
        {
            return Err("ZIP 含链接、重复条目或不安全路径".into());
        }
        if entry.is_dir() {
            continue;
        }
        if !entry.is_file()
            || !resources::allowed(path)
            || entry.size() > MAX_FILE
            || total + entry.size() > MAX_TOTAL
        {
            return Err(format!("不支持或过大的资源：{raw}"));
        }
        let dest = stage.join(path);
        guard_path(&dest)?;
        if dest.exists() {
            return Err("ZIP 目标路径冲突".into());
        }
        let size = entry.size();
        let data = bounded(entry, size)?;
        if data.len() as u64 != size {
            return Err("ZIP 文件长度不符".into());
        }
        write_bytes(&dest, &data)?;
        total += size;
    }
    if total == 0 {
        return Err("压缩包没有资源文件".into());
    }
    Ok(())
}

pub fn receipt(dir: &Path) -> Option<Receipt> {
    let path = dir.join("mod.json");
    guard_path(&path).ok()?;
    if fs::metadata(&path).ok()?.len() > 65536 {
        return None;
    }
    #[derive(Deserialize)]
    struct Metadata {
        community: Receipt,
    }
    let r = serde_json::from_slice::<Metadata>(&fs::read(path).ok()?)
        .ok()?
        .community;
    (dir.file_name()?.to_str()? == folder(&r.source, &r.id) && valid_hex(&r.digest, 64))
        .then_some(r)
}
fn fingerprint(root: &Path, files: &[PathBuf]) -> Result<String, String> {
    let mut sha = Sha256::new();
    for rel in files {
        let file = root.join(rel);
        guard_path(&file)?;
        sha.update(
            rel.to_str()
                .ok_or("资源文件名无效")?
                .replace('\\', "/")
                .as_bytes(),
        );
        sha.update([0]);
        sha.update(Sha256::digest(bounded(
            fs::File::open(file).map_err(io_error)?,
            MAX_FILE,
        )?));
    }
    Ok(sha.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
pub fn verify_files(root: &Path, files: &[PathBuf], r: &Receipt) -> Result<(), String> {
    if fingerprint(root, files)? != r.digest {
        return Err(format!(
            "{} 的本地资源已变化，请先备份并移出 Mods 目录，或停用此包",
            r.name
        ));
    }
    Ok(())
}

fn publish(root: &Path, stage: &Path, p: &Package) -> Result<(), String> {
    let dest = root.join(folder(&p.source, &p.id));
    guard_path(&dest)?;
    if !dest.exists() {
        return fs::rename(stage, dest).map_err(io_error);
    }
    let old = receipt(&dest).ok_or("目标目录不是受管理的社区资源，拒绝覆盖")?;
    if old.source != p.source || old.id != p.id || !p.newer_than(&old) {
        return Err("资源已变化或没有新版本，请刷新清单".into());
    }
    verify_files(&dest, &resources::collect(&dest)?, &old)?;
    let temp = tempfile::Builder::new()
        .prefix(".import-backup-")
        .tempdir_in(root)
        .map_err(io_error)?;
    let backup = temp.path().join("previous");
    fs::rename(&dest, &backup).map_err(io_error)?;
    if let Err(err) = fs::rename(stage, &dest) {
        if fs::rename(&backup, &dest).is_err() {
            return Err(format!("无法还原，原资源保留在 {}", temp.keep().display()));
        }
        return Err(format!("更新失败，已保留旧版：{err}"));
    }
    Ok(())
}

#[tauri::command]
pub async fn fetch_mod_catalog(app: AppHandle, source: String) -> Result<Vec<Package>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let source = if matches!(source.as_str(), BLOX | SKY | GAMEBANANA) {
            source
        } else {
            checked_url(&source)?.to_string()
        };
        let mut items = discover(&source)?;
        let root = mods_root(&app)?;
        for item in &mut items {
            if let Some(old) = receipt(&root.join(folder(&source, &item.id))) {
                item.update = item.newer_than(&old);
            }
        }
        let state = app.state::<Catalog>();
        let mut catalog = lock(&state.packages);
        if catalog.len() >= 16 && !catalog.contains_key(&source) {
            catalog.pop_first();
        }
        catalog.insert(source, items.clone());
        Ok(items)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn install_community_mod(
    app: AppHandle,
    source: String,
    id: String,
    version: String,
) -> Result<Vec<ModItem>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let package = lock(&app.state::<Catalog>().packages)
            .get(&source)
            .and_then(|items| items.iter().find(|m| m.id == id && m.version == version))
            .cloned()
            .ok_or("请先刷新清单，再选择要安装的资源")?;
        let root = mods_root(&app)?;
        let stage = tempfile::Builder::new()
            .prefix(".import-community-")
            .tempdir_in(&root)
            .map_err(io_error)?;
        let emit_source = package.source.clone();
        let emit_id = package.id.clone();
        let emit_app = app.clone();
        package.unpack_with_progress(stage.path(), &mut |phase, loaded, total| {
            let percent = total
                .filter(|t| *t > 0)
                .map(|t| ((loaded.min(t) * 100) / t) as u8);
            let _ = emit_app.emit(
                "flowstrap:mod-progress",
                json!({
                    "source": emit_source,
                    "id": emit_id,
                    "stage": phase,
                    "loaded": loaded,
                    "total": total,
                    "percent": percent,
                }),
            );
        })?;
        let state = app.state::<RuntimeState>();
        let _files = state
            .files
            .try_lock()
            .map_err(|_| "正在操作客户端文件，请稍后重试")?;
        let cfg = read_config(&app)?;
        publish(&root, stage.path(), &package)?;
        scan_mods_internal(&app, &cfg)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "live GitHub, downloads only into a temporary directory"]
    fn live_community() {
        let root = tempfile::tempdir().unwrap();
        for source in [BLOX, SKY] {
            let items = discover(source).unwrap();
            println!("{source}: {} packages", items.len());
            let p = &items[0];
            let tmp = tempfile::tempdir_in(root.path()).unwrap();
            p.unpack(tmp.path()).unwrap();
            publish(root.path(), tmp.path(), p).unwrap();
            let dir = root.path().join(folder(source, &p.id));
            let files = resources::collect(&dir).unwrap();
            verify_files(&dir, &files, &receipt(&dir).unwrap()).unwrap();
            println!("{}: {files:?}", p.name);
        }
    }
    fn archive(paths: &[&str], contents: &[u8]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in paths {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(contents).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }
    const SOURCE: &str = "https://example.org/mods.json";
    fn entry() -> Value {
        json!({"id":"sample","name":"Sample","category":"音效","version":"1.2.3","url":"https://example.org/sample.zip","sha256":"ab".repeat(32)})
    }
    fn package() -> Package {
        manifest(
            SOURCE,
            &serde_json::to_vec(&json!({"schemaVersion":1,"mods":[entry()]})).unwrap(),
        )
        .unwrap()
        .remove(0)
    }
    #[test]
    fn settings_and_manifest_limits() {
        let defaults = normalize_config(json!({})).unwrap();
        assert_eq!(
            defaults["modCatalog"],
            json!({"sources":[],"autoCheck":true})
        );
        let settings = json!({"autoCheck":false,"sources":[SOURCE]});
        assert_eq!(
            normalize_config(json!({"modCatalog":settings})).unwrap()["modCatalog"],
            settings
        );
        assert!(validate_settings(&json!({"autoCheck":true,"sources":[SOURCE,SOURCE]})).is_err());
        for url in [
            "http://example.com",
            "https://localhost",
            "https://127.0.0.1/",
            "https://[::1]/",
            "https://user@example.com/a",
            "https://example.org:9000/x",
            "file:///a",
        ] {
            assert!(checked_url(url).is_err(), "{url}");
        }
        for ip in [
            "192.168.2.1",
            "169.254.169.254",
            "::ffff:127.0.0.1",
            "::1",
            "fc00::1",
            "100.64.0.1",
        ] {
            assert!(!public_ip(ip.parse().unwrap()));
        }
        assert!(public_ip("2606:4700:4700::1111".parse().unwrap()));
        for (field, value) in [
            ("id", "../dir"),
            ("url", "http://example.org"),
            ("sha256", "abcd"),
            ("version", "latest"),
        ] {
            let mut m = entry();
            m[field] = json!(value);
            assert!(manifest(
                SOURCE,
                &serde_json::to_vec(&json!({"schemaVersion":1,"mods":[m]})).unwrap()
            )
            .is_err());
        }
        assert!(manifest(
            SOURCE,
            &serde_json::to_vec(&json!({"schemaVersion":1,"mods":[entry(),entry()]})).unwrap()
        )
        .is_err());
        assert_ne!(
            folder(SOURCE, "sample"),
            folder("https://example.net/list", "sample")
        );
    }
    #[test]
    fn rejects_bad_archives_before_publication() {
        for name in [
            "../other.png",
            "content/../x.png",
            "content/CON.png",
            "content/x:stream.png",
            "shaders/sub.exe",
            "content/n.dll",
            "ClientSettings/ClientAppSettings.json",
            "mod.json",
            "content/a./b.png",
            "content\\a.png",
            "content//b.png",
            "C:/content/x.png",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let bytes = archive(&[name], b"bad");
            assert!(
                extract(dir.path(), &bytes, &hash(&bytes)).is_err(),
                "{name}"
            );
        }
        let dir = tempfile::tempdir().unwrap();
        let bytes = archive(&["content/A.png", "content/a.png"], b"bad");
        assert!(extract(dir.path(), &bytes, &hash(&bytes)).is_err());
        let bytes = archive(&["content/ok.png"], b"data");
        assert!(extract(dir.path(), &bytes, &hash(b"wrong")).is_err());
        assert!(!dir.path().join("content/ok.png").exists());
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.add_symlink(
            "content/link.png",
            "../file",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        let data = zip.finish().unwrap().into_inner();
        assert!(extract(dir.path(), &data, &hash(&data)).is_err());
        assert!(bounded(&b"1234"[..], 3).is_err());
    }
    #[test]
    fn staged_update_rollback_and_player_restore() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("mods");
        fs::create_dir(&root).unwrap();
        let mut p = package();
        let dest = root.join(folder(&p.source, &p.id));
        let file = "content/sounds/action_jump.mp3";
        let stage = |p: &Package, contents: &[u8]| {
            let tmp = tempfile::tempdir_in(&root).unwrap();
            let zip = archive(&[file], contents);
            extract(tmp.path(), &zip, &hash(&zip)).unwrap();
            p.record(tmp.path()).unwrap();
            tmp
        };
        let first = stage(&p, b"first");
        fs::create_dir(&dest).unwrap();
        assert!(publish(&root, first.path(), &p).is_err()); // ordinary folder, not ours
        fs::remove_dir(&dest).unwrap();
        publish(&root, first.path(), &p).unwrap();
        let id = format!("mod-{}", stable_id(&dest));
        assert!(!p.newer_than(&receipt(&dest).unwrap()));
        p.version = "1.1.0".into();
        assert!(!p.newer_than(&receipt(&dest).unwrap()));
        p.version = "1.10.0".into();
        assert!(p.newer_than(&receipt(&dest).unwrap()));
        assert!(publish(&root, &root.join("missing-stage"), &p).is_err());
        assert_eq!(fs::read(dest.join(file)).unwrap(), b"first");
        let next = stage(&p, b"second");
        publish(&root, next.path(), &p).unwrap();
        assert_eq!(receipt(&dest).unwrap().version, "1.10.0");
        let client = tmp.path().join("client");
        let backup = tmp.path().join("backup");
        write_bytes(&client.join(file), b"original").unwrap();
        let apply = |enabled: bool| {
            resources::apply(
                &root,
                tmp.path(),
                &client,
                &backup,
                &json!({"mods":[{"id":id,"enabled":enabled}],"font":"Builder Sans"}),
                &|| Ok(()),
            )
        };
        apply(true).unwrap();
        assert_eq!(fs::read(client.join(file)).unwrap(), b"second");
        apply(false).unwrap();
        assert_eq!(fs::read(client.join(file)).unwrap(), b"original");
        write_bytes(&dest.join(file), b"local").unwrap();
        p.version = "2.0.0".into();
        assert!(publish(&root, stage(&p, b"third").path(), &p).is_err());
        assert_eq!(fs::read(dest.join(file)).unwrap(), b"local");
        assert!(apply(true).is_err());
        fs::remove_file(dest.join("mod.json")).unwrap();
        assert!(apply(true).is_err());
        assert_eq!(fs::read(client.join(file)).unwrap(), b"original");
    }
    #[test]
    fn catalog_only_includes_complete_skyboxes_and_tracks_blob_changes() {
        let mut entries = Vec::new();
        for side in ["bk", "dn", "ft", "lf", "rt", "up"] {
            entries.push(json!({"path":format!("Night/sky512_{side}.tex"),"mode":"100644","size":24,"sha":"a".repeat(40)}));
        }
        let parse = |items: &[Value]| {
            github(
                SKY,
                &serde_json::to_vec(&json!({"tree":items,"truncated":false})).unwrap(),
            )
        };
        assert!(parse(&entries[..5]).is_err());
        let pkg = parse(&entries).unwrap().remove(0);
        assert_eq!(pkg.size, Some(144));
        entries[0]["sha"] = json!("b".repeat(40));
        assert_ne!(parse(&entries).unwrap()[0].version, pkg.version);
        entries[0]["mode"] = json!("120000");
        assert!(parse(&entries).is_err());
    }
    #[test]
    fn gamebanana_subfeed_profile_and_wrapped_zip_extraction() {
        let feed_json = json!({
            "_aRecords": [
                {
                    "_idRow": 760164,
                    "_sName": "DDLC Skyboxes",
                    "_sModelName": "Mod",
                    "_sProfileUrl": "https://gamebanana.com/mods/760164",
                    "_tsDateAdded": 1797773041,
                    "_tsDateUpdated": 1797779999,
                    "_aSubmitter": { "_sName": "Rayd0n0" },
                    "_aRootCategory": { "_sName": "Textures" }
                },
                {
                    "_idRow": 999,
                    "_sName": "Question post",
                    "_sModelName": "Question"
                }
            ]
        });
        let items = parse_gamebanana_subfeed(&serde_json::to_vec(&feed_json).unwrap()).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].source, GAMEBANANA);
        assert_eq!(items[0].id, "gb-760164");
        assert_eq!(items[0].category, "材质");
        assert_eq!(items[0].version, "gb-1797779999");

        let profile_json = json!({
            "_aFiles": [
                {
                    "_sFile": "pack.rar",
                    "_nFilesize": 1000,
                    "_sDownloadUrl": "https://gamebanana.com/dl/1",
                    "_sMd5Checksum": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                },
                {
                    "_sFile": "pack.zip",
                    "_nFilesize": 2048,
                    "_sDownloadUrl": "https://gamebanana.com/dl/2",
                    "_sMd5Checksum": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                }
            ]
        });
        let (url, md5) = pick_gamebanana_zip(&serde_json::to_vec(&profile_json).unwrap()).unwrap();
        assert_eq!(url.as_str(), "https://gamebanana.com/dl/2");
        assert_eq!(md5.as_deref(), Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"));

        // Non-ZIP only profile is rejected cleanly
        let rar_only = json!({
            "_aFiles": [{ "_sFile": "only.7z", "_nFilesize": 100, "_sDownloadUrl": "https://gamebanana.com/dl/3" }]
        });
        assert!(pick_gamebanana_zip(&serde_json::to_vec(&rar_only).unwrap()).is_err());

        // Wrapped ZIP (`MyMod/content/...` + `README.txt`) extracts cleanly with MD5 check
        let wrapped = archive(
            &["MyMod/README.txt", "MyMod/Content/sky/sky512_bk.tex"],
            b"sky",
        );
        let dir = tempfile::tempdir().unwrap();
        let digest = md5_hex(&wrapped);
        extract_gamebanana(dir.path(), &wrapped, Some(&digest)).unwrap();
        assert!(dir.path().join("content/sky/sky512_bk.tex").is_file());
        assert!(!dir.path().join("MyMod/README.txt").exists());

        // MD5 mismatch is rejected
        let dir2 = tempfile::tempdir().unwrap();
        assert!(extract_gamebanana(dir2.path(), &wrapped, Some(&"0".repeat(32))).is_err());

        // Traversal inside ZIP is rejected
        let evil = archive(&["MyMod/../content/a.png"], b"bad");
        let dir3 = tempfile::tempdir().unwrap();
        assert!(extract_gamebanana(dir3.path(), &evil, None).is_err());

        // Standalone font-only ZIP without content/ or shaders/ returns helpful error
        let font_only = archive(&["R&Sfont/STIMPY__.TTF"], b"font");
        let dir4 = tempfile::tempdir().unwrap();
        assert!(extract_gamebanana(dir4.path(), &font_only, None).is_err());
    }

    #[test]
    fn github_domestic_mirror_candidates_preserve_origin_fallback() {
        let api =
            checked_url("https://api.github.com/repositories/520583586/git/trees/HEAD?recursive=1")
                .unwrap();
        let api_routes: Vec<_> = github_mirror_candidates(&api)
            .into_iter()
            .map(|u| u.to_string())
            .collect();
        assert_eq!(api_routes[0], flowstrap_proxy_url(&api).unwrap().to_string());
        assert_eq!(api_routes[1], format!("https://gh-proxy.org/{api}"));
        assert_eq!(api_routes[2], format!("https://hk.gh-proxy.org/{api}"));
        assert_eq!(api_routes.last().unwrap(), api.as_str());

        let raw = checked_url(
            "https://raw.githubusercontent.com/klikos-modloader/marketplace/abc123/index.json",
        )
        .unwrap();
        let raw_routes: Vec<_> = github_mirror_candidates(&raw)
            .into_iter()
            .map(|u| u.to_string())
            .collect();
        assert_eq!(raw_routes[0], flowstrap_proxy_url(&raw).unwrap().to_string());
        assert_eq!(
            raw_routes[1],
            "https://fastly.jsdelivr.net/gh/klikos-modloader/marketplace@abc123/index.json"
        );
        assert_eq!(raw_routes[2], format!("https://gh-proxy.org/{raw}"));
        assert_eq!(
            raw_routes[3],
            "https://cdn.jsdelivr.net/gh/klikos-modloader/marketplace@abc123/index.json"
        );
        assert_eq!(raw_routes[4], format!("https://cdn.gh-proxy.org/{raw}"));
        assert_eq!(raw_routes.last().unwrap(), raw.as_str());

        let other = checked_url("https://example.org/mods.json").unwrap();
        assert_eq!(github_mirror_candidates(&other), vec![other]);
    }

    #[test]
    fn feed_previews_and_filters() {
        let feed = json!({"_aRecords":[
{"_idRow":1,"_sName":"test","_tsDateModified":9,"_tsDateUpdated":7,"_tsDateAdded":8,"_aRootCategory":{"_sName":"Textures"},"_aSubCategory":{"_sName":"Skybox"},"_nLikeCount":4,"_nViewCount":8,
"_aPreviewMedia":{"_aImages":[
{"_sBaseUrl":"https://badgamebanana.com","_sFile":"x"},
{"_sBaseUrl":"https://gamebanana.com","_sFile":"a..png","_sFile220":"a/b"},
{"_sBaseUrl":"https://images.gamebanana.com/a","_sFile530":"x.png","_wFile530":530,"_hFile530":99,"_sCaption":" test "}
]}},
{"_idRow":2,"_sName":"x","_bHasFiles":false},
{"_idRow":3,"_sName":"x","_sInitialVisibility":"HiDe"}]});
        let items = parse_gamebanana_subfeed(feed.to_string().as_bytes()).unwrap();
        assert_eq!(items.len(), 1);
        let p = &items[0];
        assert_eq!(p.version, "gb-9");
        assert_eq!(p.category, "天空盒");
        for (sub, cat) in [("Cursor", "光标"), ("Font", "字体"), ("Sound", "音效")] {
            assert_eq!(gamebanana_category("Textures", sub), cat)
        }
        assert_eq!((p.likes, p.views), (Some(4), Some(8)));
        assert_eq!(p.thumbnail.as_ref().unwrap().width, Some(530));
        assert_eq!(p.previews.len(), 1);
        assert_eq!(p.previews[0].caption.as_deref(), Some("test"));
        for id in ["thumb", "img-0"] {
            assert!(
                matches!(&p.preview_targets[id],PreviewTarget::GameBanana(u) if u.as_str()=="https://images.gamebanana.com/a/x.png")
            )
        }
        assert!(!serde_json::to_string(p).unwrap().contains("x.png"));
    }
    #[test]
    fn profile_gallery_and_text() {
        let image = json!({"_sBaseUrl":"https://gamebanana.com/","_sFile":"full","_sFile220":"tiny","_wFile220":220});
        let profile = json!({"_sText":"<p>A  &amp; <b>B</b><br/>C</p></div>&lt;&gt;&quot;&#39;&apos;&nbsp;D","_aFiles":[{"_sFile":"a.rar"},{"_sFile":"a.zip","_nFilesize":12,"_nDownloadCount":5,"_sDownloadUrl":"https://gamebanana.com/dl/1"}],"_aPreviewMedia":{"_aImages":vec![image;9]}});
        let (d, g) = parse_gamebanana_details(profile.to_string().as_bytes()).unwrap();
        assert_eq!(d.description.as_deref(), Some("A & B\nC\n<>\"'' D"));
        assert_eq!(d.file_name.as_deref(), Some("a.zip"));
        assert_eq!((d.size, d.download_count), (Some(12), Some(5)));
        assert_eq!(d.previews.len(), 8);
        assert_eq!(g.thumb.unwrap().width, Some(220));
        assert!(matches!(&g.targets["img-7"],PreviewTarget::GameBanana(u) if u.path()=="/full"));
        assert_eq!(strip_html_text(&"字".repeat(4001)).chars().count(), 4000);
    }
    #[test]
    fn preview_signatures() {
        for (data, mime) in [
            (b"\x89PNG\r\n\x1a\n".as_slice(), "image/png"),
            (b"\xff\xd8\xff", "image/jpeg"),
            (b"RIFF1234WEBP", "image/webp"),
            (b"GIF87a", "image/gif"),
            (b"GIF89a", "image/gif"),
        ] {
            assert_eq!(detect_image_mime(data), Some(mime))
        }
        for data in [b"<svg>".as_slice(), b"<html>", b"", b"RIFF1234WAVE"] {
            assert_eq!(detect_image_mime(data), None)
        }
    }
    #[test]
    fn cursor_gallery() {
        for year in [2006, 2013] {
            let tree=["ArrowCursor.png","ArrowFarCursor.png"].map(|f|json!({"path":format!("Bloxstrap/Resources/Mods/Cursor/From{year}/{f}"),"mode":"100644","sha":"a".repeat(40),"size":20}));
            let p = github(
                BLOX,
                json!({"tree":tree,"truncated":false})
                    .to_string()
                    .as_bytes(),
            )
            .unwrap()
            .remove(0);
            assert_eq!(p.thumbnail.unwrap().id, "thumb");
            assert_eq!(
                p.previews.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(),
                ["img-0", "img-1"]
            );
            assert_eq!(p.preview_targets.len(), 3);
        }
    }
    #[test]
    fn manifest_gallery() {
        let parse = |thumb: &str, images: Vec<&str>| {
            let mut m = entry();
            m["thumbnail"] = json!(thumb);
            m["previews"] = json!(images);
            manifest(
                SOURCE,
                json!({"schemaVersion":1,"mods":[m]}).to_string().as_bytes(),
            )
        };
        let url = "https://example.org/a.png";
        for (t, v) in [(url, vec![]), (" ", vec!["", url]), (url, vec![url])] {
            let p = parse(t, v).unwrap().remove(0);
            assert_eq!(p.thumbnail.unwrap().id, "thumb");
            assert_eq!(p.previews[0].id, "img-0");
            assert_eq!(p.preview_targets.len(), 2);
        }
        assert!(parse("http://example.org", vec![]).is_err());
        assert!(parse("", vec!["https://127.0.0.1/a"]).is_err());
        assert!(parse("", vec![url; 9]).is_err());
    }
}
