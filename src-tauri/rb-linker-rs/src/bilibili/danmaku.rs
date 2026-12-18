use crate::bilibili::room::get_danmu_info;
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
) -> Result<()> {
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

    loop {
        tokio::select! {
            _ = heartbeat.tick() => {
                writer.send(Message::Binary(encode_packet(OP_HEARTBEAT, b"[object Object]"))).await?;
            }
            incoming = reader.next() => {
                match incoming {
                    Some(Ok(Message::Binary(bytes))) => {
                        for packet in decode_packets(&bytes) {
                            match packet.op {
                                OP_AUTH_REPLY => {
                                    let response: Value = serde_json::from_slice(&packet.body)?;
                                    if response["code"].as_i64() != Some(0) { return Err(anyhow!("弹幕服务器拒绝连接")); }
                                    let _ = tx.send(LiveEvent::Verified).await;
                                }
                                OP_MESSAGE => {
                                    if let Ok(json_val) = serde_json::from_slice::<Value>(&packet.body) {
                                        if let Some(ev) = parse_live_event(&json_val) {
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
            .unwrap_or_else(|| format!("UID {uid}"));
        return Some(LiveEvent::Danmaku {
            uid,
            username,
            text,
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
