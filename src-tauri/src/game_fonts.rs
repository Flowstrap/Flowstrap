//! Player fonts are local overlays, never OS font installations. A config can
//! reference an imported blob by digest, but cannot supply a filesystem path.
use super::{data_dir, guard_path, io_error, normal_path, write_bytes};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{borrow::Cow, fs, io::Read, path::Path};
use tauri::{
    ipc::{InvokeBody, Request, Response},
    AppHandle,
};
use ttf_parser::Face;

const MAX_BYTES: usize = 64 * 1024 * 1024;
const FAMILY_DIR: &str = "content/fonts/families";
const ASSET: &str = "rbxasset://fonts/CustomFont.ttf";

fn valid_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

pub fn validate_config(cfg: &Value) -> Result<(), String> {
    if !matches!(cfg["fontScope"].as_str(), Some("all" | "builder")) {
        return Err("无效的游戏字体替换范围".into());
    }
    let custom = &cfg["customFont"];
    if (!custom.is_null() || cfg["font"] == "Custom")
        && (!custom["id"].as_str().is_some_and(valid_id)
            || !custom["name"].as_str().is_some_and(|s| {
                !s.trim().is_empty()
                    && s.chars().count() <= 128
                    && !s.contains(['/', '\\', ':'])
                    && !s.chars().any(char::is_control)
            }))
    {
        return Err("自定义字体信息无效，请重新选择字体文件".into());
    }
    match cfg["font"].as_str() {
        Some("Builder Sans" | "Inter" | "Noto Sans SC" | "JetBrains Mono" | "Custom") => Ok(()),
        _ => Err("无效的游戏字体".into()),
    }
}

pub fn display_name(cfg: &Value) -> &str {
    if cfg["font"] == "Custom" {
        cfg["customFont"]["name"].as_str().unwrap_or("自定义字体")
    } else {
        cfg["font"].as_str().unwrap_or_default()
    }
}

fn parse(bytes: &[u8]) -> Result<Face<'_>, String> {
    if bytes.len() > MAX_BYTES {
        return Err("字体不能超过 64 MiB".into());
    }
    // Like Player, use the first face of a collection. Skip bitmap-only and
    // symbol-only files without a usable Unicode text mapping.
    let face = Face::parse(bytes, 0)
        .map_err(|_| "字体文件损坏或格式不支持，请选择 TTF、OTF 或 TTC 文件")?;
    let tables = face.tables();
    if (tables.glyf.is_none() && tables.cff.is_none() && tables.cff2.is_none())
        || !tables
            .cmap
            .is_some_and(|map| map.subtables.into_iter().any(|s| s.is_unicode()))
    {
        return Err("字体缺少文字映射或可用的字形轮廓".into());
    }
    Ok(face)
}

fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

fn store(root: &Path, bytes: &[u8]) -> Result<String, String> {
    parse(bytes)?;
    let id = digest(bytes);
    // Content-addressed filenames keep the saved selection intact until the
    // user decides to save, even after trying a different font.
    write_bytes(&root.join(&id), bytes)?;
    Ok(id)
}

fn read(root: &Path, id: &str) -> Result<Vec<u8>, String> {
    if !valid_id(id) {
        return Err("无效的字体标识".into());
    }
    let path = root.join(id);
    guard_path(&path)?;
    if !path.is_file() {
        return Err("找不到自定义字体，请在 Mods 中重新导入或恢复默认".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(io_error)?
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() > MAX_BYTES || digest(&bytes) != id {
        return Err("已导入的字体发生变化，请重新导入".into());
    }
    parse(&bytes)?;
    Ok(bytes)
}

#[tauri::command]
pub async fn import_game_font(app: AppHandle, request: Request<'_>) -> Result<String, String> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("未收到字体文件".into());
    };
    store(&data_dir(&app)?.join("fonts"), bytes)
}

#[tauri::command]
pub async fn read_game_font(app: AppHandle, id: String) -> Result<Response, String> {
    read(&data_dir(&app)?.join("fonts"), &id).map(Response::new)
}

pub type Asset = (String, Cow<'static, [u8]>);

pub fn overlays(
    root: &Path,
    dir: &Path,
    cfg: &Value,
    check: &impl Fn() -> Result<(), String>,
) -> Result<Vec<Asset>, String> {
    let bytes: Cow<'static, [u8]> = match cfg["font"].as_str() {
        Some("Builder Sans") => return Ok(Vec::new()),
        Some("Inter") => Cow::Borrowed(include_bytes!("../../public/fonts/inter.ttf")),
        Some("JetBrains Mono") => {
            Cow::Borrowed(include_bytes!("../../public/fonts/jetbrainsmono.ttf"))
        }
        Some("Noto Sans SC") => Cow::Borrowed(include_bytes!("../../public/fonts/notosanssc.ttf")),
        Some("Custom") => Cow::Owned(read(
            root,
            cfg["customFont"]["id"].as_str().ok_or("缺少字体标识")?,
        )?),
        _ => return Err("无效的游戏字体".into()),
    };
    let face = parse(&bytes)?;
    let cjk = face.glyph_index('中').is_some();
    let families = dir.join(FAMILY_DIR);
    guard_path(&families)?;
    let mut output = Vec::new();
    let mut has_builder = false;
    for entry in fs::read_dir(&families).map_err(io_error)? {
        check()?;
        let entry = entry.map_err(io_error)?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "无效的字体文件名")?;
        let key = name.to_ascii_lowercase();
        let builder = key == "buildersans.json";
        if !key.ends_with(".json")
            || (!builder && cfg["fontScope"] != "all")
            || key.contains("emoji")
            || key.contains("icon")
            || key.contains("symbol")
            || (key.contains("fallback") && !(key == "notosanscjkfallback.json" && cjk))
        {
            continue;
        }
        let path = entry.path();
        guard_path(&path)?;
        if !normal_path(Path::new(&name))
            || !path.is_file()
            || entry.metadata().map_err(io_error)?.len() > 1 << 20
        {
            return Err(format!("无效的客户端字体定义：{name}"));
        }
        let raw = fs::read(&path).map_err(io_error)?;
        let mut family: Value =
            serde_json::from_slice(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw))
                .map_err(|e| format!("无法读取字体 {name}：{e}"))?;
        let Some(faces) = family["faces"]
            .as_array_mut()
            .filter(|items| !items.is_empty())
        else {
            continue;
        };
        for item in faces {
            if !item["assetId"].is_string() {
                return Err(format!("字体引用无效：{name}"));
            }
            item["assetId"] = ASSET.into();
        }
        has_builder |= builder;
        output.push((
            format!("{FAMILY_DIR}/{name}"),
            Cow::Owned(serde_json::to_vec(&family).map_err(|e| e.to_string())?),
        ));
    }
    if !has_builder {
        return Err("缺少有效的 Builder Sans 定义，未应用字体".into());
    }
    output.push(("content/fonts/CustomFont.ttf".into(), bytes));
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{default_config, normalize_config, resources};
    use serde_json::json;

    const INTER: &[u8] = include_bytes!("../../public/fonts/inter.ttf");
    const ORIGINAL: &[u8] = br#"{"name":"Game","faces":[{"weight":400,"style":"Normal","assetId":"old.ttf"},{"weight":700,"style":"Italic","assetId":"bold.ttf"}]}"#;

    #[test]
    fn fonts_are_validated_and_referenced_only_by_digest() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        assert!(store(root, b"not a font").is_err());
        let id = store(root, INTER).unwrap();
        assert_eq!(read(root, &id).unwrap(), INTER);
        assert!(read(root, "../config.json").is_err());
        let mut cfg = default_config();
        cfg["font"] = "Custom".into();
        assert!(validate_config(&cfg).is_err());
        cfg["customFont"] = json!({"id":id,"name":"C:/private.ttf"});
        assert!(validate_config(&cfg).is_err());
        cfg["customFont"]["name"] = "示例.ttf".into();
        validate_config(&cfg).unwrap();
        fs::write(root.join(&id), b"modified").unwrap();
        assert!(read(root, &id).is_err());
        assert_eq!(
            normalize_config(json!({"font":"Inter"})).unwrap()["fontScope"],
            "builder"
        );
    }

    #[test]
    fn scopes_preserve_icons_and_fallbacks_and_restore_originals() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("player");
        let fonts = tmp.path().join("fonts");
        let backup = tmp.path().join("backups");
        let mods = tmp.path().join("mods");
        let families = dir.join(FAMILY_DIR);
        fs::create_dir_all(&families).unwrap();
        fs::create_dir(&mods).unwrap();
        let files = [
            "BuilderSans",
            "SourceSansPro",
            "Icons",
            "NotoSansCJKFallback",
            "Emoji",
        ];
        for name in files {
            fs::write(families.join(format!("{name}.json")), ORIGINAL).unwrap();
        }
        let family = |name: &str| fs::read(families.join(format!("{name}.json"))).unwrap();
        let apply =
            |cfg: &Value| resources::apply(&mods, &fonts, &dir, &backup, cfg, &|| Ok(())).unwrap();
        let asset = dir.join("content/fonts/CustomFont.ttf");
        let mut cfg = default_config();
        cfg["font"] = "Custom".into();
        cfg["customFont"] = json!({"id":store(&fonts, INTER).unwrap(),"name":"Inter.ttf"});
        apply(&cfg);
        assert_eq!(fs::read(&asset).unwrap(), INTER);
        for name in ["BuilderSans", "SourceSansPro"] {
            let def: Value = serde_json::from_slice(&family(name)).unwrap();
            assert_eq!(def["faces"][0]["assetId"], ASSET);
            assert_eq!(def["faces"][1]["assetId"], ASSET);
            assert_eq!(def["faces"][1]["weight"], 700);
            assert_eq!(def["faces"][1]["style"], "Italic");
        }
        for name in ["Icons", "NotoSansCJKFallback", "Emoji"] {
            assert_eq!(family(name), ORIGINAL);
        }
        cfg["fontScope"] = "builder".into();
        apply(&cfg);
        assert_ne!(family("BuilderSans"), ORIGINAL);
        assert_eq!(family("SourceSansPro"), ORIGINAL);
        cfg["fontScope"] = "all".into();
        cfg["font"] = "Noto Sans SC".into();
        apply(&cfg);
        assert_ne!(family("NotoSansCJKFallback"), ORIGINAL);
        apply(&default_config());
        for name in files {
            assert_eq!(family(name), ORIGINAL);
        }
        assert!(!asset.exists());
        assert!(!backup.join("overlays.json").exists());
    }
}
