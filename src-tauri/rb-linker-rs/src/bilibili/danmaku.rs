use crate::bilibili::room::get_danmu_info;
use crate::chat::Chat;
use crate::models::BiliCredential;
use anyhow::{anyhow, Result};
use flate2::read::ZlibDecoder;
use futures_util::{SinkExt, StreamExt};
use reqwest::Client;
use serde_json::{json, Value};
use std::io::Read;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message};

const OP_HEARTBEAT: u32 = 2;
const OP_MESSAGE: u32 = 5;
const OP_AUTH: u32 = 7;
const OP_AUTH_REPLY: u32 = 8;

#[derive(Debug, Clone)]
pub enum LiveEvent {
    Verified,
    Danmaku {
        uid: u64,
        username: String,
        text: String,
        moderator: bool,
    },
    Gift {
        username: String,
        gift_name: String,
        num: u64,
    },
}

pub async fn connect_and_stream(
    http_client: &Client,
    cred: &BiliCredential,
    real_room_id: u64,
    tx: mpsc::Sender<LiveEvent>,
    chat: &Chat,
) -> Result<()> {
    // Revoke immediately on socket loss or task cancellation, not after the
    // bot has drained its queue of potentially slow automatic replies.
    struct Connection<'a>(&'a Chat);
    impl Drop for Connection<'_> {
        fn drop(&mut self) {
            self.0.connected(false);
        }
    }
    let _connection = Connection(chat);
    let server_info = get_danmu_info(http_client, cred, real_room_id).await?;
    let host = server_info
        .hosts
        .first()
        .ok_or_else(|| anyhow!("弹幕服务器列表为空"))?;
    let ws_url = format!("wss://{}:{}/sub", host.host, host.wss_port);

    let (ws_stream, _) = connect_async(&ws_url).await?;
    let (mut writer, mut reader) = ws_stream.split();

    let auth_body = json!({
        "uid": cred.uid(),
        "roomid": real_room_id,
        "protover": 3,
        "buvid": cred.buvid3,
        "platform": "web",
        "type": 2,
        "key": server_info.token,
    })
    .to_string();

    writer
        .send(Message::Binary(encode_packet(
            OP_AUTH,
            auth_body.as_bytes(),
        )))
        .await?;

    let mut heartbeat = tokio::time::interval(Duration::from_secs(30));
    heartbeat.tick().await; // consume immediate first tick
    let mut deadline = tokio::time::Instant::now() + Duration::from_secs(60);

    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => return Err(anyhow!("弹幕服务器响应超时")),
            _ = heartbeat.tick() => {
                writer.send(Message::Binary(encode_packet(OP_HEARTBEAT, b"[object Object]"))).await?;
            }
            incoming = reader.next() => {
                match incoming {
                    Some(Ok(Message::Binary(bytes))) => {
                        deadline = tokio::time::Instant::now() + Duration::from_secs(60);
                        for packet in decode_packets(&bytes) {
                            match packet.op {
                                OP_AUTH_REPLY => {
                                    let response: Value = serde_json::from_slice(&packet.body)?;
                                    if response["code"].as_i64() != Some(0) { return Err(anyhow!("弹幕服务器拒绝连接")); }
                                    chat.connected(true);
                                    let _ = tx.send(LiveEvent::Verified).await;
                                }
                                OP_MESSAGE => {
                                    if let Ok(json_val) = serde_json::from_slice::<Value>(&packet.body) {
                                        if let Some(ev) = project_event(&json_val, chat, cred.uid()) {
                                            let _ = tx.send(ev).await;
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => return Ok(()),
                    Some(Err(err)) => return Err(err.into()),
                    _ => {}
                }
            }
        }
    }
}

struct DecodedPacket {
    op: u32,
    body: Vec<u8>,
}

fn encode_packet(op: u32, body: &[u8]) -> Vec<u8> {
    let total_len = (16 + body.len()) as u32;
    let mut buf = Vec::with_capacity(total_len as usize);
    buf.extend_from_slice(&total_len.to_be_bytes());
    buf.extend_from_slice(&16u16.to_be_bytes()); // header len
    buf.extend_from_slice(&1u16.to_be_bytes()); // proto ver
    buf.extend_from_slice(&op.to_be_bytes());
    buf.extend_from_slice(&1u32.to_be_bytes()); // sequence
    buf.extend_from_slice(body);
    buf
}

fn decode_packets(data: &[u8]) -> Vec<DecodedPacket> {
    let mut out = Vec::new();
    let mut offset = 0usize;

    while offset + 16 <= data.len() {
        let packet_len = u32::from_be_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let header_len =
            u16::from_be_bytes(data[offset + 4..offset + 6].try_into().unwrap()) as usize;
        let proto_ver = u16::from_be_bytes(data[offset + 6..offset + 8].try_into().unwrap());
        let op = u32::from_be_bytes(data[offset + 8..offset + 12].try_into().unwrap());

        if header_len < 16 || packet_len < header_len || packet_len > data.len() - offset {
            break;
        }
        let payload = &data[offset + header_len..offset + packet_len];
        offset += packet_len;

        match proto_ver {
            2 => {
                let mut decoder = ZlibDecoder::new(payload);
                let mut decompressed = Vec::new();
                if decoder.read_to_end(&mut decompressed).is_ok() {
                    out.extend(decode_packets(&decompressed));
                }
            }
            3 => {
                let mut decoder = brotli::Decompressor::new(payload, 4096);
                let mut decompressed = Vec::new();
                if decoder.read_to_end(&mut decompressed).is_ok() {
                    out.extend(decode_packets(&decompressed));
                }
            }
            _ => {
                out.push(DecodedPacket {
                    op,
                    body: payload.to_vec(),
                });
            }
        }
    }
    out
}

// Project onto the private chat before handing the event to the bot. This
// shares its authenticated socket without waiting for keyword/gift replies.
fn viewer_face(val: &Value) -> Option<&str> {
    let meta = &val["info"][0][15];
    [
        &meta["user"]["base"]["face"],
        &meta["uinfo"]["base"]["face"],
        &val["data"]["uinfo"]["base"]["face"],
        &meta["user"]["face"],
    ]
    .into_iter()
    .filter_map(Value::as_str)
    .find(|s| !s.is_empty())
}

fn project_event(val: &Value, chat: &Chat, uid: u64) -> Option<LiveEvent> {
    match val["cmd"].as_str()?.split(':').next()? {
        "LIVE" => chat.broadcast_changed(true),
        "PREPARING" => chat.broadcast_changed(false),
        _ => {
            let event = parse_live_event(val)?;
            if let LiveEvent::Danmaku {
                uid: sender,
                username,
                text,
                moderator,
            } = &event
            {
                chat.push(
                    *sender,
                    viewer_face(val),
                    username,
                    text,
                    *sender == uid,
                    *moderator,
                );
            }
            return Some(event);
        }
    }
    None
}

fn parse_live_event(val: &Value) -> Option<LiveEvent> {
    let cmd = val.get("cmd").and_then(|v| v.as_str())?;
    if cmd.starts_with("DANMU_MSG") {
        let info = val.get("info")?.as_array()?;
        let text = info.get(1)?.as_str()?.to_string();
        let user_arr = info.get(2)?.as_array()?;
        let uid = user_arr
            .first()?
            .as_u64()
            .or_else(|| user_arr.first()?.as_str()?.parse::<u64>().ok())?;
        let username = user_arr
            .get(1)
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| "观众".into());
        return Some(LiveEvent::Danmaku {
            uid,
            username,
            text,
            moderator: user_arr.get(2).and_then(Value::as_u64) == Some(1),
        });
    }
    if cmd == "SEND_GIFT" {
        let d = val.get("data")?;
        let username = d.get("uname")?.as_str()?.to_string();
        let gift_name = d.get("giftName")?.as_str()?.to_string();
        let num = d.get("num")?.as_u64()?;
        return Some(LiveEvent::Gift {
            username,
            gift_name,
            num,
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::Phase;

    #[test]
    fn danmaku_face_comes_from_the_speaker() {
        let mut header = vec![Value::Null; 16];
        header[15] = json!({"user":{"base":{"face":"//i0.hdslb.com/bfs/face/abc.jpg"}}});
        let msg = json!({"info":[header,"hello",[22,"user"]]});
        assert_eq!(viewer_face(&msg), Some("//i0.hdslb.com/bfs/face/abc.jpg"));
        assert!(viewer_face(&json!({"info":[[],"hello",[22,"user"]]})).is_none());
    }

    #[test]
    fn broadcast_events_revoke_but_never_grant_visibility() {
        let chat = Chat::default();
        chat.enable(true);
        chat.connected(true);
        project_event(&json!({"cmd":"PREPARING:1"}), &chat, 7);
        assert_eq!(chat.phase(), Phase::Offline);
        project_event(&json!({"cmd":"LIVE"}), &chat, 7);
        assert_eq!(chat.phase(), Phase::Checking);
        let event = project_event(
            &json!({"cmd":"DANMU_MSG:4:0", "info":[[],"#好友 ABC",["91","观众",1]]}),
            &chat,
            7,
        );
        assert!(
            matches!(event, Some(LiveEvent::Danmaku { uid:91, moderator:true, text, .. }) if text == "#好友 ABC")
        );
        assert_eq!(chat.session(), None);
    }
}
