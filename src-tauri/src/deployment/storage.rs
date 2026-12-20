//! Roblox deployment storage is independent of launcher preferences, WebView data and
//! account files. Only the native folder picker can change its machine-local pointer.
use super::{require_stopped, Target};
use crate::{
    data_dir, format_bytes, guard_path, io_error, is_link, lock, normal_path, write_json_atomic,
    Phase, RuntimeState,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
#[cfg(windows)]
use windows::{
    core::HSTRING,
    Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW},
};

const PARTS: [&str; 3] = ["clients", "packages", "backups"];
const FOLDER: &str = "Flowstrap-Roblox";
const POINTER: &str = "roblox-location.json";
const MARKER: &str = ".flowstrap-storage";

#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Location {
    root: PathBuf,
    stamp: String,
}

fn configured(data: &Path) -> Result<Option<Location>, String> {
    let file = data.join(POINTER);
    guard_path(&file)?;
    match File::open(file) {
        Ok(f) => serde_json::from_reader(f.take(8192))
            .map_err(|_| "Roblox 安装位置记录损坏，未切换到默认目录".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("无法读取 Roblox 安装位置：{e}")),
    }
}

fn validate_custom(path: &Path) -> Result<(), String> {
    if !path.is_absolute()
        || !path
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case(FOLDER))
    {
        return Err("请选择本地磁盘上的文件夹".into());
    }
    #[cfg(windows)]
    {
        crate::installer::check_directory(path)
            .map_err(|_| "请选择路径较短、不含链接的本地目录".to_string())?;
        let drive = path.ancestors().last().ok_or("找不到目标磁盘")?;
        // DRIVE_REMOVABLE or DRIVE_FIXED only. Never resolve a network share.
        if !matches!(unsafe { GetDriveTypeW(&HSTRING::from(drive)) }, 2 | 3) {
            return Err(format!("请连接本地磁盘：{}", drive.display()));
        }
    }
    guard_path(path)
}

fn resolve(data: &Path) -> Result<PathBuf, String> {
    let Some(loc) = configured(data)? else {
        return Ok(data.to_owned());
    };
    validate_custom(&loc.root)?;
    let marker = loc.root.join(MARKER);
    guard_path(&marker)?;
    // Do not install on C: (or a different removable drive with the same letter)
    // if the selected volume is not mounted.
    if !loc.stamp.starts_with(".move-")
        || !fs::metadata(&marker).is_ok_and(|m| m.is_file() && m.len() == loc.stamp.len() as u64)
        || !fs::read_to_string(marker).is_ok_and(|s| s == loc.stamp)
    {
        return Err(format!(
            "无法确认 Roblox 安装位置，请连接原磁盘并检查目录：{}",
            loc.root.display()
        ));
    }
    Ok(loc.root)
}

pub(crate) fn root(app: &AppHandle) -> Result<PathBuf, String> {
    resolve(&data_dir(app)?)
}

// Browser protocol launches can run in another Flowstrap process. Serialize all
// writers across processes from before resolving the root until after publication.
fn acquire(data: &Path) -> Result<File, String> {
    let file = data.join("roblox-files.lock");
    guard_path(&file)?;
    fs::create_dir_all(data).map_err(io_error)?;
    let mut options = OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    options
        .create(true)
        .truncate(false)
        .write(true)
        .open(file)
        .map_err(|e| format!("无法锁定 Roblox 文件，请检查目录权限或等待其他启动器完成操作：{e}"))
}

pub(crate) fn lease(app: &AppHandle) -> Result<File, String> {
    acquire(&data_dir(app)?)
}

#[derive(Debug)]
struct Entry {
    relative: PathBuf,
    len: u64,
    modified: SystemTime,
    dir: bool,
}

#[derive(Default)]
struct Inventory {
    entries: Vec<Entry>,
    bytes: u64,
}

impl Inventory {
    fn scan(root: &Path) -> Result<Self, String> {
        let mut files = Self::default();
        for part in PARTS {
            let path = root.join(part);
            guard_path(&path)?;
            if path.try_exists().map_err(io_error)? {
                if !path.is_dir() {
                    return Err(format!("不是目录：{}", path.display()));
                }
                files.add(
                    root,
                    PathBuf::from(part),
                    fs::symlink_metadata(path).map_err(io_error)?,
                )?;
            }
        }
        Ok(files)
    }
    // Directory timestamps change as their children are created. Compare their
    // paths and types, but use the last write time of every verified file.
    fn manifest(&self) -> HashMap<&Path, (u64, Option<SystemTime>)> {
        self.entries
            .iter()
            .map(|e| {
                (
                    e.relative.as_path(),
                    (e.len, (!e.dir).then_some(e.modified)),
                )
            })
            .collect()
    }
    fn add(&mut self, root: &Path, relative: PathBuf, meta: fs::Metadata) -> Result<(), String> {
        let path = root.join(&relative);
        if is_link(&meta)
            || (!meta.is_dir() && !meta.is_file())
            || !normal_path(Path::new(relative.file_name().unwrap()))
        {
            return Err(format!("不能迁移链接或特殊文件：{}", path.display()));
        }
        let dir = meta.is_dir();
        let len = if dir { 0 } else { meta.len() };
        self.bytes = self.bytes.checked_add(len).ok_or("文件总大小无效")?;
        self.entries.push(Entry {
            relative: relative.clone(),
            len,
            modified: meta.modified().map_err(io_error)?,
            dir,
        });
        if dir {
            for entry in fs::read_dir(path).map_err(io_error)? {
                // Windows already supplies this metadata with directory enumeration.
                let entry = entry.map_err(io_error)?;
                self.add(
                    root,
                    relative.join(entry.file_name()),
                    entry.metadata().map_err(io_error)?,
                )?;
            }
        }
        Ok(())
    }
}

fn matches_entry(path: &Path, item: &Entry) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| {
        !is_link(&m)
            && m.is_file()
            && m.len() == item.len
            && m.modified().ok() == Some(item.modified)
    })
}

fn copy_checked(src: &Path, dest: &Path, len: u64, buf: &mut [u8]) -> Result<SystemTime, String> {
    let mut input = File::open(src).map_err(io_error)?;
    let mut out = File::create_new(dest).map_err(io_error)?;
    let mut digest = Sha256::new();
    let mut size = 0;
    loop {
        let n = input.read(buf).map_err(io_error)?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(io_error)?;
        size += n as u64;
    }
    // A drive flush per tiny asset serializes thousands of seeks on HDDs.
    // Close and re-read every copy; explicitly sync large packages and the
    // marker/pointer before retiring anything at the source.
    if len >= 1024 * 1024 {
        out.sync_all().map_err(io_error)?;
    }
    drop(out);
    let mut check = Sha256::new();
    let mut read_back = File::open(dest).map_err(io_error)?;
    let mut copied = 0;
    loop {
        let n = read_back.read(buf).map_err(io_error)?;
        if n == 0 {
            break;
        }
        check.update(&buf[..n]);
        copied += n as u64;
    }
    if size != len || copied != len || digest.finalize() != check.finalize() {
        return Err(format!("文件校验失败：{}", src.display()));
    }
    read_back
        .metadata()
        .and_then(|m| m.modified())
        .map_err(io_error)
}

fn target_folder(parent: &Path) -> PathBuf {
    if parent
        .file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case(FOLDER))
    {
        parent.to_owned()
    } else {
        parent.join(FOLDER)
    }
}

fn canonical(path: &Path) -> Result<PathBuf, String> {
    let p = fs::canonicalize(path).map_err(io_error)?;
    #[cfg(windows)]
    let p = PathBuf::from(p.to_string_lossy().to_lowercase());
    Ok(p)
}

fn check_target(data: &Path, from: &Path, to: &Path, bytes: u64) -> Result<(), String> {
    let default = to == data;
    if !default {
        validate_custom(to)?;
    }
    guard_path(to)?;
    let exists = to.try_exists().map_err(io_error)?;
    let volume = if exists {
        to
    } else {
        to.parent().ok_or("目标目录无效")?
    };
    let dest = if exists {
        canonical(to)?
    } else {
        canonical(volume)?.join(FOLDER.to_lowercase())
    };
    let src = canonical(from)?;
    if src == dest {
        return Err("已经在使用这个安装位置".into());
    }
    if dest.starts_with(&src)
        || src.starts_with(&dest)
        || (!default && dest.starts_with(canonical(data)?))
    {
        return Err("请选择 Flowstrap 数据目录和当前安装位置以外的文件夹".into());
    }
    // Never let the launcher's ordinary cache cleaner own the game install.
    if let Some(roblox) = crate::roblox_root() {
        for name in ["Downloads", "logs"] {
            let cache = roblox.join(name);
            if cache.is_dir() && dest.starts_with(canonical(&cache)?) {
                return Err("不能把游戏安装在 Roblox 缓存或日志目录里".into());
            }
        }
    }
    if default {
        for part in PARTS {
            let path = to.join(part);
            guard_path(&path)?;
            if path.try_exists().map_err(io_error)? {
                return Err(format!("默认目录中已有文件，请先检查 {}", path.display()));
            }
        }
    } else if exists && fs::read_dir(to).map_err(io_error)?.next().is_some() {
        return Err(format!("目标目录不为空，未覆盖任何文件：{}", to.display()));
    }
    #[cfg(windows)]
    {
        let mut free = 0;
        unsafe { GetDiskFreeSpaceExW(&HSTRING::from(volume), Some(&mut free), None, None) }
            .map_err(|e| format!("无法检查目标磁盘空间：{e}"))?;
        if free < bytes {
            return Err(format!(
                "目标磁盘空间不足，需要 {}，可用 {}",
                format_bytes(bytes),
                format_bytes(free)
            ));
        }
    }
    Ok(())
}

// Delete only the entries actually copied, never recursively delete either root.
// A new/changed item, a lock, or a replaced drive is a cleanup warning, not a
// reason to roll back an already committed installation.
fn cleanup(from: &Path, to: &Path, files: &Inventory, progress: &mut impl FnMut(u8, &str)) -> bool {
    let mut ok = true;
    let mut last = 0;
    for (i, item) in files.entries.iter().rev().enumerate() {
        let pct = 90 + (i * 10 / files.entries.len()) as u8;
        if pct != last {
            last = pct;
            progress(pct, "正在清理原位置");
        }
        let old = from.join(&item.relative);
        let new = to.join(&item.relative);
        if guard_path(&old).is_err() || guard_path(&new).is_err() {
            ok = false;
            continue;
        }
        if item.dir {
            ok &= fs::remove_dir(old).is_ok();
        } else if matches_entry(&old, item)
            && fs::metadata(&new).is_ok_and(|m| m.is_file() && m.len() == item.len)
        {
            ok &= fs::remove_file(old).is_ok();
        } else {
            ok = false
        }
    }
    ok
}

fn move_files(
    data: &Path,
    from: &Path,
    to: &Path,
    files: &Inventory,
    mut progress: impl FnMut(u8, &str),
    checkpoint: impl Fn(bool) -> Result<(), String>,
) -> Result<bool, String> {
    check_target(data, from, to, files.bytes)?;
    let custom = to != data;
    if !to.exists() {
        fs::create_dir(to).map_err(|e| format!("无法创建目标目录：{e}"))?
    }
    guard_path(to)?;
    let stage = tempfile::Builder::new()
        .prefix(".move-")
        .tempdir_in(to)
        .map_err(io_error)?;
    let mut buf = vec![0u8; 256 * 1024];
    let mut bytes = 0u64;
    let mut last = 0;
    let mut last_parent = PathBuf::new();
    let mut verified = files.manifest();
    for (index, item) in files.entries.iter().enumerate() {
        checkpoint(false)?;
        let src = from.join(&item.relative);
        let dest = stage.path().join(&item.relative);
        if item.dir {
            guard_path(&src)?;
            guard_path(&dest)?;
            fs::create_dir(&dest).map_err(io_error)?;
        } else {
            let parent = src.parent().ok_or("无效的源目录")?;
            if parent != last_parent {
                guard_path(parent)?;
                guard_path(dest.parent().ok_or("无效的目标目录")?)?;
                last_parent = parent.to_owned();
            }
            if !matches_entry(&src, item) {
                return Err(format!("迁移期间文件发生变化：{}", src.display()));
            }
            let modified = copy_checked(&src, &dest, item.len, &mut buf)?;
            verified.insert(&item.relative, (item.len, Some(modified)));
            bytes += item.len;
            // Small assets dominate file count; big packages dominate bytes.
            let pct = (bytes.saturating_mul(58) / files.bytes.max(1)) as u8
                + (index * 30 / files.entries.len()) as u8;
            if pct != last {
                last = pct;
                progress(pct, "正在复制并校验 Roblox 文件");
            }
        }
    }
    checkpoint(false)?;
    progress(88, "正在核对迁移清单");
    if Inventory::scan(from)?.manifest() != files.manifest() {
        return Err("迁移期间原文件已变更，未切换安装位置，请重试".into());
    }
    checkpoint(false)?;
    if Inventory::scan(stage.path())?.manifest() != verified {
        return Err("迁移期间目标文件已变更，未切换安装位置，请重试".into());
    }
    checkpoint(true)?;
    if resolve(data)? != from {
        return Err("安装位置已变更，请重试".into());
    }
    progress(89, "正在切换安装位置");
    let mut parts: Vec<&str> = PARTS
        .iter()
        .copied()
        .filter(|part| verified.contains_key(Path::new(part)))
        .collect();
    let pointer = if custom {
        let stamp = stage
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        crate::write_text_atomic(&stage.path().join(MARKER), &stamp)?;
        parts.push(MARKER);
        Some(Location {
            root: to.to_owned(),
            stamp,
        })
    } else {
        None
    };
    // Keep originals until every tree and finally the location pointer are published.
    let mut published = Vec::new();
    let commit = (|| {
        for part in parts {
            let dest = to.join(part);
            guard_path(&dest)?;
            if dest.try_exists().map_err(io_error)? {
                return Err(format!("目标目录已存在：{}", dest.display()));
            }
            fs::rename(stage.path().join(part), dest).map_err(io_error)?;
            published.push(part);
        }
        write_json_atomic(&data.join(POINTER), &json!(pointer))
    })();
    if let Err(e) = commit {
        for part in published.into_iter().rev() {
            let _ = fs::rename(to.join(part), stage.path().join(part));
        }
        return Err(format!("切换失败，原安装仍可用：{e}"));
    }
    let mut clean = resolve(data).is_ok_and(|p| p == to) && cleanup(from, to, files, &mut progress);
    if clean && from != data {
        clean = fs::remove_file(from.join(MARKER)).is_ok();
        let _ = fs::remove_dir(from); // Only the empty, dedicated folder, not its parent.
    }
    progress(100, "安装位置已更新");
    Ok(clean)
}

#[tauri::command]
pub(crate) async fn roblox_storage(app: AppHandle) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data = data_dir(&app)?;
        let path = match resolve(&data) {
            Ok(path) => path,
            Err(error) => return Ok(json!({"unavailable":true,"warning":error})),
        };
        let bytes = Inventory::scan(&path)?.bytes;
        Ok(json!({"path":path,"custom":path!=data,"bytes":bytes}))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn stopped() -> Result<(), String> {
    require_stopped(Target::Player)?;
    require_stopped(Target::Studio)
}

struct Moving<'a>(&'a RuntimeState);
impl Drop for Moving<'_> {
    fn drop(&mut self) {
        *lock(&self.0.launch) = Phase::Idle;
    }
}

#[tauri::command]
pub(crate) fn cancel_roblox_move(state: tauri::State<'_, RuntimeState>) -> Result<(), String> {
    let mut phase = lock(&state.launch);
    if *phase != Phase::Moving {
        return Err("已开始切换安装位置，无法取消".into());
    }
    *phase = Phase::MoveCancelled;
    Ok(())
}

fn checkpoint(state: &RuntimeState, publish: bool) -> Result<(), String> {
    let mut phase = lock(&state.launch);
    if *phase != Phase::Moving {
        return Err("已取消迁移，原文件未变更".into());
    }
    if publish {
        *phase = Phase::FinishingMove;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn relocate_roblox(app: AppHandle, reset: bool) -> Result<Option<Value>, String> {
    tauri::async_runtime::spawn_blocking(move || relocate_with_dialog(&app, reset))
        .await
        .map_err(|e| e.to_string())?
}

fn relocate_with_dialog(app: &AppHandle, reset: bool) -> Result<Option<Value>, String> {
    let main = app.get_webview_window("main").ok_or("主窗口已关闭")?;
    let data = data_dir(app)?;
    stopped()?;
    let to = if reset {
        data.clone()
    } else {
        let Some(chosen) = app
            .dialog()
            .file()
            .set_parent(&main)
            .set_title("选择存放 Roblox 的文件夹")
            .blocking_pick_folder()
        else {
            return Ok(None);
        };
        target_folder(&chosen.into_path().map_err(|_| "请选择本地文件夹")?)
    };
    let state = app.state::<RuntimeState>();
    let _files = state
        .files
        .try_lock()
        .map_err(|_| "正在操作客户端文件，请稍后重试")?;
    let _lease = acquire(&data)?;
    {
        let mut phase = lock(&state.launch);
        if *phase != Phase::Idle {
            return Err("请等待当前启动或更新任务完成".into());
        }
        *phase = Phase::Moving;
    }
    let _moving = Moving(&state);
    let from = match resolve(&data) {
        Ok(path) => path,
        Err(error) if reset => {
            let prompt = format!("{error}\n\n是否改用默认位置 {}？原磁盘上的文件不会被迁移或删除，下次可能需要重新下载。", data.display());
            if !app
                .dialog()
                .message(prompt)
                .parent(&main)
                .title("恢复 Roblox 默认安装位置")
                .buttons(MessageDialogButtons::OkCancelCustom(
                    "改用默认位置".into(),
                    "取消".into(),
                ))
                .blocking_show()
            {
                return Ok(None);
            }
            stopped()?;
            checkpoint(&state, true)?;
            if resolve(&data).is_ok() {
                return Err("安装目录已可用，请重新确认迁移".into());
            }
            let bytes = Inventory::scan(&data)?.bytes;
            write_json_atomic(&data.join(POINTER), &Value::Null)?;
            return Ok(Some(
                json!({"path":data,"custom":false,"bytes":bytes,"warning":"已改用默认位置，原磁盘上的文件未迁移。"}),
            ));
        }
        Err(error) => return Err(error),
    };
    let files = Inventory::scan(&from)?;
    check_target(&data, &from, &to, files.bytes)?;
    let (button, description) = if files.entries.is_empty() {
        (
            "使用此位置",
            format!(
                "Roblox Player、Studio 和安装包缓存将保存到：\n{}",
                to.display()
            ),
        )
    } else {
        let text = format!(
            "迁移 Player、Studio、安装包缓存和资源备份（{}）\n\n原位置：{}\n新位置：{}\n\n校验通过后清理原位置的游戏文件。设置和账号不变。",
            format_bytes(files.bytes), from.display(), to.display()
        );
        ("开始迁移", text)
    };
    if !app
        .dialog()
        .message(description)
        .parent(&main)
        .title("更改 Roblox 安装位置")
        .buttons(MessageDialogButtons::OkCancelCustom(
            button.into(),
            "取消".into(),
        ))
        .blocking_show()
    {
        return Ok(None);
    }
    stopped()?;
    let progress = |percent: u8, label: &str| {
        let _ = app.emit_to(
            "main",
            "flowstrap:storage-progress",
            json!({"percent":percent,"label":label}),
        );
    };
    progress(0, "正在复制并校验 Roblox 文件");
    let clean = move_files(&data, &from, &to, &files, progress, |publish| {
        if publish {
            stopped()?;
        }
        checkpoint(&state, publish)
    })?;
    let warning =
        (!clean).then(|| format!("已切换位置，部分旧文件未清理，请检查 {}", from.display()));
    Ok(Some(
        json!({"path":to,"custom":!reset,"bytes":files.bytes,"warning":warning}),
    ))
}

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;
