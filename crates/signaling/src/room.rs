use getrandom::fill;
pub use screenbridge_core::signaling::{PeerRole, SignalInvite as Invite, SignalMessage};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use thiserror::Error;
use tokio::sync::{mpsc, Mutex};

const INVITE_BYTES: usize = 16;
const SIGNAL_QUEUE_CAPACITY: usize = 64;
const INVITE_RATE_WINDOW: Duration = Duration::from_secs(60);
const MAX_INVITES_PER_WINDOW: u32 = 60;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum HubError {
    #[error("邀请码不存在或已使用")]
    NotFound,
    #[error("邀请码已过期")]
    Expired,
    #[error("邀请码已经配对完成")]
    Consumed,
    #[error("该角色已经加入")]
    RoleAlreadyJoined,
    #[error("对端尚未加入")]
    PeerNotReady,
    #[error("邀请房间已满")]
    Capacity,
    #[error("邀请码创建频率过高，请稍后重试")]
    RateLimited,
    #[error("只能转发 SDP、ICE candidate 或结束消息")]
    InvalidMessage,
    #[error("对端信令队列已满")]
    QueueFull,
    #[error("系统安全随机数不可用")]
    RandomUnavailable,
}

#[derive(Clone)]
pub struct SignalHub {
    inner: Arc<Mutex<HashMap<String, Entry>>>,
    max_rooms: usize,
    invite_rate: Arc<Mutex<InviteRate>>,
    invite_ttl: Duration,
    waiting_ttl: Duration,
    session_ttl: Duration,
}

#[derive(Clone)]
struct Entry {
    room: Arc<Room>,
    expires_at: Instant,
}

struct InviteRate {
    window_started: Instant,
    count: u32,
}

struct Room {
    state: Mutex<RoomState>,
}

struct RoomState {
    host: Option<mpsc::Sender<SignalMessage>>,
    viewer: Option<mpsc::Sender<SignalMessage>>,
    paired: bool,
    closed: bool,
}

pub struct SignalParticipant {
    sender: SignalSender,
    receiver: mpsc::Receiver<SignalMessage>,
}

pub struct SignalSender {
    code: String,
    role: PeerRole,
    hub: SignalHub,
}

impl SignalHub {
    pub fn new(
        max_rooms: usize,
        invite_ttl: Duration,
        waiting_ttl: Duration,
        session_ttl: Duration,
    ) -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
            max_rooms: max_rooms.max(1),
            invite_rate: Arc::new(Mutex::new(InviteRate {
                window_started: Instant::now(),
                count: 0,
            })),
            invite_ttl,
            waiting_ttl,
            session_ttl,
        }
    }

    pub async fn create_invite(&self) -> Result<Invite, HubError> {
        let now = Instant::now();
        {
            let mut rate = self.invite_rate.lock().await;
            if now.duration_since(rate.window_started) >= INVITE_RATE_WINDOW {
                rate.window_started = now;
                rate.count = 0;
            }
            if rate.count >= MAX_INVITES_PER_WINDOW {
                return Err(HubError::RateLimited);
            }
            rate.count += 1;
        }
        let mut rooms = self.inner.lock().await;
        rooms.retain(|_, entry| entry.expires_at > now);
        if rooms.len() >= self.max_rooms {
            return Err(HubError::Capacity);
        }

        let mut bytes = [0u8; INVITE_BYTES];
        let code = loop {
            fill(&mut bytes).map_err(|_| HubError::RandomUnavailable)?;
            let candidate = hex(&bytes);
            if !rooms.contains_key(&candidate) {
                break candidate;
            }
        };
        let expires_at = now + self.invite_ttl;
        rooms.insert(
            code.clone(),
            Entry {
                room: Arc::new(Room {
                    state: Mutex::new(RoomState {
                        host: None,
                        viewer: None,
                        paired: false,
                        closed: false,
                    }),
                }),
                expires_at,
            },
        );
        Ok(Invite {
            code,
            expires_in_seconds: self.invite_ttl.as_secs(),
        })
    }

    pub async fn join(&self, code: &str, role: PeerRole) -> Result<SignalParticipant, HubError> {
        let now = Instant::now();
        let room = {
            let mut rooms = self.inner.lock().await;
            let Some(entry) = rooms.get(code) else {
                return Err(HubError::NotFound);
            };
            if entry.expires_at <= now {
                rooms.remove(code);
                return Err(HubError::Expired);
            }
            entry.room.clone()
        };
        let (tx, rx) = mpsc::channel(SIGNAL_QUEUE_CAPACITY);
        let mut state = room.state.lock().await;
        if state.closed || state.paired {
            return Err(HubError::Consumed);
        }
        let slot = match role {
            PeerRole::Host => &mut state.host,
            PeerRole::Viewer => &mut state.viewer,
        };
        if slot.is_some() {
            return Err(HubError::RoleAlreadyJoined);
        }
        *slot = Some(tx);

        let paired = state.host.is_some() && state.viewer.is_some();
        if paired {
            state.paired = true;
            if let Some(host) = &state.host {
                let _ = host.try_send(SignalMessage::PeerReady { turn: None });
            }
            if let Some(viewer) = &state.viewer {
                let _ = viewer.try_send(SignalMessage::PeerReady { turn: None });
            }
        } else {
            // A connected host may wait for a viewer for this bounded interval.
        }
        drop(state);
        let mut rooms = self.inner.lock().await;
        if let Some(entry) = rooms
            .get_mut(code)
            .filter(|entry| Arc::ptr_eq(&entry.room, &room))
        {
            entry.expires_at = now
                + if paired {
                    self.session_ttl
                } else {
                    self.waiting_ttl
                };
        } else {
            room.state.lock().await.closed = true;
            return Err(HubError::Expired);
        }
        Ok(SignalParticipant {
            sender: SignalSender {
                code: code.to_owned(),
                role,
                hub: self.clone(),
            },
            receiver: rx,
        })
    }

    pub async fn is_paired(&self, code: &str) -> bool {
        let rooms = self.inner.lock().await;
        let Some(entry) = rooms.get(code) else {
            return false;
        };
        if entry.expires_at <= Instant::now() {
            return false;
        }
        let room = entry.room.clone();
        drop(rooms);
        let state = room.state.lock().await;
        state.paired && !state.closed
    }

    async fn forward(
        &self,
        code: &str,
        role: PeerRole,
        message: SignalMessage,
    ) -> Result<(), HubError> {
        if !message.is_client_negotiation() {
            return Err(HubError::InvalidMessage);
        }
        let room = {
            let rooms = self.inner.lock().await;
            let entry = rooms.get(code).ok_or(HubError::NotFound)?;
            if entry.expires_at <= Instant::now() {
                return Err(HubError::Expired);
            }
            entry.room.clone()
        };
        let state = room.state.lock().await;
        if !state.paired || state.closed {
            return Err(HubError::PeerNotReady);
        }
        let peer = match role {
            PeerRole::Host => state.viewer.as_ref(),
            PeerRole::Viewer => state.host.as_ref(),
        }
        .ok_or(HubError::PeerNotReady)?;
        peer.try_send(message).map_err(|_| HubError::QueueFull)
    }

    async fn leave(&self, code: &str, role: PeerRole) {
        let mut rooms = self.inner.lock().await;
        let Some(entry) = rooms.get(code) else { return };
        let room = entry.room.clone();
        let mut state = room.state.lock().await;
        if state.closed {
            return;
        }
        state.closed = true;
        let peer = match role {
            PeerRole::Host => {
                state.host.take();
                state.viewer.as_ref()
            }
            PeerRole::Viewer => {
                state.viewer.take();
                state.host.as_ref()
            }
        };
        if let Some(peer) = peer {
            let _ = peer.try_send(SignalMessage::PeerLeft);
        }
        drop(state);
        if rooms
            .get(code)
            .is_some_and(|entry| Arc::ptr_eq(&entry.room, &room))
        {
            rooms.remove(code);
        }
    }
}

impl SignalParticipant {
    pub fn into_parts(self) -> (SignalSender, mpsc::Receiver<SignalMessage>) {
        (self.sender, self.receiver)
    }
}

impl SignalSender {
    pub async fn send(&self, message: SignalMessage) -> Result<(), HubError> {
        self.hub.forward(&self.code, self.role, message).await
    }

    pub async fn close(&self) {
        self.hub.leave(&self.code, self.role).await;
    }
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hub() -> SignalHub {
        SignalHub::new(
            8,
            Duration::from_secs(120),
            Duration::from_secs(120),
            Duration::from_secs(1800),
        )
    }

    #[tokio::test]
    async fn pairs_two_peers_and_only_relays_negotiation_messages() {
        let hub = hub();
        let invite = hub.create_invite().await.unwrap();
        assert_eq!(invite.code.len(), INVITE_BYTES * 2);

        let (host_sender, mut host_rx) = hub
            .join(&invite.code, PeerRole::Host)
            .await
            .unwrap()
            .into_parts();
        let (viewer_sender, mut viewer_rx) = hub
            .join(&invite.code, PeerRole::Viewer)
            .await
            .unwrap()
            .into_parts();
        assert_eq!(
            host_rx.recv().await,
            Some(SignalMessage::PeerReady { turn: None })
        );
        assert_eq!(
            viewer_rx.recv().await,
            Some(SignalMessage::PeerReady { turn: None })
        );
        assert!(hub.is_paired(&invite.code).await);

        let offer = SignalMessage::Offer {
            sdp: "offer-sdp".into(),
        };
        host_sender.send(offer.clone()).await.unwrap();
        assert_eq!(viewer_rx.recv().await, Some(offer));
        assert_eq!(
            host_sender
                .send(SignalMessage::PeerReady { turn: None })
                .await,
            Err(HubError::InvalidMessage)
        );
        assert_eq!(
            hub.join(&invite.code, PeerRole::Viewer).await.err(),
            Some(HubError::Consumed)
        );

        host_sender.close().await;
        assert_eq!(viewer_rx.recv().await, Some(SignalMessage::PeerLeft));
        viewer_sender.close().await;
        assert_eq!(
            hub.join(&invite.code, PeerRole::Host).await.err(),
            Some(HubError::NotFound)
        );
    }

    #[tokio::test]
    async fn expired_invites_are_rejected_and_removed() {
        let hub = SignalHub::new(
            8,
            Duration::ZERO,
            Duration::from_secs(1),
            Duration::from_secs(1),
        );
        let invite = hub.create_invite().await.unwrap();
        assert_eq!(
            hub.join(&invite.code, PeerRole::Host).await.err(),
            Some(HubError::Expired)
        );
        assert_eq!(
            hub.join(&invite.code, PeerRole::Host).await.err(),
            Some(HubError::NotFound)
        );
    }

    #[tokio::test]
    async fn invite_capacity_is_bounded_and_expired_rooms_are_reclaimed() {
        let hub = SignalHub::new(
            1,
            Duration::ZERO,
            Duration::from_secs(1),
            Duration::from_secs(1),
        );
        let _expired = hub.create_invite().await.unwrap();
        let next = hub.create_invite().await.unwrap();
        assert_eq!(next.code.len(), INVITE_BYTES * 2);
        let hub = SignalHub::new(
            1,
            Duration::from_secs(60),
            Duration::from_secs(60),
            Duration::from_secs(60),
        );
        let _active = hub.create_invite().await.unwrap();
        assert_eq!(hub.create_invite().await.err(), Some(HubError::Capacity));
    }

    #[tokio::test]
    async fn invite_creation_is_rate_limited() {
        let hub = SignalHub::new(
            100,
            Duration::from_secs(120),
            Duration::from_secs(120),
            Duration::from_secs(600),
        );
        for _ in 0..MAX_INVITES_PER_WINDOW {
            hub.create_invite().await.unwrap();
        }
        assert_eq!(hub.create_invite().await.err(), Some(HubError::RateLimited));
    }
}
