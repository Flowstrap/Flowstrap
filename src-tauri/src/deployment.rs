//! A version is visible to the launcher only after a complete, verified extraction.
use super::*;
use md5::{Digest, Md5};
use std::future::Future;
use std::io::{Read, Write};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Target { Player, Studio }

impl Target {
    pub fn api(self) -> &'static str {
        match self { Self::Player => "WindowsPlayer", Self::Studio => "WindowsStudio64" }
    }
    pub fn exe(self) -> &'static str {
        match self { Self::Player => "RobloxPlayerBeta.exe", Self::Studio => "RobloxStudioBeta.exe" }
    }
    fn archive(self) -> &'static str {
        match self { Self::Player => "RobloxApp.zip", Self::Studio => "RobloxStudio.zip" }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Version { version: String, client_version_upload: String }

impl Version {
    fn valid(&self) -> bool {
        self.client_version_upload.strip_prefix("version-").is_some_and(|s|
            s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            && !self.version.is_empty()
    }
}

pub fn normalize_channel(channel: &str) -> Result<String, String> {
    match channel.trim().to_ascii_lowercase().as_str() {
        "live" => Ok("LIVE".into()),
        c @ ("zlive" | "zcanary" | "zintegration") => Ok(c.into()),
        _ => Err("无效的 Roblox 部署分支".into()),
    }
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder().https_only(true).connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(300)).user_agent("Flowstrap/0.1")
        .build().map_err(|e|e.to_string())
}

async fn cancellable<T,F>(app:&AppHandle,future:F)->Result<T,String>
where F:Future<Output=Result<T,reqwest::Error>> {
    tokio::pin!(future);
    loop {
        ensure_not_cancelled(app)?;
        tokio::select! {
            result=&mut future => return result.map_err(|e|e.without_url().to_string()),
            _=tokio::time::sleep(Duration::from_millis(100))=>{}
        }
    }
}

async fn fetch_version(app:&AppHandle,http:&reqwest::Client,target:Target,channel:&str)->Result<Version,String> {
    let suffix = if channel == "LIVE" { String::new() } else { format!("/channel/{channel}") };
    let mut error = String::new();
    for host in ["clientsettingscdn.roblox.com", "clientsettings.roblox.com"] {
        ensure_not_cancelled(app)?;
        let url = format!("https://{host}/v2/client-version/{}{suffix}",target.api());
        let response=match cancellable(app,http.get(url).timeout(Duration::from_secs(9)).send()).await {
            Ok(r)=>r,
            Err(e)=>{ensure_not_cancelled(app)?;error=e;continue;}
        };
        let response=match response.error_for_status(){Ok(r)=>r,Err(e)=>{error=e.without_url().to_string();continue;}};
        match cancellable(app,response.json::<Version>()).await {
            Ok(v) if v.valid() => return Ok(v),
            Ok(_) => error = "版本标识无效".into(),
            Err(e) => {ensure_not_cancelled(app)?;error=e;}
        }
    }
    Err(format!("无法获取 {} 的 {channel} 版本：{error}",target.api()))
}

fn fetch_version_blocking(http:&Client,target:Target,channel:&str)->Result<Version,String>{
    let suffix=if channel=="LIVE"{String::new()}else{format!("/channel/{channel}")};
    let mut error=String::new();
    for host in ["clientsettingscdn.roblox.com","clientsettings.roblox.com"] {
        let url=format!("https://{host}/v2/client-version/{}{suffix}",target.api());
        match http.get(url).timeout(Duration::from_secs(9)).send()
            .and_then(|r|r.error_for_status()).and_then(|r|r.json::<Version>()) {
            Ok(v) if v.valid()=>return Ok(v),
            Ok(_)=>error="版本标识无效".into(),
            Err(e)=>error=e.without_url().to_string(),
        }
    }
    Err(format!("无法获取 {} 的 {channel} 版本：{error}",target.api()))
}

fn local(root: &Path, target: Target) -> Option<Version> {
    let v: Version = serde_json::from_slice(&fs::read(root.join("current.json")).ok()?).ok()?;
    if !v.valid() {return None;}
    let folder = root.join(&v.client_version_upload);
    guard_path(&folder.join(target.exe())).ok()?;
    (folder.join(target.exe()).is_file() && folder.join("AppSettings.xml").is_file()).then_some(v)
}

pub fn installed(app:&AppHandle,target:Target,channel:&str)->bool {
    data_dir(app).ok().and_then(|d|local(&d.join("clients").join(target.api()).join(channel),target)).is_some()
}

pub fn check_update_internal(app: &AppHandle, channel: &str) -> Result<UpdateResult,String> {
    let channel = normalize_channel(channel)?;
    let target = Target::Player;
    let root = data_dir(app)?.join("clients").join(target.api()).join(&channel);
    let latest = fetch_version_blocking(&Client::builder().https_only(true).connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(300)).user_agent("Flowstrap/0.1").build().map_err(|e|e.to_string())?,target,&channel)?;
    let current = local(&root, target);
    let update_available = current.as_ref().is_none_or(|v|v.client_version_upload != latest.client_version_upload);
    let message = match (&current, update_available) {
        (None, _) => format!("{channel} · {}，首次启动时安装",latest.version),
        (Some(v), true) => format!("{channel} · {} → {}，开启启动前检查即可更新", v.version,latest.version),
        (_, false) => format!("{channel} · 已是最新版本 {}", latest.version),
    };
    Ok(UpdateResult {channel, latest_version:Some(latest.version), local_version:current.map(|v| v.version),
        update_available, checked_at:Utc::now().to_rfc3339(), message})
}

fn destination(name: &str) -> Option<&'static str> {
    Some(match name {
        "RobloxApp.zip" | "RobloxStudio.zip" | "Libraries.zip" | "LibrariesQt5.zip" | "redist.zip" | "WebView2.zip" => "",
        "WebView2RuntimeInstaller.zip" => "WebView2RuntimeInstaller",
        "ssl.zip" => "ssl", "shaders.zip" => "shaders",
        "content-avatar.zip" => "content/avatar", "content-configs.zip" => "content/configs",
        "content-fonts.zip" => "content/fonts", "content-sky.zip" => "content/sky",
        "content-sounds.zip" => "content/sounds", "content-models.zip" => "content/models",
        "content-textures2.zip" => "content/textures", "content-textures3.zip" => "PlatformContent/pc/textures",
        "content-terrain.zip" => "PlatformContent/pc/terrain", "content-platform-fonts.zip" => "PlatformContent/pc/fonts",
        "content-platform-dictionaries.zip" => "PlatformContent/pc/shared_compression_dictionaries",
        "extracontent-luapackages.zip" => "ExtraContent/LuaPackages", "extracontent-translations.zip" => "ExtraContent/translations",
        "extracontent-models.zip" => "ExtraContent/models", "extracontent-textures.zip" => "ExtraContent/textures",
        "extracontent-places.zip" => "ExtraContent/places", "extracontent-scripts.zip" => "ExtraContent/scripts",
        "content-studio_svg_textures.zip" => "content/studio_svg_textures", "content-qt_translations.zip" => "content/qt_translations",
        "content-api-docs.zip" => "content/api_docs", "studiocontent-models.zip" => "StudioContent/models",
        "studiocontent-textures.zip" => "StudioContent/textures", "BuiltInPlugins.zip" => "BuiltInPlugins",
        "BuiltInStandalonePlugins.zip" => "BuiltInStandalonePlugins", "ApplicationConfig.zip" => "ApplicationConfig",
        "Plugins.zip" => "Plugins", "Qml.zip" => "Qml", "StudioFonts.zip" => "StudioFonts", "RibbonConfig.zip" => "RibbonConfig",
        _ => return None,
    })
}

#[derive(Debug)]
struct Package<'a> { name: &'a str, hash: &'a str, size:u64, expanded:u64, dir:&'static str }

fn manifest(text: &str, target: Target) -> Result<Vec<Package<'_>>,String> {
    let mut lines = text.trim().lines().map(str::trim);
    if lines.next() != Some("v0") { return Err("无法识别 Roblox 包清单版本".into()); }
    let mut packages=Vec::new();
    let mut seen=HashSet::new();
    while let Some(name)=lines.next() {
        let hash=lines.next().unwrap_or_default();
        let size=lines.next().and_then(|s|s.parse::<u64>().ok()).unwrap_or(0);
        let expanded=lines.next().and_then(|s|s.parse::<u64>().ok()).unwrap_or(0);
        if !seen.insert(name) || hash.len()!=32 || !hash.bytes().all(|c|c.is_ascii_hexdigit()) || !(1..=1<<30).contains(&size) || !(1..=2<<30).contains(&expanded) {
            return Err(format!("组件清单损坏：{name}"));
        }
        // The bootstrapper is listed alongside the archives; it is not a client component.
        if matches!((target, name), (Target::Player, "RobloxPlayerInstaller.exe") | (Target::Studio, "RobloxStudioInstaller.exe")) {continue;}
        let dir=destination(name).ok_or_else(||format!("未知的 Roblox 组件：{name}，请更新启动器"))?;
        packages.push(Package{name,hash,size,expanded,dir});
    }
    if !seen.contains(target.archive()) || !seen.contains("content-fonts.zip") || packages.iter().map(|p| p.expanded).sum::<u64>() > 8<<30 {
        return Err("Roblox 组件清单不完整或过大".into());
    }
    Ok(packages)
}

fn download(mut reader: impl Read, mut out: impl Write, pkg:&Package, tick:&impl Fn(u64)->Result<(),String>) -> Result<(),String> {
    let mut hash=Md5::new();
    let mut buf=[0;65536];
    let mut total=0;
    loop {
        tick(total)?;
        let n=reader.read(&mut buf).map_err(|e|format!("下载中断：{e}"))?;
        if n==0 {break;}
        total+=n as u64;
        if total>pkg.size {return Err("下载超过清单大小".into());}
        hash.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|e|e.to_string())?;
    }
    // MD5 is the CDN's integrity field, not an authenticity check. Also verify Authenticode.
    if total!=pkg.size || !format!("{:x}",hash.finalize()).eq_ignore_ascii_case(pkg.hash) {return Err(format!("{} 长度或校验值不匹配",pkg.name));}
    Ok(())
}

async fn download_response(app:&AppHandle,mut response:reqwest::Response,mut out:impl Write,pkg:&Package<'_>,tick:&impl Fn(u64)->Result<(),String>)->Result<(),String>{
    let mut hash=Md5::new();
    let mut total=0u64;
    loop {
        tick(total)?;
        let Some(chunk)=cancellable(app,response.chunk()).await? else{break;};
        total+=chunk.len() as u64;
        if total>pkg.size{return Err("下载超过清单大小".into());}
        hash.update(&chunk);
        out.write_all(&chunk).map_err(io_error)?;
    }
    if total!=pkg.size || !format!("{:x}",hash.finalize()).eq_ignore_ascii_case(pkg.hash){
        return Err(format!("{} 长度或校验值不匹配",pkg.name));
    }
    Ok(())
}

async fn get_package(app:&AppHandle,http:&reqwest::Client,base:&str,cache:&Path,pkg:&Package<'_>,tick:&impl Fn(u64)->Result<(),String>)->Result<PathBuf,String>{
    let file=cache.join(format!("{}.zip",pkg.hash));
    guard_path(&file)?;
    if file.is_file() && download(fs::File::open(&file).map_err(io_error)?,std::io::sink(),pkg,tick).is_ok() {return Ok(file);}
    let mut error=String::new();
    for _ in 0..3 {
        tick(0)?;
        let mut tmp=tempfile::NamedTempFile::new_in(cache).map_err(io_error)?;
        let response=match cancellable(app,http.get(format!("{base}{}",pkg.name)).send()).await {
            Ok(r)=>r,
            Err(e)=>{ensure_not_cancelled(app)?;error=e;continue;}
        };
        let response=match response.error_for_status(){
            Ok(r)=>r,
            Err(e)=>{error=e.without_url().to_string();continue;}
        };
        match download_response(app,response,&mut tmp,pkg,tick).await {
            Ok(())=>{tmp.persist(&file).map_err(|e|e.to_string())?;return Ok(file);}
            Err(e)=>{ensure_not_cancelled(app)?;error=e;}
        }
    }
    Err(format!("下载 {} 失败：{error}",pkg.name))
}

fn extract(path: &Path, root:&Path, pkg:&Package, check:&impl Fn()->Result<(),String>) -> Result<(),String> {
    let mut zip=zip::ZipArchive::new(fs::File::open(path).map_err(io_error)?).map_err(|e|e.to_string())?;
    let mut remaining=pkg.expanded;
    if zip.len()>100_000 {return Err("组件文件数量异常".into());}
    for i in 0..zip.len() {
        check()?;
        let mut file=zip.by_index(i).map_err(|e|e.to_string())?;
        // Roblox packages commonly store Windows paths with a leading
        // backslash. ZIP separators are normalized before building a relative
        // Windows path, so the root marker never reaches Path::components().
        let name=file.name();
        if name.contains('\0') {return Err("组件中存在无效路径".into());}
        let normalized=name.replace('\\',"/");
        let normalized=match normalized.strip_prefix('/') {
            Some(path) if path.starts_with('/') => return Err(format!("不安全的压缩包条目：{name:?}")),
            Some(path) => path,
            None => normalized.as_str(),
        };
        let normalized=if file.is_dir() {normalized.strip_suffix('/').unwrap_or(normalized)} else {normalized};
        if normalized.is_empty() && file.is_dir() {continue;}
        let relative=Path::new(normalized);
        if normalized.is_empty() || normalized.split('/').any(|part|part.is_empty() || part=="." || part=="..")
            || !normal_path(relative) || file.is_symlink() {
            return Err(format!("不安全的压缩包条目：name={name:?}, mode={:?}",file.unix_mode()));
        }
        let dest=root.join(pkg.dir).join(relative);
        if file.is_dir() { fs::create_dir_all(dest).map_err(io_error)?; continue; }
        remaining=remaining.checked_sub(file.size()).ok_or("组件解压大小超过清单")?;
        fs::create_dir_all(dest.parent().ok_or("无效文件目录")?).map_err(io_error)?;
        let size=file.size();
        let mut out=fs::File::create(&dest).map_err(|e|format!("解压 {} 失败：{e}",dest.display()))?;
        let mut source=(&mut file).take(size+1);
        let mut copied=0u64;
        let mut buffer=[0u8;64*1024];
        loop {
            check()?;
            let read=source.read(&mut buffer).map_err(io_error)?;
            if read==0 {break;}
            copied+=read as u64;
            if copied>size {return Err("解压长度异常".into());}
            check()?;
            out.write_all(&buffer[..read]).map_err(io_error)?;
        }
        if copied!=size {return Err("解压长度异常".into());}
    }
    if remaining!=0 {return Err(format!("{} 解压长度与清单不符",pkg.name));}
    Ok(())
}

#[cfg(windows)]
pub(crate) fn verify_publisher(exe:&Path) -> Result<(),String> {
    use std::os::windows::process::CommandExt;
    guard_path(exe)?;
    let ps=system_program("WindowsPowerShell/v1.0/powershell.exe")?;
    let status=Command::new(ps).creation_flags(0x08000000)
        .args(["-NoProfile","-NonInteractive","-Command",r#"$s=Get-AuthenticodeSignature -LiteralPath $env:FLOWSTRAP_VERIFY; if($s.Status -ne 'Valid' -or $s.SignerCertificate.GetNameInfo('SimpleName',$false) -ne 'Roblox Corporation'){exit 1}; exit 0"#])
        .env("FLOWSTRAP_VERIFY",exe).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .status().map_err(|e|format!("无法检查 Roblox 数字签名：{e}"))?;
    if !status.success() {return Err("Roblox 客户端数字签名校验失败，已阻止启动".into());}
    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn verify_publisher(_: &Path) -> Result<(),String> { Err("仅支持 Windows 客户端".into()) }

async fn install(app:&AppHandle,http:&reqwest::Client,root:&Path,cache:&Path,target:Target,channel:&str,version:&Version,
    status:impl Fn(u8,&str)->Result<(),String>) -> Result<PathBuf,String> {
    let upload=&version.client_version_upload;
    let dest=root.join(upload);
    guard_path(&dest)?;
    if !dest.exists() {
        let prefix=if channel=="LIVE" {String::new()}else{format!("channel/{channel}/")};
        let base=format!("https://setup.rbxcdn.com/{prefix}{upload}-");
        let response=cancellable(app,http.get(format!("{base}rbxPkgManifest.txt")).timeout(Duration::from_secs(12)).send()).await
            .map_err(|e|format!("获取 {channel} 安装清单失败：{e}"))?.error_for_status()
            .map_err(|e|format!("获取 {channel} 安装清单失败：{}",e.without_url()))?;
        let mut response=response;
        let mut bytes=Vec::with_capacity(65536);
        loop {
            let Some(chunk)=cancellable(app,response.chunk()).await? else{break;};
            if bytes.len()+chunk.len()>65536 {return Err("Roblox 安装清单过大".into());}
            bytes.extend_from_slice(&chunk);
        }
        let text=String::from_utf8(bytes).map_err(|_|"Roblox 安装清单不是有效 UTF-8".to_string())?;
        let packages=manifest(&text,target)?;
        guard_path(cache)?;
        fs::create_dir_all(cache).map_err(io_error)?;
        fs::create_dir_all(root).map_err(io_error)?;
        let staging=tempfile::Builder::new().prefix(".install-").tempdir_in(root).map_err(io_error)?;
        let total:u64=packages.iter().map(|p|p.size).sum();
        let mut done=0;
        let last=std::cell::Cell::new(0);
        for pkg in &packages {
            let tick=|n| {
                let pct=(6+69*(done+n)/total) as u8;
                let label=if pct!=last.replace(pct) || n==0 {pkg.name}else{""};
                status(pct,label)
            };
            let path=get_package(app,http,&base,cache,pkg,&tick).await?;
            extract(&path, staging.path(),pkg,&||status(last.get(),""))?;
            done+=pkg.size;
        }
        fs::write(staging.path().join("AppSettings.xml"),r#"<?xml version="1.0" encoding="UTF-8"?>
<Settings><ContentFolder>content</ContentFolder><BaseUrl>http://www.roblox.com</BaseUrl></Settings>"#).map_err(io_error)?;
        status(76,"正在核对 Roblox 数字签名")?;
        verify_publisher(&staging.path().join(target.exe()))?;
        status(78,"")?;
        fs::rename(staging.path(),&dest).map_err(io_error)?;
    } else {
        verify_publisher(&dest.join(target.exe()))?;
        if !dest.join("AppSettings.xml").is_file() {return Err("本地客户端不完整，请移走损坏的版本目录后重试".into());}
    }
    write_json_atomic(&root.join("current.json"),&json!(version))?;
    Ok(dest)
}

pub async fn prepare(app:&AppHandle,target:Target,channel:&str,auto:bool,warnings:&mut Vec<String>)->Result<PathBuf,String> {
    let data=data_dir(app)?;
    let root=data.join("clients").join(target.api()).join(channel);
    guard_path(&root.join("current.json"))?;
    let current=local(&root,target);
    let http=client()?;
    ensure_not_cancelled(app)?;
    let version=if !auto && current.is_some() {current.ok_or("未安装")?} else {
        match fetch_version(app,&http,target,channel).await {
            Ok(version)=>version,
            Err(e)=>{ensure_not_cancelled(app)?;warnings.push(format!("{e}，使用本地版本"));current.ok_or(e)?}
        }
    };
    ensure_not_cancelled(app)?;
    install(app,&http,&root,&data.join("packages"),target,channel,&version,|pct,name| {
        ensure_not_cancelled(app)?;
        if !name.is_empty() {progress(app,pct,"正在准备 Roblox 组件",&format!("{channel} · {} · {name}",version.version))?;}
        Ok(())
    }).await
}

