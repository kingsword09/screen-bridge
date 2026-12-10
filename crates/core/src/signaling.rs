//! Wire types shared by the self-hosted rendezvous service and native clients.
//!
//! These messages carry only short-lived pairing and ICE negotiation data. They never carry
//! ScreenBridge session keys, PAKE messages, or remote-control payloads.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PeerRole {
    Host,
    Viewer,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SignalMessage {
    Offer { sdp: String },
    Answer { sdp: String },
    IceCandidate { candidate: String },
    End,
    PeerReady,
    PeerLeft,
    Error { reason: String },
}

impl SignalMessage {
    pub fn is_client_negotiation(&self) -> bool {
        matches!(
            self,
            Self::Offer { .. } | Self::Answer { .. } | Self::IceCandidate { .. } | Self::End
        )
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SignalInvite {
    pub code: String,
    pub expires_in_seconds: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct TurnCredentials {
    pub urls: Vec<String>,
    pub username: String,
    pub credential: String,
    pub expires_at_unix: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signaling_payload_has_stable_wire_discriminants() {
        let message = SignalMessage::Offer {
            sdp: "v=0\r\n".into(),
        };
        let encoded = serde_json::to_string(&message).unwrap();
        assert_eq!(encoded, r#"{"type":"offer","sdp":"v=0\r\n"}"#);
        assert_eq!(
            serde_json::from_str::<SignalMessage>(&encoded).unwrap(),
            message
        );
        assert!(!SignalMessage::PeerReady.is_client_negotiation());
    }
}
