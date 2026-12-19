use crate::config::AppConfig;
use crate::models::{BiliCredential, SharedDashboard, StatusTone};
use base64::{engine::general_purpose::STANDARD, Engine};
use qrcode::{render::svg, QrCode};
use reqwest::{header, Client};
use serde_json::Value;
use std::time::Duration;
use url::Url;

// Only static, stage-specific messages cross the launcher boundary. A reqwest
// error can include the polling key, and the callback contains login material.
const GENERATE: &str = "无法获取 B 站登录二维码，请稍后重试。";
const POLL: &str = "未能查询扫码结果，请检查网络后重试。";
const INCOMPLETE: &str = "已确认扫码，但 B 站未返回完整登录信息，请重新扫码。";
const UNAVAILABLE: &str = "暂时无法检查 B 站登录状态，请稍后重试。";

pub(crate) async fn get_or_login_credential(
    client: &Client,
    cfg: &AppConfig,
    dashboard: &SharedDashboard,
) -> Result<BiliCredential, &'static str> {
    let path = &cfg.bili_credential_cache_file;
    dashboard
        .set_bili_status("正在检查登录状态", StatusTone::Info)
        .await;
    let cached = crate::vault::read::<BiliCredential>(path)
        .map_err(|_| "无法读取 B 站登录信息，请使用保存时的 Windows 账户。")?;
    if let Some(mut cred) = cached.filter(BiliCredential::is_valid) {
        // A temporary API failure must not invalidate a working local session.
        if verify(client, &mut cred, false).await? {
            dashboard.login_verified().await;
            ensure_buvid(client, &mut cred).await;
            return Ok(cred);
        }
    }

    let mut cred = login_by_qrcode(client, cfg, dashboard).await?;
    dashboard
        .set_bili_status("已扫码，正在检查登录状态", StatusTone::Info)
        .await;
    if !verify(client, &mut cred, true).await? {
        return Err("B 站未确认登录，请重新扫码并在手机上确认。");
    }
    dashboard.login_verified().await;
    ensure_buvid(client, &mut cred).await;
    crate::vault::write(path, &cred)
        .map_err(|_| "无法加密保存 B 站登录信息，请检查本机写入权限。")?;
    Ok(cred)
}

// Only an explicit signed-out response is grounds for asking for a new QR.
fn nav_user(nav: &Value) -> Result<Option<u64>, &'static str> {
    match (nav["code"].as_i64(), nav["data"]["isLogin"].as_bool()) {
        (Some(0), Some(true)) => nav["data"]["mid"]
            .as_u64()
            .filter(|id| *id != 0)
            .map(Some)
            .ok_or(UNAVAILABLE),
        (Some(-101), _) | (Some(0), Some(false)) => Ok(None),
        (Some(-352 | -412 | -509), _) => Err("B 站暂时限制了登录检查，请稍后重试。"),
        _ => Err(UNAVAILABLE),
    }
}

async fn verify(
    client: &Client,
    cred: &mut BiliCredential,
    fresh: bool,
) -> Result<bool, &'static str> {
    for delay in [0, 500, 1500] {
        if delay != 0 {
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
        let response = client
            .get("https://api.bilibili.com/x/web-interface/nav")
            .header(header::COOKIE, cred.cookie_header())
            .header(header::REFERER, "https://www.bilibili.com/")
            .send()
            .await
            .and_then(reqwest::Response::error_for_status);
        let Ok(response) = response else { continue };
        let Ok(nav) = response.json::<Value>().await else {
            continue;
        };
        match nav_user(&nav)? {
            Some(uid) => {
                if cred.uid() != 0 && cred.uid() != uid {
                    return Err("B 站返回的账号不一致，请重新扫码。");
                }
                cred.dedeuserid = uid.to_string();
                return Ok(true);
            }
            // Allow time for a just-confirmed session to reach the account API.
            None if fresh && delay < 1500 => continue,
            None => return Ok(false),
        }
    }
    Err(UNAVAILABLE)
}

async fn login_by_qrcode(
    client: &Client,
    cfg: &AppConfig,
    dashboard: &SharedDashboard,
) -> Result<BiliCredential, &'static str> {
    loop {
        dashboard
            .set_bili_status("正在获取二维码", StatusTone::Info)
            .await;
        let gen: Value = client
            .get("https://passport.bilibili.com/x/passport-login/web/qrcode/generate")
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|_| GENERATE)?
            .json()
            .await
            .map_err(|_| GENERATE)?;
        if gen["code"] != 0 {
            return Err(GENERATE);
        }
        let qr_url = gen["data"]["url"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(GENERATE)?;
        let key = gen["data"]["qrcode_key"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(GENERATE)?;
        let svg = QrCode::new(qr_url.as_bytes())
            .map_err(|_| GENERATE)?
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

        let mut failures = 0;
        loop {
            tokio::time::sleep(Duration::from_secs(cfg.bili_qr_poll_interval_secs.max(1))).await;
            let response = client
                .get("https://passport.bilibili.com/x/passport-login/web/qrcode/poll")
                .query(&[("qrcode_key", key)])
                .send()
                .await
                .and_then(reqwest::Response::error_for_status);
            let response = match response {
                Ok(response) => response,
                Err(_) if failures < 2 => {
                    failures += 1;
                    continue;
                }
                Err(_) => return Err(POLL),
            };
            failures = 0;
            // Retain every Set-Cookie field before consuming the JSON body.
            let cookies = response
                .headers()
                .get_all(header::SET_COOKIE)
                .iter()
                .cloned()
                .collect::<Vec<_>>();
            let poll: Value = response.json().await.map_err(|_| POLL)?;
            if poll["code"] != 0 {
                return Err(POLL);
            }
            match poll["data"]["code"].as_i64() {
                Some(86101) => (),
                Some(86090) => {
                    if dashboard.qr().is_some() {
                        dashboard.set_qr(None);
                        dashboard
                            .set_bili_status("请在手机上确认登录", StatusTone::Info)
                            .await;
                    }
                }
                Some(86038) => {
                    dashboard.set_qr(None);
                    break;
                }
                Some(0) => {
                    dashboard.set_qr(None);
                    return login_fields(&cookies, &poll["data"]);
                }
                _ => return Err("B 站未完成扫码授权，请重新扫码。"),
            }
        }
    }
}

fn login_fields(
    cookies: &[header::HeaderValue],
    data: &Value,
) -> Result<BiliCredential, &'static str> {
    // The callback may have no query at all. Never navigate to it. Keep the
    // wire representation of cookie values (notably %2C, %2B and literal +).
    let mut cred = BiliCredential::default();
    let mut set = |key: &str, value: &str| {
        if value.is_empty() || !value.bytes().all(|b| b.is_ascii_graphic() && b != b';') {
            return;
        }
        let slot = match key {
            "SESSDATA" => &mut cred.sessdata,
            "bili_jct" => &mut cred.bili_jct,
            "DedeUserID" => &mut cred.dedeuserid,
            "buvid3" => &mut cred.buvid3,
            "buvid4" => &mut cred.buvid4,
            _ => return,
        };
        *slot = value.to_owned();
    };
    if let Some(url) = data["url"].as_str().and_then(|s| Url::parse(s).ok()) {
        for pair in url.query().unwrap_or_default().split('&') {
            if let Some((key, value)) = pair.split_once('=') {
                set(key, value);
            }
        }
    }
    // Header fields are authoritative. Never split on commas in Expires.
    for cookie in cookies.iter().filter_map(|v| v.to_str().ok()) {
        if let Some((key, value)) = cookie.split(';').next().and_then(|s| s.split_once('=')) {
            set(key.trim(), value.trim());
        }
    }
    cred.is_valid().then_some(cred).ok_or(INCOMPLETE)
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scan_can_finish_with_headers_only_and_keeps_wire_values() {
        let fields = [
            "SESSDATA=test%2Cvalue+one==; Path=/; Expires=Sat, 01 Jan 2050 00:00:00 GMT; HttpOnly",
            "bili_jct=test-only; Secure",
            "DedeUserID=42; Path=/",
            "ignored=not-for-api; Path=/",
        ]
        .map(header::HeaderValue::from_static);
        for data in [
            json!({"url":""}),
            json!({"url":"https://passport.bilibili.com/return?SESSDATA=old"}),
        ] {
            let cred = login_fields(&fields, &data).unwrap();
            assert_eq!(cred.uid(), 42);
            assert_eq!(
                cred.cookie_header(),
                "SESSDATA=test%2Cvalue+one==; bili_jct=test-only; DedeUserID=42"
            );
        }
    }

    #[test]
    fn callback_can_supply_missing_fields_but_not_inject_more_cookies() {
        let data = json!({"url":"https://passport.biligame.com/crossDomain?SESSDATA=a%2Cb%2Bc+d&bili_jct=demo&DedeUserID=42"});
        assert_eq!(login_fields(&[], &data).unwrap().sessdata, "a%2Cb%2Bc+d");
        let fields = [header::HeaderValue::from_static(
            "bili_jct=from-header; Secure",
        )];
        assert_eq!(
            login_fields(&fields, &data).unwrap().bili_jct,
            "from-header"
        );
        for bad in [
            "",
            "not a URL",
            "https://passport.bilibili.com/?SESSDATA=demo;other=1",
        ] {
            assert_eq!(
                login_fields(&fields, &json!({"url":bad})).err(),
                Some(INCOMPLETE)
            );
        }
    }

    #[test]
    fn account_check_distinguishes_login_logout_and_transient_errors() {
        assert_eq!(
            nav_user(&json!({"code":0,"data":{"isLogin":true,"mid":42}})),
            Ok(Some(42))
        );
        assert_eq!(nav_user(&json!({"code":-101})), Ok(None));
        assert_eq!(
            nav_user(&json!({"code":0,"data":{"isLogin":false}})),
            Ok(None)
        );
        for value in [
            json!({"code":-412}),
            json!({"code":0}),
            json!({"code":0,"data":{"isLogin":true,"mid":0}}),
        ] {
            assert!(nav_user(&value).is_err());
        }
    }

    #[tokio::test]
    async fn verified_login_survives_room_status_changes_without_exposing_login_data() {
        let dashboard = SharedDashboard::new(8);
        assert_eq!(dashboard.status().await["biliVerified"], false);
        dashboard.login_verified().await;
        for (text, tone) in [
            ("连接中", StatusTone::Info),
            ("已连接", StatusTone::Ok),
            ("重试中", StatusTone::Error),
        ] {
            dashboard.set_bili_status(text, tone).await;
            let status = dashboard.status().await;
            assert_eq!(status["biliVerified"], true);
            assert_eq!(status["biliError"], tone == StatusTone::Error);
            assert_eq!(status["hasQr"], false);
        }
    }
}
