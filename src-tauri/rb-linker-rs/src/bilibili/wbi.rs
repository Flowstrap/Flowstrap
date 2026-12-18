use anyhow::{anyhow, Result};
use md5::{Digest, Md5};
use reqwest::{header, Client};
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

const MIXIN_KEY_ENC_TAB: [usize; 64] = [
    46, 47, 18, 2, 53, 8, 23, 32, 15, 50, 10, 31, 58, 3, 45, 35, 27, 43, 5, 49, 33, 9, 42, 19, 29,
    28, 14, 39, 12, 38, 41, 13, 37, 48, 7, 16, 24, 55, 40, 61, 26, 17, 0, 1, 60, 51, 30, 4, 22, 25,
    54, 21, 56, 59, 6, 63, 57, 62, 11, 36, 20, 34, 44, 52,
];

pub async fn fetch_wbi_mixin_key(client: &Client, cookie_header: &str) -> Result<String> {
    let resp: Value = client
        .get("https://api.bilibili.com/x/web-interface/nav")
        .header(header::COOKIE, cookie_header)
        .header(header::REFERER, "https://www.bilibili.com/")
        .send()
        .await?
        .json()
        .await?;

    let wbi_img = resp
        .pointer("/data/wbi_img")
        .ok_or_else(|| anyhow!("获取 WBI 密钥失败: 缺少 wbi_img"))?;
    let img_url = wbi_img["img_url"].as_str().unwrap_or_default();
    let sub_url = wbi_img["sub_url"].as_str().unwrap_or_default();

    let img_key = extract_stem(img_url);
    let sub_key = extract_stem(sub_url);
    let raw: Vec<char> = format!("{img_key}{sub_key}").chars().collect();
    if raw.len() < 64 {
        return Err(anyhow!("WBI 原始密钥长度不足"));
    }

    let mixin: String = MIXIN_KEY_ENC_TAB
        .iter()
        .take(32)
        .filter_map(|&idx| raw.get(idx))
        .collect();
    Ok(mixin)
}

pub fn sign_wbi_params(params: &[(&str, String)], mixin_key: &str) -> String {
    let wts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        .to_string();

    let mut sorted: BTreeMap<String, String> = BTreeMap::new();
    for (k, v) in params {
        let cleaned: String = v
            .chars()
            .filter(|c| !matches!(c, '!' | '\'' | '(' | ')' | '*'))
            .collect();
        sorted.insert((*k).to_string(), cleaned);
    }
    sorted.insert("wts".into(), wts);

    let query: String = sorted
        .iter()
        .map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(v)))
        .collect::<Vec<_>>()
        .join("&");

    let mut hasher = Md5::new();
    hasher.update(format!("{query}{mixin_key}").as_bytes());
    let w_rid = format!("{:x}", hasher.finalize());
    format!("{query}&w_rid={w_rid}")
}

fn extract_stem(url: &str) -> String {
    url.rsplit('/')
        .next()
        .unwrap_or_default()
        .split('.')
        .next()
        .unwrap_or_default()
        .to_string()
}
