//! ICE/DataChannel building blocks for the self-hosted Internet path.
//!
//! The LAN TCP/UDP path remains the default. This crate establishes the ICE peer transport
//! that later carries the existing PAKE-protected control stream and authenticated media packets.

mod peer;
mod secure_channel;
mod signaling;
mod tunnel;

use webrtc::data_channel::RTCDataChannelInit;

pub const CONTROL_CHANNEL: &str = "screenbridge-control-v3";
pub const MEDIA_CHANNEL: &str = "screenbridge-media-v3";

// These integration tests share host ICE sockets and race the local mDNS/UDP runtime when the
// Rust test harness runs them concurrently. Serialize only those tests; production sessions are
// unaffected.
#[cfg(test)]
pub(crate) static ICE_INTEGRATION_TEST_LOCK: tokio::sync::Mutex<()> =
    tokio::sync::Mutex::const_new(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelKind {
    Control,
    Media,
}

pub use peer::{
    accept_offer, create_offer, finish_answer, finish_offer, CandidateTypeCounts, IceConfiguration,
    PeerPathEvidence, PeerSession, PendingAnswer, PendingOffer, SelectedPath,
};
pub use secure_channel::{
    authenticate_controller, authenticate_host, SecureDataChannels, SessionRole,
};
pub use signaling::{join_host, join_host_tunnel, join_viewer, join_viewer_tunnel};
pub use tunnel::{serve_host, ViewerProxy};

/// Control records must arrive in order; media/input datagrams keep the low-latency unreliable
/// behavior of the existing UDP protocol.
pub fn channel_options(kind: ChannelKind) -> RTCDataChannelInit {
    match kind {
        ChannelKind::Control => RTCDataChannelInit::default(),
        ChannelKind::Media => RTCDataChannelInit {
            ordered: false,
            max_retransmits: Some(0),
            ..Default::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn local_ice_exchanges_reliable_control_and_unreliable_media() -> Result<()> {
        let _ice_test_guard = ICE_INTEGRATION_TEST_LOCK.lock().await;
        let (pending, offer) =
            create_offer(IceConfiguration::default(), vec!["127.0.0.1:0"]).await?;
        let (pending_answer, answer) =
            accept_offer(IceConfiguration::default(), vec!["127.0.0.1:0"], offer).await?;
        let offerer = finish_offer(pending, answer).await?;
        let answerer = finish_answer(pending_answer).await?;

        assert_eq!(offerer.selected_path().await?, Some(SelectedPath::Direct));
        assert_eq!(answerer.selected_path().await?, Some(SelectedPath::Direct));

        offerer.send_control(b"v3 PAKE control record").await?;
        offerer
            .send_media(b"v3 authenticated UDP media packet")
            .await?;
        assert_eq!(answerer.receive_control().await?, b"v3 PAKE control record");
        assert_eq!(
            answerer.receive_media().await?,
            b"v3 authenticated UDP media packet"
        );

        answerer.send_control(b"v3 PAKE response").await?;
        answerer.send_media(b"v3 media feedback packet").await?;
        assert_eq!(offerer.receive_control().await?, b"v3 PAKE response");
        assert_eq!(offerer.receive_media().await?, b"v3 media feedback packet");

        offerer.close().await?;
        answerer.close().await?;
        Ok(())
    }

    #[test]
    fn channel_profiles_match_reliability_requirements() {
        let control = channel_options(ChannelKind::Control);
        assert!(control.ordered);
        assert_eq!(control.max_retransmits, None);

        let media = channel_options(ChannelKind::Media);
        assert!(!media.ordered);
        assert_eq!(media.max_retransmits, Some(0));
    }
}
