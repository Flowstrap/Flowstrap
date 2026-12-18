use crate::config::AppConfig;
use crate::models::{BiliCredential, SharedDashboard, StatusTone};
use anyhow::{anyhow, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use qrcode::{render::svg, QrCode};
use reqwest::{header, Client};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;
use url::Url;

pub async fn get_or_login_credential(
    client: &Client,
    cfg: &AppConfig,
    dashboard: &SharedDashboard,
) -> Result<BiliCredential> {
    dashboard
        .set_bili_status("校验缓存中", StatusTone::Warn)
        .await;

    if let Some(mut cred) = load_cached_credential(&cfg.bili_credential_cache_file) {
        if verify_credential(client, &cred).await {
            ensure_buvid(client, &mut cred).await;
            let _ = save_credential(&cfg.bili_credential_cache_file, &cred);
            dashboard.set_bili_status("已登录", StatusTone::Ok).await;
            dashboard
                .info(format!(
                    "已读取本地 B 站登录缓存: {}",
                    cfg.bili_credential_cache_file.display()
                ))
                .await;
            return Ok(cred);
        }
        dashboard
            .warn("本地 B 站登录缓存已失效，切换为扫码登录。")
            .await;
    }

    let cred = login_by_qrcode(client, cfg, dashboard).await?;
    if !verify_credential(client, &cred).await {
        dashboard.set_bili_status("异常", StatusTone::Error).await;
        return Err(anyhow!("B 站扫码登录成功但登录态校验失败"));
    }
    dashboard.set_bili_status("已登录", StatusTone::Ok).await;
    Ok(cred)
}

pub fn load_cached_credential(path: &Path) -> Option<BiliCredential> {
    let cred: BiliCredential = crate::vault::read(path).ok()??;
    if cred.is_valid() {
        Some(cred)
    } else {
        None
    }
}

pub fn save_credential(path: &Path, cred: &BiliCredential) -> Result<()> {
    crate::vault::write(path, cred).context("写入 B 站登录缓存失败")
}

pub async fn verify_credential(client: &Client, cred: &BiliCredential) -> bool {
    let resp = client
        .get("https://api.live.bilibili.com/xlive/web-ucenter/user/get_user_info")
        .header(header::COOKIE, cred.cookie_header())
        .header(header::REFERER, "https://live.bilibili.com/")
        .send()
        .await;

    match resp {
        Ok(r) if r.status().is_success() => {
            r.json::<Value>()
                .await
                .ok()
                .and_then(|v| v.get("code").and_then(|c| c.as_i64()))
                == Some(0)
        }
        _ => false,
    }
}

async fn login_by_qrcode(
    client: &Client,
    cfg: &AppConfig,
    dashboard: &SharedDashboard,
) -> Result<BiliCredential> {
    dashboard
        .set_bili_status("扫码登录中", StatusTone::Warn)
        .await;

    loop {
        let gen: Value = client
            .get("https://passport.bilibili.com/x/passport-login/web/qrcode/generate")
            .send()
            .await?
            .json()
            .await?;

        let qr_url = gen
            .pointer("/data/url")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("获取 B 站登录二维码 URL 失败"))?;
        let qrcode_key = gen
            .pointer("/data/qrcode_key")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("获取 qrcode_key 失败"))?
            .to_string();

        // No file association, persistent login image, or terminal QR dump.
        let svg = QrCode::new(qr_url.as_bytes())?
            .render::<svg::Color>()
            .min_dimensions(320, 320)
            .build();
        dashboard.set_qr(Some(format!(
            "data:image/svg+xml;base64,{}",
            STANDARD.encode(svg)
        )));
        dashboard
            .set_bili_status("等待扫码", StatusTone::Info)
            .await;

        let mut last_code: i64 = -1;
        loop {
            let poll: Value = client
                .get("https://passport.bilibili.com/x/passport-login/web/qrcode/poll")
                .query(&[("qrcode_key", qrcode_key.as_str())])
                .send()
                .await?
                .json()
                .await?;

            let code = poll
                .pointer("/data/code")
                .and_then(|v| v.as_i64())
                .unwrap_or(-1);

            if !matches!(code, 86101 | 86090 | 86038 | 0) {
                return Err(anyhow!("B 站扫码状态异常"));
            }
            if code != last_code {
                match code {
                    86101 => dashboard.info("二维码已生成，等待扫码。").await,
                    86090 => {
                        dashboard.set_qr(None);
                        dashboard
                            .set_bili_status("请在手机上确认登录", StatusTone::Info)
                            .await;
                    }
                    86038 => dashboard.warn("二维码已过期，正在自动重新生成。").await,
                    0 => dashboard.info("B 站扫码登录成功！").await,
                    _ => {}
                }
                last_code = code;
            }

            if matches!(code, 86038 | 0) {
                dashboard.set_qr(None);
            }
            if code == 86038 {
                break;
            }
            if code == 0 {
                let callback_url = poll
                    .pointer("/data/url")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let refresh_token = poll
                    .pointer("/data/refresh_token")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();

                let mut cred = parse_credential_from_url(callback_url, refresh_token)?;
                ensure_buvid(client, &mut cred).await;
                save_credential(&cfg.bili_credential_cache_file, &cred)?;
                dashboard
                    .info(format!(
                        "B 站登录信息已缓存到: {}",
                        cfg.bili_credential_cache_file.display()
                    ))
                    .await;
                return Ok(cred);
            }

            tokio::time::sleep(Duration::from_secs(cfg.bili_qr_poll_interval_secs.max(1))).await;
        }
    }
}

fn parse_credential_from_url(raw_url: &str, ac_time_value: String) -> Result<BiliCredential> {
    let parsed = Url::parse(raw_url).context("解析 B 站登录回调 URL 失败")?;
    let mut sessdata = String::new();
    let mut bili_jct = String::new();
    let mut dedeuserid = String::new();

    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "SESSDATA" => sessdata = v.into_owned(),
            "bili_jct" => bili_jct = v.into_owned(),
            "DedeUserID" => dedeuserid = v.into_owned(),
            _ => {}
        }
    }
    let cred = BiliCredential {
        sessdata,
        bili_jct,
        buvid3: String::new(),
        buvid4: String::new(),
        dedeuserid,
        ac_time_value,
    };
    if !cred.is_valid() {
        return Err(anyhow!("登录回调中缺少 SESSDATA 或 bili_jct"));
    }
    Ok(cred)
}

async fn ensure_buvid(client: &Client, cred: &mut BiliCredential) {
    if !cred.buvid3.is_empty() && !cred.buvid4.is_empty() {
        return;
    }
    if let Ok(resp) = client
        .get("https://api.bilibili.com/x/frontend/finger/spi")
        .header(header::COOKIE, cred.cookie_header())
        .send()
        .await
    {
        if let Ok(v) = resp.json::<Value>().await {
            if let Some(b3) = v.pointer("/data/b_3").and_then(|x| x.as_str()) {
                cred.buvid3 = b3.to_string();
            }
            if let Some(b4) = v.pointer("/data/b_4").and_then(|x| x.as_str()) {
                cred.buvid4 = b4.to_string();
            }
        }
    }
}
