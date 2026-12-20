//! A viewer image is scoped to the chat lines which reference it. Neither the
//! viewer ID nor a network URL is accepted from or sent to the webview.
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{Client, Url};
use serde_json::Value;
use std::{sync::OnceLock, time::Duration};
use tokio::sync::{OnceCell, Semaphore};

static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
static SLOTS: Semaphore = Semaphore::const_new(4);

fn thumbnail(raw: &str) -> Option<Url> {
    if raw.len() > 512 {
        return None;
    }
    let url = Url::parse(&format!(
        "https://{}",
        raw.strip_prefix("https://")
            .or_else(|| raw.strip_prefix("http://"))
            .or_else(|| raw.strip_prefix("//"))?
    ))
    .ok()?;
    if !matches!(
        url.host_str(),
        Some("i0.hdslb.com" | "i1.hdslb.com" | "i2.hdslb.com" | "i3.hdslb.com")
    ) || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let path = url.path().split('@').next()?.strip_prefix("/bfs/face/")?;
    if !path
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"./_-".contains(&b))
        || !matches!(
            path.rsplit('.').next(),
            Some("jpg" | "png" | "jpeg" | "webp" | "gif")
        )
    {
        return None;
    }
    Url::parse(&format!(
        "https://{}/bfs/face/{path}@80w_80h_1c.webp",
        url.host_str()?
    ))
    .ok()
}

async fn bytes(mut response: reqwest::Response, max: usize) -> Option<Vec<u8>> {
    if !response.status().is_success() || response.content_length().is_some_and(|n| n > max as u64)
    {
        return None;
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if data.len() + chunk.len() > max {
            return None;
        }
        data.extend_from_slice(&chunk);
    }
    Some(data)
}

pub(crate) struct Avatar {
    uid: u64,
    url: Option<Url>,
    image: OnceCell<Option<String>>,
}
impl Avatar {
    pub fn new(uid: u64, face: Option<&str>) -> Self {
        Self {
            uid,
            url: face.and_then(thumbnail),
            image: OnceCell::new(),
        }
    }
    pub fn matches(&self, uid: u64, face: Option<&str>) -> bool {
        uid != 0 && self.uid == uid && (face.is_none() || self.url == face.and_then(thumbnail))
    }
    pub async fn image(&self) -> Option<String> {
        self.image
            .get_or_init(|| async {
                let _slot = SLOTS.acquire().await.ok()?;
                let client = CLIENT
                    .get_or_init(|| {
                        Client::builder()
                            .redirect(reqwest::redirect::Policy::none())
                            .https_only(true)
                            .timeout(Duration::from_secs(4))
                            .user_agent("Mozilla/5.0 Flowstrap")
                            .build()
                            .ok()
                    })
                    .as_ref()?;
                let url = match &self.url {
                    Some(url) => url.clone(),
                    None if self.uid != 0 => {
                        let response = client
                            .get("https://api.bilibili.com/x/web-interface/card")
                            .query(&[("mid", self.uid)])
                            .send()
                            .await
                            .ok()?;
                        let profile: Value =
                            serde_json::from_slice(&bytes(response, 128 * 1024).await?).ok()?;
                        let card = &profile["data"]["card"];
                        let mid = card["mid"]
                            .as_u64()
                            .or_else(|| card["mid"].as_str()?.parse().ok())?;
                        if profile["code"] != 0 || mid != self.uid {
                            return None;
                        }
                        thumbnail(card["face"].as_str()?)?
                    }
                    None => return None,
                };
                let response = client
                    .get(url)
                    .header(reqwest::header::REFERER, "https://live.bilibili.com/")
                    .send()
                    .await
                    .ok()?;
                let data = bytes(response, 64 * 1024).await?;
                let mime = if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
                    "webp"
                } else if data.starts_with(b"\xff\xd8\xff") {
                    "jpeg"
                } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
                    "png"
                } else {
                    return None;
                };
                Some(format!(
                    "data:image/{mime};base64,{}",
                    STANDARD.encode(data)
                ))
            })
            .await
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_bilibili_face_thumbnails_are_loaded() {
        for prefix in ["http://", "https://", "//"] {
            let url = thumbnail(&format!(
                "{prefix}i2.hdslb.com/bfs/face/abc.jpg@128w.webp?x=1"
            ))
            .unwrap();
            assert_eq!(
                url.as_str(),
                "https://i2.hdslb.com/bfs/face/abc.jpg@80w_80h_1c.webp"
            );
        }
        for bad in [
            "https://example.net/bfs/face/x.jpg",
            "https://i0.hdslb.com/foo.jpg",
            "//i2.hdslb.com/bfs/face/x.svg",
            "//i0.hdslb.com:8090/bfs/face/a.jpg",
            "//user@i1.hdslb.com/bfs/face/x.jpg",
        ] {
            assert!(thumbnail(bad).is_none());
        }
    }
}
