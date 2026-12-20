use crate::bilibili::wbi::{fetch_wbi_mixin_key, sign_wbi_params};
use crate::models::BiliCredential;
use anyhow::{anyhow, Result};
use reqwest::{header, Client};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

const BILI_WEB_LOCATION: &str = "444.8";

#[derive(Debug, Clone)]
pub struct DanmuHost {
    pub host: String,
    pub wss_port: u16,
}

#[derive(Debug, Clone)]
pub struct DanmuServerInfo {
    pub token: String,
    pub hosts: Vec<DanmuHost>,
}

pub struct RoomInfo {
    pub id: u64,
    pub owner: u64,
    pub live_status: Option<u64>,
}

pub async fn get_room_info(client: &Client, room_id: u64) -> Result<RoomInfo, &'static str> {
    const UNAVAILABLE: &str = "无法获取直播间信息，请稍后重试。";
    // Resolve short room numbers, too. The room owner isn't the login identity.
    let resp: Value = client
        .get("https://api.live.bilibili.com/room/v1/Room/room_init")
        .query(&[("id", room_id)])
        .header(header::REFERER, "https://live.bilibili.com/")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| UNAVAILABLE)?
        .json()
        .await
        .map_err(|_| UNAVAILABLE)?;

    match resp["code"].as_i64() {
        Some(0) => {
            let data = &resp["data"];
            let id = data["room_id"]
                .as_u64()
                .filter(|id| *id != 0)
                .ok_or(UNAVAILABLE)?;
            // Missing owner or status must not break the existing friend assistant.
            Ok(RoomInfo {
                id,
                owner: data["uid"].as_u64().unwrap_or_default(),
                live_status: data["live_status"].as_u64(),
            })
        }
        Some(-400 | -404 | 60004 | 19002003) => Err("未找到直播间，请检查直播间号。"),
        _ => Err(UNAVAILABLE),
    }
}

async fn ensure_cookie_with_buvid3(client: &Client, cred: &BiliCredential) -> String {
    let mut cookie = cred.cookie_header();
    if !cred.buvid3.trim().is_empty() {
        return cookie;
    }
    if let Ok(resp) = client
        .get("https://api.bilibili.com/x/frontend/finger/spi")
        .header(header::REFERER, "https://live.bilibili.com/")
        .send()
        .await
    {
        if let Ok(val) = resp.json::<Value>().await {
            if let Some(b3) = val.pointer("/data/b_3").and_then(|v| v.as_str()) {
                if !b3.trim().is_empty() {
                    if !cookie.is_empty() {
                        cookie.push_str("; ");
                    }
                    cookie.push_str(&format!("buvid3={}", b3.trim()));
                }
            }
        }
    }
    cookie
}

pub async fn get_danmu_info(
    client: &Client,
    cred: &BiliCredential,
    real_room_id: u64,
) -> Result<DanmuServerInfo> {
    let cookie = ensure_cookie_with_buvid3(client, cred).await;
    let mixin = fetch_wbi_mixin_key(client, &cookie).await?;
    let query = sign_wbi_params(
        &[
            ("id", real_room_id.to_string()),
            ("type", "0".to_string()),
            ("web_location", BILI_WEB_LOCATION.to_string()),
        ],
        &mixin,
    );
    let url = format!("https://api.live.bilibili.com/xlive/web-room/v1/index/getDanmuInfo?{query}");

    let resp: Value = client
        .get(&url)
        .header(header::COOKIE, &cookie)
        .header(header::ORIGIN, "https://live.bilibili.com")
        .header(
            header::REFERER,
            format!("https://live.bilibili.com/{real_room_id}"),
        )
        .send()
        .await?
        .json()
        .await?;

    if resp.get("code").and_then(|c| c.as_i64()) != Some(0) {
        return Err(anyhow!("获取弹幕服务器信息失败: {resp}"));
    }

    let token = resp
        .pointer("/data/token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("getDanmuInfo 响应缺少 token"))?
        .to_string();

    let mut hosts = Vec::new();
    if let Some(arr) = resp.pointer("/data/host_list").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(host) = item.get("host").and_then(|v| v.as_str()) {
                let wss_port = item.get("wss_port").and_then(|v| v.as_u64()).unwrap_or(443) as u16;
                hosts.push(DanmuHost {
                    host: host.to_string(),
                    wss_port,
                });
            }
        }
    }
    if hosts.is_empty() {
        hosts.push(DanmuHost {
            host: "broadcastlv.chat.bilibili.com".into(),
            wss_port: 443,
        });
    }

    Ok(DanmuServerInfo { token, hosts })
}

pub async fn send_danmaku(
    client: &Client,
    cred: &BiliCredential,
    real_room_id: u64,
    text: &str,
) -> Result<()> {
    let cookie = ensure_cookie_with_buvid3(client, cred).await;
    let url = match fetch_wbi_mixin_key(client, &cookie).await {
        Ok(mixin) => {
            let query = sign_wbi_params(&[("web_location", BILI_WEB_LOCATION.to_string())], &mixin);
            format!("https://api.live.bilibili.com/msg/send?{query}")
        }
        Err(_) => "https://api.live.bilibili.com/msg/send".to_string(),
    };

    let rnd = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        .to_string();

    let form = [
        ("bubble", "0".to_string()),
        ("msg", text.to_string()),
        ("color", "16777215".to_string()),
        ("mode", "1".to_string()),
        ("fontsize", "25".to_string()),
        ("rnd", rnd),
        ("roomid", real_room_id.to_string()),
        ("csrf", cred.bili_jct.clone()),
        ("csrf_token", cred.bili_jct.clone()),
    ];

    let resp: Value = client
        .post(&url)
        .header(header::COOKIE, &cookie)
        .header(header::ORIGIN, "https://live.bilibili.com")
        .header(
            header::REFERER,
            format!("https://live.bilibili.com/{real_room_id}"),
        )
        .form(&form)
        .send()
        .await?
        .json()
        .await?;

    if resp.get("code").and_then(|c| c.as_i64()) != Some(0) {
        return Err(anyhow!("发送弹幕接口返回错误: {resp}"));
    }
    Ok(())
}
