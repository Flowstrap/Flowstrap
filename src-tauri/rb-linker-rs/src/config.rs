use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::PathBuf};

/// Only non-secret, bounded settings cross the WebView boundary. No .env or
/// caller-provided cache/QR paths, proxy servers, or executable arguments.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct AppConfig {
    pub bili_room_id: u64,
    pub auto_accept: bool,
    pub send_feedback: bool,
    pub auto_thank_gift_enabled: bool,
    pub auto_thank_gift_message: String,
    pub keyword_replies: HashMap<String, String>,
    pub friend_request_cooldown_secs: u64,
    pub friend_request_interval_secs: u64,
    pub max_friend_request_queue_size: usize,
    pub poll_interval_secs: u64,
    pub reconnect_delay_secs: u64,
    pub request_timeout_secs: u64,
    pub bili_qr_poll_interval_secs: u64,
    pub roblox_network_mode: String,
    pub relay_process_name: String,
    #[serde(skip)]
    pub roblox_security_cookie: String,
    #[serde(skip)]
    pub bili_credential_cache_file: PathBuf,
    #[serde(skip)]
    pub runtime_roblox_proxy: Option<String>,
    #[serde(skip)]
    pub runtime_roblox_no_proxy: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            bili_room_id: 0,
            auto_accept: false,
            send_feedback: false,
            auto_thank_gift_enabled: false,
            auto_thank_gift_message: "感谢投喂QwQ".into(),
            keyword_replies: HashMap::new(),
            friend_request_cooldown_secs: 300,
            friend_request_interval_secs: 5,
            max_friend_request_queue_size: 50,
            poll_interval_secs: 60,
            reconnect_delay_secs: 5,
            request_timeout_secs: 30,
            bili_qr_poll_interval_secs: 1,
            roblox_network_mode: "system".into(),
            relay_process_name: "RobloxPlayerLauncher.exe".into(),
            roblox_security_cookie: String::new(),
            bili_credential_cache_file: PathBuf::new(),
            runtime_roblox_proxy: None,
            runtime_roblox_no_proxy: false,
        }
    }
}

fn is_valid_relay_process_name(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.len() > 4
        && trimmed.len() <= 64
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
        && !trimmed.contains("..")
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && trimmed.to_ascii_lowercase().ends_with(".exe")
}

impl AppConfig {
    pub fn validate_settings(&self) -> Result<()> {
        ensure!(
            (1..=9_007_199_254_740_991).contains(&self.bili_room_id),
            "请输入有效的 B 站直播间号"
        );
        ensure!(
            (1..=86400).contains(&self.friend_request_cooldown_secs)
                && (1..=3600).contains(&self.friend_request_interval_secs)
                && (1..=500).contains(&self.max_friend_request_queue_size)
                && (5..=3600).contains(&self.poll_interval_secs)
                && (1..=600).contains(&self.reconnect_delay_secs)
                && (1..=120).contains(&self.request_timeout_secs)
                && (1..=10).contains(&self.bili_qr_poll_interval_secs),
            "队列大小或时间间隔超出范围"
        );
        let valid = |text: &str| !text.trim().is_empty() && text.chars().count() <= 100;
        ensure!(
            self.keyword_replies.len() <= 100
                && self
                    .keyword_replies
                    .iter()
                    .all(|(k, v)| valid(k) && valid(v))
                && (!self.auto_thank_gift_enabled || valid(&self.auto_thank_gift_message)),
            "请检查自动回复内容"
        );
        ensure!(
            matches!(self.roblox_network_mode.as_str(), "system" | "direct" | "relay"),
            "不支持的 Roblox 网络通道模式"
        );
        ensure!(
            self.roblox_network_mode != "relay" || is_valid_relay_process_name(&self.relay_process_name),
            "请输入有效的转发进程名（仅含字母、数字、点、下划线或连字符，以 .exe 结尾）"
        );
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        self.validate_settings()?;
        ensure!(
            !self.roblox_security_cookie.is_empty(),
            "请先配置自己的 Roblox 账号"
        );
        Ok(())
    }
}
