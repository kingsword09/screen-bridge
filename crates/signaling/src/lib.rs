//! Self-hosted ephemeral rendezvous for ScreenBridge Internet sessions.

mod room;
mod turn;
mod web;

pub use room::{
    HubError, Invite, PeerRole, SignalHub, SignalMessage, SignalParticipant, SignalSender,
};
pub use screenbridge_core::signaling::TurnCredentials;
pub use turn::{TurnCredentialError, TurnCredentialIssuer};
pub use web::router;
