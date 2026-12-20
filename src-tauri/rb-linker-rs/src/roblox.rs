use crate::models::RobloxUserProfile;
use anyhow::{Context, Result};
use reqwest::{header, Client, Proxy, StatusCode};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

const ROBLOX_FRIENDS_API: &str = "https://friends.roblox.com";
const ROBLOX_USERS_API: &str = "https://users.roblox.com";
pub const ROBLOX_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/135.0.0.0 Safari/537.36";

#[derive(Debug, Clone)]
pub enum FriendRequestOutcome {
    Sent,
    Exists,
    Failed(String),
}

#[derive(Clone)]
pub struct RobloxFriendClient {
    client: Client,
    cookie_header: String,
    csrf_token: Arc<RwLock<Option<String>>>,
}

impl RobloxFriendClient {
    pub fn new(
        roblosecurity_cookie: &str,
        timeout_secs: u64,
        http_proxy: Option<&str>,
        https_proxy: Option<&str>,
        no_proxy: bool,
    ) -> Result<Self> {
        let mut builder = Client::builder()
            .user_agent(ROBLOX_USER_AGENT)
            .timeout(Duration::from_secs(timeout_secs));

        if no_proxy || http_proxy.is_some() || https_proxy.is_some() {
            builder = builder.no_proxy();
        }
        if let Some(p) = http_proxy {
            builder = builder.proxy(Proxy::http(p).context("无效的 HTTP 代理配置")?);
        }
        if let Some(p) = https_proxy.or(http_proxy) {
            builder = builder.proxy(Proxy::https(p).context("无效的 HTTPS 代理配置")?);
        }

        let client = builder.build().context("初始化 Roblox HTTP 客户端失败")?;
        Ok(Self {
            client,
            cookie_header: format!(".ROBLOSECURITY={}", roblosecurity_cookie.trim()),
            csrf_token: Arc::new(RwLock::new(None)),
        })
    }

    pub async fn send_friend_request(&self, target_id: u64) -> FriendRequestOutcome {
        let url = format!("{ROBLOX_FRIENDS_API}/v1/users/{target_id}/request-friendship");
        match self.post_with_csrf(&url, None).await {
            Ok((true, _)) => FriendRequestOutcome::Sent,
            Ok((false, payload)) => {
                if is_existing_friendship(&payload) {
                    FriendRequestOutcome::Exists
                } else {
                    let msg = payload
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "unknown".into());
                    FriendRequestOutcome::Failed(msg)
                }
            }
            Err(err) => FriendRequestOutcome::Failed(err.to_string()),
        }
    }

    pub async fn accept_friend_request(&self, requester_id: u64) -> Result<bool> {
        let url = format!("{ROBLOX_FRIENDS_API}/v1/users/{requester_id}/accept-friend-request");
        let (ok, _) = self.post_with_csrf(&url, None).await?;
        Ok(ok)
    }

    pub async fn list_pending_requests(&self) -> Result<Vec<u64>> {
        let mut ids = Vec::new();
        let mut cursor: Option<String> = None;

        loop {
            let url = format!("{ROBLOX_FRIENDS_API}/v1/my/friends/requests");
            let mut req = self
                .client
                .get(&url)
                .header(header::COOKIE, &self.cookie_header)
                .header(header::ACCEPT, "application/json");
            if let Some(ref c) = cursor {
                req = req.query(&[("cursor", c.as_str())]);
            }

            let resp = req.send().await?;
            let payload: Value = resp.error_for_status()?.json().await?;
            anyhow::ensure!(payload["data"].is_array(), "读取好友申请失败");
            if let Some(arr) = payload.get("data").and_then(|d| d.as_array()) {
                for item in arr {
                    if let Some(uid) = extract_requester_id(item) {
                        if !ids.contains(&uid) {
                            ids.push(uid);
                        }
                    }
                }
            }
            match payload
                .get("nextPageCursor")
                .and_then(|c| c.as_str())
                .filter(|c| !c.is_empty())
            {
                Some(next) => cursor = Some(next.to_string()),
                None => break,
            }
        }
        Ok(ids)
    }

    pub async fn resolve_user_profile(&self, user_input: &str) -> Option<RobloxUserProfile> {
        let normalized = user_input.trim();
        if normalized.is_empty() {
            return None;
        }
        if let Ok(uid) = normalized.parse::<u64>() {
            return Some(self.get_user_profile(uid).await);
        }

        let url = format!("{ROBLOX_USERS_API}/v1/usernames/users");
        let resp = self
            .client
            .post(&url)
            .json(&json!({
                "usernames": [normalized],
                "excludeBannedUsers": false
            }))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let payload: Value = resp.json().await.ok()?;
        let first = payload.get("data")?.as_array()?.first()?;
        let uid = first.get("id")?.as_u64()?;
        let username = first
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| uid.to_string());
        let display_name = first
            .get("displayName")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        Some(RobloxUserProfile {
            user_id: uid,
            username,
            display_name,
        })
    }

    pub async fn get_user_profile(&self, user_id: u64) -> RobloxUserProfile {
        let url = format!("{ROBLOX_USERS_API}/v1/users/{user_id}");
        let payload = self
            .client
            .get(&url)
            .send()
            .await
            .ok()
            .filter(|r| r.status().is_success());

        if let Some(resp) = payload {
            if let Ok(json) = resp.json::<Value>().await {
                let username = json
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| user_id.to_string());
                let display_name = json
                    .get("displayName")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                return RobloxUserProfile {
                    user_id,
                    username,
                    display_name,
                };
            }
        }

        RobloxUserProfile {
            user_id,
            username: user_id.to_string(),
            display_name: None,
        }
    }

    async fn post_with_csrf(
        &self,
        url: &str,
        body: Option<&Value>,
    ) -> Result<(bool, Option<Value>)> {
        for attempt in 0..2 {
            let mut req = self
                .client
                .post(url)
                .header(header::COOKIE, &self.cookie_header)
                .header(header::ACCEPT, "application/json");

            if let Some(token) = self.csrf_token.read().await.clone() {
                req = req.header("x-csrf-token", token);
            }
            if let Some(json_body) = body {
                req = req.json(json_body);
            } else {
                req = req.header(header::CONTENT_LENGTH, "0");
            }

            let resp = req.send().await?;
            let status = resp.status();
            let refreshed = resp
                .headers()
                .get("x-csrf-token")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let text = resp.text().await.unwrap_or_default();
            let parsed = if text.trim().is_empty() {
                None
            } else {
                Some(serde_json::from_str::<Value>(&text).unwrap_or(Value::String(text)))
            };

            if status.is_success() {
                return Ok((true, parsed));
            }
            if status == StatusCode::FORBIDDEN && attempt == 0 {
                if let Some(token) = refreshed {
                    *self.csrf_token.write().await = Some(token);
                    continue;
                }
            }
            return Ok((false, parsed));
        }
        Ok((false, None))
    }
}

fn extract_requester_id(item: &Value) -> Option<u64> {
    item.get("id")
        .and_then(coerce_u64)
        .or_else(|| item.get("requesterId").and_then(coerce_u64))
        .or_else(|| {
            item.get("requester")
                .and_then(|r| r.get("id").or_else(|| r.get("userId")))
                .and_then(coerce_u64)
        })
}

fn coerce_u64(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
}

fn is_existing_friendship(payload: &Option<Value>) -> bool {
    let text = match payload {
        Some(v) => v.to_string().to_ascii_lowercase(),
        None => return false,
    };
    const KEYWORDS: &[&str] = &[
        "already",
        "friend request already",
        "pending friend request",
        "already sent",
        "already friends",
        "is already your friend",
        "request already exists",
        "cannot request friendship with that user",
    ];
    KEYWORDS.iter().any(|kw| text.contains(kw))
}
