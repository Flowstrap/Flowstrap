//! A bounded, in-memory projection of the authenticated RB-Linker socket.
//! Only text, display names and opaque sequence numbers leave the engine.
use crate::{
    bilibili::avatar::Avatar,
    bilibili::room::{get_room_info, send_danmaku, RoomInfo},
    models::BiliCredential,
};
use reqwest::Client;
use serde::Serialize;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot, watch};

const MAX_LINES: usize = 40;
pub const REPLY_INTERVAL: Duration = Duration::from_secs(2);
const CHECK_INTERVAL: Duration = Duration::from_secs(15);
const MAX_AGE: Duration = Duration::from_secs(25);
const EXPIRED: &str = "直播状态已变化，未发送";

#[derive(Clone, Serialize)]
pub struct Line {
    seq: u64,
    #[serde(skip)]
    avatar: Arc<Avatar>,
    name: String,
    text: String,
    own: bool,
    moderator: bool,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Disconnected,
    Checking,
    Offline,
    Replay,
    OtherRoom,
    Unknown,
    Live,
}

fn classify(info: &RoomInfo, room: u64, uid: u64) -> Phase {
    if info.id != room || info.owner == 0 || uid == 0 {
        return Phase::Unknown;
    }
    if info.owner != uid {
        return Phase::OtherRoom;
    }
    match info.live_status {
        Some(1) => Phase::Live,
        Some(0) => Phase::Offline,
        Some(2) => Phase::Replay,
        _ => Phase::Unknown,
    }
}

struct Reply {
    session: u64,
    text: String,
    done: oneshot::Sender<Result<(), &'static str>>,
}

#[derive(Default)]
struct State {
    enabled: bool,
    connected: bool,
    phase: Phase,
    checked: Option<Instant>,
    generation: u64,
    seq: u64,
    lines: VecDeque<Line>,
    replies: Option<mpsc::Sender<Reply>>,
    last_send: Option<Instant>,
}

impl State {
    fn live(&self) -> bool {
        self.enabled
            && self.connected
            && self.phase == Phase::Live
            && self.checked.is_some_and(|t| t.elapsed() < MAX_AGE)
    }
    fn reset(&mut self, phase: Phase) {
        self.generation += 1;
        self.lines.clear();
        self.checked = None;
        self.replies = None;
        self.phase = phase;
    }
}

struct Inner {
    state: Mutex<State>,
    control: watch::Sender<()>,
    status: watch::Sender<()>,
    messages: watch::Sender<()>,
}

#[derive(Clone)]
pub struct Chat(Arc<Inner>);
impl Default for Chat {
    fn default() -> Self {
        Self(Arc::new(Inner {
            state: Mutex::default(),
            control: watch::channel(()).0,
            status: watch::channel(()).0,
            messages: watch::channel(()).0,
        }))
    }
}
impl Chat {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn subscribe(&self) -> watch::Receiver<()> {
        self.0.status.subscribe()
    }
    pub fn messages(&self) -> watch::Receiver<()> {
        self.0.messages.subscribe()
    }
    pub fn is_connected(&self) -> bool {
        self.state().connected
    }
    pub fn phase(&self) -> Phase {
        let s = self.state();
        if s.phase == Phase::Live && !s.live() {
            Phase::Unknown
        } else {
            s.phase
        }
    }
    pub fn session(&self) -> Option<u64> {
        let s = self.state();
        s.live().then_some(s.generation)
    }
    pub fn snapshot(&self, session: u64, limit: usize) -> Option<Vec<Line>> {
        let s = self.state();
        if !s.live() || s.generation != session {
            return None;
        }
        Some(
            s.lines
                .iter()
                .skip(s.lines.len().saturating_sub(limit))
                .cloned()
                .collect(),
        )
    }
    pub fn enable(&self, enabled: bool) {
        let mut s = self.state();
        if s.enabled == enabled {
            return;
        }
        s.enabled = enabled;
        self.invalidate(s, Phase::Checking);
    }
    pub(crate) fn connected(&self, connected: bool) {
        let mut s = self.state();
        s.connected = connected;
        self.invalidate(s, Phase::Checking);
    }
    // A socket event can immediately revoke access, never grant it. Require a
    // new room_init response after LIVE, a new connection, or re-enabling.
    pub(crate) fn broadcast_changed(&self, started: bool) {
        let s = self.state();
        if s.connected && s.enabled {
            self.invalidate(
                s,
                if started {
                    Phase::Checking
                } else {
                    Phase::Offline
                },
            );
        }
    }
    fn invalidate(&self, mut s: MutexGuard<'_, State>, next: Phase) {
        let phase = if s.connected && s.enabled {
            next
        } else {
            Phase::Disconnected
        };
        s.reset(phase);
        drop(s);
        self.0.control.send_replace(());
        self.0.status.send_replace(());
    }
    pub async fn avatar(&self, session: u64, seq: u64) -> Option<String> {
        let avatar = {
            let s = self.state();
            if !s.live() || s.generation != session {
                return None;
            }
            s.lines.iter().find(|line| line.seq == seq)?.avatar.clone()
        };
        let mut revoked = self.subscribe();
        if self.session() != Some(session) {
            return None;
        }
        tokio::select! {
            _ = revoked.changed() => None,
            data = avatar.image() => data,
        }
    }
    pub(crate) fn push(
        &self,
        uid: u64,
        face: Option<&str>,
        name: &str,
        text: &str,
        own: bool,
        moderator: bool,
    ) {
        let mut s = self.state();
        if !s.live() {
            return;
        }
        let clean = |v: &str, max| {
            v.trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(max)
                .collect::<String>()
        };
        let text = clean(text, 160);
        if text.is_empty() {
            return;
        }
        s.seq += 1;
        let seq = s.seq;
        let avatar = s
            .lines
            .iter()
            .rev()
            .find(|l| l.avatar.matches(uid, face))
            .map(|l| l.avatar.clone())
            .unwrap_or_else(|| Arc::new(Avatar::new(uid, face)));
        if s.lines.len() >= MAX_LINES {
            s.lines.pop_front();
        }
        s.lines.push_back(Line {
            seq,
            avatar,
            name: clean(name, 32),
            text,
            own,
            moderator,
        });
        drop(s);
        self.0.messages.send_replace(());
    }
    pub async fn reply(&self, session: u64, text: String) -> Result<(), &'static str> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > 20 || text.chars().any(char::is_control) {
            return Err("请输入 1–20 个字");
        }
        let (done, result) = oneshot::channel();
        {
            let mut s = self.state();
            if !s.live() || s.generation != session {
                return Err(EXPIRED);
            }
            if s.last_send.is_some_and(|t| t.elapsed() < REPLY_INTERVAL) {
                return Err("发送太快，请稍后再试");
            }
            s.replies
                .as_ref()
                .ok_or(EXPIRED)?
                .try_send(Reply {
                    session,
                    text: text.into(),
                    done,
                })
                .map_err(|_| "正在发送，请稍后再试")?;
            s.last_send = Some(Instant::now());
        }
        result.await.unwrap_or(Err("联动已断开，请检查发送结果"))
    }
    fn checked(&self, generation: u64, phase: Phase, replies: &mpsc::Sender<Reply>) {
        let mut s = self.state();
        if generation != s.generation || !s.enabled || !s.connected {
            return;
        }
        let changed = s.phase != phase || (phase == Phase::Live && !s.live());
        if changed {
            s.reset(phase);
        }
        if phase == Phase::Live {
            s.checked = Some(Instant::now());
            s.replies = Some(replies.clone());
        }
        drop(s);
        if changed {
            self.0.status.send_replace(());
        }
    }
    // Scoped to the engine future. Aborting RB-Linker drops pending requests,
    // including replies; no secondary login, socket or background sender.
    pub(crate) async fn run(&self, client: &Client, credential: &BiliCredential, room: u64) {
        let (tx, mut rx) = mpsc::channel::<Reply>(1);
        let mut control = self.0.control.subscribe();
        let poll = async {
            loop {
                control.borrow_and_update();
                let (active, generation, phase) = {
                    let s = self.state();
                    (s.enabled && s.connected, s.generation, s.phase)
                };
                if !active {
                    let _ = control.changed().await;
                    continue;
                }
                // PREPARING is authoritative: don't re-open on a stale HTTP response.
                if phase != Phase::Checking {
                    tokio::select! {
                        _ = control.changed() => continue,
                        _ = tokio::time::sleep(CHECK_INTERVAL) => (),
                    }
                }
                let check =
                    tokio::time::timeout(Duration::from_secs(7), get_room_info(client, room));
                let phase = tokio::select! {
                    _ = control.changed() => continue,
                    result = check => match result {
                        Ok(Ok(info)) => classify(&info, room, credential.uid()),
                        _ => Phase::Unknown,
                    },
                };
                self.checked(generation, phase, &tx);
            }
        };
        let send = async {
            while let Some(request) = rx.recv().await {
                let mut revoked = self.subscribe();
                if self.session() != Some(request.session) || request.done.is_closed() {
                    let _ = request.done.send(Err(EXPIRED));
                    continue;
                }
                let result = tokio::select! {
                    biased;
                    _ = revoked.changed() => Err("直播状态已变化，请检查发送结果"),
                    result = tokio::time::timeout(Duration::from_secs(10), send_danmaku(client, credential, room, &request.text)) => match result {
                        Ok(Ok(())) => Ok(()),
                        Ok(Err(_)) => Err("发送失败，请检查直播间发言限制或重新登录"),
                        Err(_) => Err("发送超时，请先确认是否已发出"),
                    },
                };
                let _ = request.done.send(result);
            }
        };
        tokio::join!(poll, send);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn confirm(chat: &Chat, phase: Phase, tx: &mpsc::Sender<Reply>) {
        let generation = chat.state().generation;
        chat.checked(generation, phase, tx);
    }

    #[test]
    fn only_the_verified_owner_and_a_live_room_qualify() {
        let mut room = RoomInfo {
            id: 101,
            owner: 77,
            live_status: Some(1),
        };
        assert_eq!(classify(&room, 101, 77), Phase::Live);
        assert_eq!(classify(&room, 101, 88), Phase::OtherRoom);
        assert_eq!(classify(&room, 102, 77), Phase::Unknown);
        assert_eq!(classify(&room, 101, 0), Phase::Unknown);
        for (code, expected) in [
            (None, Phase::Unknown),
            (Some(0), Phase::Offline),
            (Some(2), Phase::Replay),
            (Some(3), Phase::Unknown),
        ] {
            room.live_status = code;
            assert_eq!(classify(&room, 101, 77), expected);
        }
    }

    #[test]
    fn stop_reconnect_expiry_and_stale_http_cannot_reuse_a_session() {
        let chat = Chat::default();
        let (tx, _rx) = mpsc::channel(1);
        chat.connected(true);
        confirm(&chat, Phase::Live, &tx);
        assert!(chat.session().is_none());
        chat.enable(true);
        chat.broadcast_changed(true);
        assert_eq!(chat.phase(), Phase::Checking);
        assert!(chat.session().is_none());
        confirm(&chat, Phase::Live, &tx);
        let old = chat.session().unwrap();
        chat.push(77, None, "昵称", "消息", false, false);
        confirm(&chat, Phase::Live, &tx);
        assert_eq!(chat.snapshot(old, 5).unwrap().len(), 1);
        chat.broadcast_changed(false);
        chat.checked(old, Phase::Live, &tx);
        assert_eq!(chat.phase(), Phase::Offline);
        assert!(chat.snapshot(old, 5).is_none());
        chat.connected(false);
        chat.connected(true);
        assert!(chat.session().is_none());
        confirm(&chat, Phase::Live, &tx);
        let new = chat.session().unwrap();
        assert_ne!(new, old);
        assert!(chat.snapshot(new, 5).unwrap().is_empty());
        chat.state().checked = Some(Instant::now() - MAX_AGE);
        assert!(chat.session().is_none());
        assert_eq!(chat.phase(), Phase::Unknown);
        confirm(&chat, Phase::Live, &tx);
        assert_ne!(chat.session(), Some(new));
        confirm(&chat, Phase::Unknown, &tx);
        assert!(chat.session().is_none());
        confirm(&chat, Phase::Live, &tx);
        chat.enable(false);
        assert!(chat.session().is_none());
    }

    #[test]
    fn messages_are_bounded_and_never_replayed_from_offline() {
        let chat = Chat::default();
        let (tx, _rx) = mpsc::channel(1);
        chat.enable(true);
        chat.connected(true);
        chat.push(77, None, "昵称", "未开播", false, false);
        confirm(&chat, Phase::Live, &tx);
        let session = chat.session().unwrap();
        assert!(chat.snapshot(session, 5).unwrap().is_empty());
        for _ in 0..52 {
            chat.push(77, None, "\n昵称\0", &"字".repeat(200), false, true);
        }
        assert_eq!(chat.snapshot(session, 99).unwrap().len(), MAX_LINES);
        let lines = chat.snapshot(session, 3).unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].seq, 50);
        assert_eq!(lines[0].name, "昵称");
        assert_eq!(lines[0].text.chars().count(), 160);
        assert!(lines[0].moderator);
        assert!(Arc::ptr_eq(&lines[0].avatar, &lines[1].avatar));
        assert!(serde_json::to_value(&lines[0])
            .unwrap()
            .get("avatar")
            .is_none());
    }

    #[tokio::test]
    async fn replies_are_scoped_limited_and_acknowledged_by_the_sender() {
        let chat = Chat::default();
        let (tx, mut rx) = mpsc::channel(1);
        chat.enable(true);
        chat.connected(true);
        confirm(&chat, Phase::Live, &tx);
        let session = chat.session().unwrap();
        assert!(chat.reply(session, " ".into()).await.is_err());
        assert!(chat.reply(session, "字".repeat(21)).await.is_err());
        assert!(chat.reply(session, "多\n行".into()).await.is_err());
        assert_eq!(chat.reply(session - 1, "消息".into()).await, Err(EXPIRED));
        assert!(rx.try_recv().is_err());
        let (result, ()) = tokio::join!(chat.reply(session, "字".repeat(20)), async {
            let request = rx.recv().await.unwrap();
            assert_eq!(request.text, "字".repeat(20));
            request.done.send(Ok(())).unwrap();
        });
        assert_eq!(result, Ok(()));
        assert!(chat.reply(session, "重复".into()).await.is_err());
        chat.connected(false);
        assert_eq!(chat.reply(session, "消息".into()).await, Err(EXPIRED));
    }
}
