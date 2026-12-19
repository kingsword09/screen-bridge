//! Synthetic local integration probe. Reports only allowlisted path/count/status evidence.

use anyhow::{bail, Result};
use screenbridge_internet_transport::{
    authenticate_controller, authenticate_host, channel_options, join_host, join_viewer,
    CandidateTypeCounts, ChannelKind, IceConfiguration, PeerPathEvidence, SelectedPath,
};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::Arc,
    time::Duration,
};
use webrtc::{
    peer_connection::{
        PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler, RTCConfigurationBuilder,
        RTCIceGatheringState, SettingEngineBuilder,
    },
    runtime::default_runtime,
};

struct InitializationEvents(Arc<tokio::sync::Notify>);

#[async_trait::async_trait]
impl PeerConnectionEventHandler for InitializationEvents {
    async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
        if state == RTCIceGatheringState::Complete {
            self.0.notify_one();
        }
    }
}

async fn initialization(
    disable_mdns: bool,
) -> std::result::Result<(), (&'static str, &'static str)> {
    let runtime = default_runtime().ok_or(("runtime", "peer_initialization_failed"))?;
    let gathered = Arc::new(tokio::sync::Notify::new());
    let mut builder = PeerConnectionBuilder::new()
        .with_configuration(RTCConfigurationBuilder::new().build())
        .with_handler(Arc::new(InitializationEvents(gathered.clone())))
        .with_runtime(runtime)
        .with_udp_addrs(vec!["0.0.0.0:0"])
        .with_data_channel_send_buffer_limit(8 * 1024 * 1024);
    if disable_mdns {
        builder = builder.with_setting_engine(
            SettingEngineBuilder::new()
                .with_multicast_dns_mode(rtc_ice::mdns::MulticastDnsMode::Disabled)
                .build(),
        );
    }
    let peer = builder.build().await.map_err(|e| {
        (
            "build_peer",
            join_failure(e.into(), "peer_initialization_failed"),
        )
    })?;
    let _control = peer
        .create_data_channel(
            screenbridge_internet_transport::CONTROL_CHANNEL,
            Some(channel_options(ChannelKind::Control)),
        )
        .await
        .map_err(|e| {
            (
                "create_control_channel",
                join_failure(e.into(), "peer_initialization_failed"),
            )
        })?;
    let _media = peer
        .create_data_channel(
            screenbridge_internet_transport::MEDIA_CHANNEL,
            Some(channel_options(ChannelKind::Media)),
        )
        .await
        .map_err(|e| {
            (
                "create_media_channel",
                join_failure(e.into(), "peer_initialization_failed"),
            )
        })?;
    let offer = peer.create_offer(None).await.map_err(|e| {
        (
            "create_offer",
            join_failure(e.into(), "peer_initialization_failed"),
        )
    })?;
    peer.set_local_description(offer).await.map_err(|e| {
        (
            "set_local_description",
            join_failure(e.into(), "peer_initialization_failed"),
        )
    })?;
    tokio::time::timeout(Duration::from_secs(20), gathered.notified())
        .await
        .map_err(|_| ("gather_candidates", "ice_candidate_gathering_failed"))?;
    peer.close().await.map_err(|e| {
        (
            "close_peer",
            join_failure(e.into(), "peer_initialization_failed"),
        )
    })?;
    Ok(())
}

fn invite() -> std::result::Result<String, &'static str> {
    let mut stream =
        TcpStream::connect(("127.0.0.1", 8787)).map_err(|_| "invite_connection_failed")?;
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(|_| "invite_connection_failed")?;
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .map_err(|_| "invite_connection_failed")?;
    stream.write_all(b"POST /v1/invites HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .map_err(|_| "invite_request_failed")?;
    let mut bytes = Vec::new();
    stream
        .take(8193)
        .read_to_end(&mut bytes)
        .map_err(|_| "invite_response_failed")?;
    if bytes.len() > 8192 {
        return Err("invite_response_invalid");
    }
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or("invite_response_invalid")?;
    let header = std::str::from_utf8(&bytes[..split]).map_err(|_| "invite_response_invalid")?;
    if !header
        .lines()
        .next()
        .is_some_and(|line| line.split_ascii_whitespace().nth(1) == Some("201"))
    {
        return Err("invite_http_rejected");
    }
    let body: Value =
        serde_json::from_slice(&bytes[split + 4..]).map_err(|_| "invite_response_invalid")?;
    let code = body["code"].as_str().ok_or("invite_response_invalid")?;
    if code.len() != 32 || !code.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("invite_response_invalid");
    }
    Ok(code.to_owned())
}

fn counts(value: CandidateTypeCounts) -> Value {
    json!({"host": value.host, "srflx": value.server_reflexive,
        "prflx": value.peer_reflexive, "relay": value.relay, "unknown": value.unknown})
}

fn evidence(value: PeerPathEvidence) -> Result<Value> {
    if !value.selected_local_is_relay
        || !value.selected_remote_is_relay
        || !value.local_candidates.relay_only()
        || !value.remote_candidates.relay_only()
    {
        bail!("nominated pair or descriptions violate relay-only")
    }
    Ok(
        json!({"selected_local_type": "relay", "selected_remote_type": "relay",
        "local_candidate_counts": counts(value.local_candidates),
        "remote_candidate_counts": counts(value.remote_candidates)}),
    )
}

fn join_failure(error: anyhow::Error, fallback: &'static str) -> &'static str {
    // Compare only exact contexts authored by this repository. The original error stays in
    // memory and is never printed, so SDP/candidates/remote error text cannot enter the report.
    for cause in error.chain() {
        let context = cause.to_string();
        match context.as_str() {
            "ICE candidate gathering timed out" | "ICE gathering event stream stopped" => {
                return "ice_candidate_gathering_failed";
            }
            "ICE data channel open timed out"
            | "ICE data channel closed before opening"
            | "ICE data channel event stream ended before opening" => {
                return "ice_channel_open_failed";
            }
            "waiting for ICE data channels timed out"
            | "peer closed before both ICE data channels arrived" => {
                return "ice_channel_attachment_failed";
            }
            "connecting to signaling service timed out" => return "signaling_connect_failed",
            "sending signaling message timed out" => return "signaling_send_failed",
            "waiting for signaling message timed out"
            | "signaling service closed the WebSocket"
            | "signaling WebSocket closed" => return "signaling_receive_failed",
            "invalid signaling JSON" => return "signaling_json_invalid",
            "invalid WebRTC SDP offer from signaling service"
            | "invalid WebRTC SDP answer from signaling service" => {
                return "signaling_description_invalid";
            }
            _ => {}
        }
        for (prefix, reason) in [
            (
                "signaling service rejected invitation: ",
                "signaling_invitation_rejected",
            ),
            (
                "signaling service rejected negotiation: ",
                "signaling_negotiation_rejected",
            ),
            (
                "unexpected signaling message before pairing: ",
                "signaling_pairing_message_unexpected",
            ),
            (
                "unexpected signaling message while waiting for answer: ",
                "signaling_answer_message_unexpected",
            ),
            (
                "unexpected signaling message while waiting for offer: ",
                "signaling_offer_message_unexpected",
            ),
        ] {
            if context.starts_with(prefix) {
                return reason;
            }
        }
        if let Some(error) = cause.downcast_ref::<webrtc::error::Error>() {
            use webrtc::error::Error as E;
            return match error {
                E::Crypto(_) => "webrtc_crypto_failed",
                E::Io(_) => "webrtc_io_failed",
                E::Std(_) => "webrtc_standard_error",
                E::OtherIceErr(_) => "webrtc_ice_failed",
                E::OtherTurnErr(_) => "webrtc_turn_failed",
                E::OtherStunErr(_) => "webrtc_stun_failed",
                E::OtherDtlsErr(_) => "webrtc_dtls_failed",
                E::OtherSctpErr(_) => "webrtc_sctp_failed",
                E::OtherDataChannelErr(_) => "webrtc_data_channel_failed",
                E::OtherSdpErr(_) => "webrtc_sdp_failed",
                E::OtherPeerConnectionErr(_) => "webrtc_peer_connection_failed",
                E::Other(detail) if detail == "peer connection driver stopped" => {
                    "webrtc_driver_stopped"
                }
                E::Other(detail) if detail == "no udp_sockets or tcp_listeners available" => {
                    "webrtc_no_bound_socket"
                }
                E::Other(detail)
                    if matches!(
                        detail.as_str(),
                        "Operation not permitted (os error 1)"
                            | "io error: Operation not permitted (os error 1)"
                    ) =>
                {
                    "webrtc_init_operation_not_permitted"
                }
                E::Other(detail)
                    if matches!(
                        detail.as_str(),
                        "Permission denied (os error 13)"
                            | "io error: Permission denied (os error 13)"
                    ) =>
                {
                    "webrtc_init_permission_denied"
                }
                E::Other(detail)
                    if matches!(detail.as_str(), "SendError(..)" | "SendError(IceGathering)") =>
                {
                    "webrtc_driver_channel_closed"
                }
                E::Other(_) => "webrtc_other_error",
                E::ErrNoCandidatePairs => "webrtc_candidate_pairs_missing",
                E::ErrNoTurnCredentials
                | E::ErrTurnCredentials
                | E::ErrUsernameEmpty
                | E::ErrPasswordEmpty => "webrtc_turn_credentials_invalid",
                E::ErrInvalidUrl | E::ErrUrlParse | E::ErrHost | E::ErrProtoType | E::ErrPort => {
                    "webrtc_ice_url_invalid"
                }
                E::ErrNoInterface
                | E::ErrBindFailed
                | E::ErrNoAddressAssigned
                | E::ErrAddressAlreadyInUse => "webrtc_bind_failed",
                E::ErrConnectionClosed | E::ErrAlreadyClosed | E::ErrUseClosedNetworkConn => {
                    "webrtc_connection_closed"
                }
                E::ErrTimeout => "webrtc_timeout",
                _ => "webrtc_unclassified_error",
            };
        }
        if cause
            .downcast_ref::<tokio_tungstenite::tungstenite::Error>()
            .is_some()
        {
            return "signaling_websocket_failed";
        }
        if cause.downcast_ref::<std::io::Error>().is_some() {
            return "transport_io_failed";
        }
    }
    fallback
}

fn wrong_pake_rejection_confirmed(
    controller: &Result<screenbridge_internet_transport::SecureDataChannels>,
    host: &Result<screenbridge_internet_transport::SecureDataChannels>,
) -> bool {
    controller.as_ref().err().is_some_and(|error| {
        error.chain().any(|cause| {
            matches!(
                cause.downcast_ref::<pakery_spake2::Spake2Error>(),
                Some(pakery_spake2::Spake2Error::ConfirmationFailed)
            )
        })
    }) && host.is_err()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_diagnostics_never_return_raw_transport_errors() {
        let error = anyhow::anyhow!("private opaque transport failure")
            .context("ICE candidate gathering timed out");
        assert_eq!(
            join_failure(error, "viewer_join_failed"),
            "ice_candidate_gathering_failed"
        );
        let unknown = anyhow::anyhow!("private opaque transport failure");
        assert_eq!(
            join_failure(unknown, "host_join_failed"),
            "host_join_failed"
        );
        let crypto = anyhow::Error::new(webrtc::error::Error::Crypto(
            "private opaque crypto failure".into(),
        ));
        assert_eq!(
            join_failure(crypto, "host_join_failed"),
            "webrtc_crypto_failed"
        );
        let reject =
            anyhow::anyhow!("signaling service rejected invitation: private opaque detail");
        assert_eq!(
            join_failure(reject, "viewer_join_failed"),
            "signaling_invitation_rejected"
        );
        let init = anyhow::Error::new(webrtc::error::Error::Other(
            "io error: Operation not permitted (os error 1)".into(),
        ));
        assert_eq!(
            join_failure(init, "viewer_join_failed"),
            "webrtc_init_operation_not_permitted"
        );
    }

    #[test]
    fn wrong_pake_requires_typed_confirmation_failure_and_both_peers_closed() {
        let controller_io = Err(anyhow::Error::new(std::io::Error::from(
            std::io::ErrorKind::ConnectionReset,
        )));
        let host_io = Err(anyhow::Error::new(std::io::Error::from(
            std::io::ErrorKind::UnexpectedEof,
        )));
        assert!(!wrong_pake_rejection_confirmed(&controller_io, &host_io));
        let controller_auth = Err(anyhow::Error::new(
            pakery_spake2::Spake2Error::ConfirmationFailed,
        ));
        assert!(wrong_pake_rejection_confirmed(&controller_auth, &host_io));
    }
}

async fn peers() -> std::result::Result<
    (
        screenbridge_internet_transport::PeerSession,
        screenbridge_internet_transport::PeerSession,
    ),
    &'static str,
> {
    let code = tokio::task::spawn_blocking(invite)
        .await
        .map_err(|_| "invite_task_failed")??;
    let host = async {
        join_host(
            "ws://127.0.0.1:8787",
            &code,
            IceConfiguration {
                servers: vec![],
                relay_only: true,
            },
        )
        .await
        .map_err(|error| join_failure(error, "host_join_failed"))
    };
    let viewer = async {
        join_viewer(
            "ws://127.0.0.1:8787",
            &code,
            IceConfiguration {
                servers: vec![],
                relay_only: true,
            },
        )
        .await
        .map_err(|error| join_failure(error, "viewer_join_failed"))
    };
    let (host, viewer) = tokio::try_join!(host, viewer)?;
    Ok((viewer, host))
}

async fn run() -> std::result::Result<Value, &'static str> {
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|_| "fixture_input_invalid")?;
    let input: Value = serde_json::from_str(&input).map_err(|_| "fixture_input_invalid")?;
    let secret = input["pake_secret"]
        .as_str()
        .ok_or("fixture_input_invalid")?
        .as_bytes()
        .to_vec();
    if secret.len() < 16 || secret.len() > 256 {
        return Err("fixture_input_invalid");
    }
    let (viewer, host) = peers().await?;
    let viewer_path = evidence(
        viewer
            .path_evidence()
            .await
            .map_err(|_| "selected_pair_not_relay")?
            .ok_or("selected_pair_not_relay")?,
    )
    .map_err(|_| "selected_pair_not_relay")?;
    let host_path = evidence(
        host.path_evidence()
            .await
            .map_err(|_| "selected_pair_not_relay")?
            .ok_or("selected_pair_not_relay")?,
    )
    .map_err(|_| "selected_pair_not_relay")?;
    if viewer
        .selected_path()
        .await
        .map_err(|_| "selected_pair_not_relay")?
        != Some(SelectedPath::Relay)
        || host
            .selected_path()
            .await
            .map_err(|_| "selected_pair_not_relay")?
            != Some(SelectedPath::Relay)
    {
        return Err("selected_pair_not_relay");
    }
    let (viewer, host) = tokio::try_join!(
        authenticate_controller(viewer, &secret),
        authenticate_host(host, &secret)
    )
    .map_err(|_| "pake_authentication_failed")?;
    let control_vh = b"synthetic relay controller to host control";
    viewer
        .send_control_record(0x44, control_vh)
        .await
        .map_err(|_| "control_channel_failed")?;
    if host
        .receive_control_record()
        .await
        .map_err(|_| "control_channel_failed")?
        != (0x44, control_vh.to_vec())
    {
        return Err("control_channel_failed");
    }
    let control_hv = vec![0xA5; 40 * 1024];
    host.send_control_record(0x45, &control_hv)
        .await
        .map_err(|_| "control_channel_failed")?;
    if viewer
        .receive_control_record()
        .await
        .map_err(|_| "control_channel_failed")?
        != (0x45, control_hv)
    {
        return Err("control_channel_failed");
    }
    let mut route = [0u8; 8];
    route[..2].copy_from_slice(&screenbridge_core::proto::MAGIC.to_le_bytes());
    route[2] = screenbridge_core::proto::U_VIDEO;
    route[4..].copy_from_slice(&0x1234u32.to_le_bytes());
    viewer
        .send_media_packet(&route, b"synthetic relay media forward")
        .await
        .map_err(|_| "media_channel_failed")?;
    if host
        .receive_media_packet()
        .await
        .map_err(|_| "media_channel_failed")?
        != (route, b"synthetic relay media forward".to_vec())
    {
        return Err("media_channel_failed");
    }
    route[2] = screenbridge_core::proto::U_NACK;
    host.send_media_packet(&route, b"synthetic relay media reverse")
        .await
        .map_err(|_| "media_channel_failed")?;
    if viewer
        .receive_media_packet()
        .await
        .map_err(|_| "media_channel_failed")?
        != (route, b"synthetic relay media reverse".to_vec())
    {
        return Err("media_channel_failed");
    }
    viewer.close().await.map_err(|_| "control_channel_failed")?;
    host.close().await.map_err(|_| "control_channel_failed")?;

    // A fresh invite and ICE connection ensure that auth failure is not borrowed from the
    // earlier authenticated session. The closed DataChannels do not regain authorization.
    let (wrong_viewer, wrong_host) = peers().await?;
    evidence(
        wrong_viewer
            .path_evidence()
            .await
            .map_err(|_| "selected_pair_not_relay")?
            .ok_or("selected_pair_not_relay")?,
    )
    .map_err(|_| "selected_pair_not_relay")?;
    evidence(
        wrong_host
            .path_evidence()
            .await
            .map_err(|_| "selected_pair_not_relay")?
            .ok_or("selected_pair_not_relay")?,
    )
    .map_err(|_| "selected_pair_not_relay")?;
    let (controller_result, host_result) = tokio::join!(
        authenticate_controller(wrong_viewer, b"distinct invalid fixture secret"),
        authenticate_host(wrong_host, &secret)
    );
    if !wrong_pake_rejection_confirmed(&controller_result, &host_result) {
        return Err("wrong_pake_rejection_unconfirmed");
    }
    Ok(
        json!({"ready": true, "scope": "internal_real_coturn_relay_pake_synthetic_payload",
        "viewer": viewer_path, "host": host_path, "pake_confirmed": true,
        "bidirectional_control_verified": true, "large_control_fragmentation_verified": true,
        "bidirectional_media_verified": true, "fresh_wrong_pake_rejected_by_both_peers": true,
        "public_network_nat_device_media_and_ui": "not_checked"}),
    )
}

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() {
    if std::env::args().nth(1).as_deref() == Some("--initialization-only") {
        let disable_mdns = std::env::args().any(|argument| argument == "--disable-mdns");
        let outcome =
            tokio::time::timeout(Duration::from_secs(45), initialization(disable_mdns)).await;
        let (ready, api, reason) = match outcome {
            Ok(Ok(())) => (true, "completed", "peer_initialization_passed"),
            Ok(Err((api, reason))) => (false, api, reason),
            Err(_) => (false, "timeout", "peer_initialization_timeout"),
        };
        println!(
            "{}",
            json!({"scope": "local_no_turn_peer_initialization_only", "ready": ready, "api": api, "mdns_disabled": disable_mdns, "reason": reason})
        );
        std::process::exit(if ready { 0 } else { 1 });
    }
    // Failures are mapped to a finite safe stage code; no raw error/SDP is returned.
    let outcome = tokio::time::timeout(Duration::from_secs(150), run()).await;
    match outcome {
        Ok(Ok(report)) => println!("{report}"),
        Ok(Err(reason)) => {
            println!(
                "{}",
                json!({"ready": false, "scope": "internal_real_coturn_relay_pake_synthetic_payload", "reason": reason})
            );
            std::process::exit(1);
        }
        Err(_) => {
            println!(
                "{}",
                json!({"ready": false, "scope": "internal_real_coturn_relay_pake_synthetic_payload", "reason": "probe_timeout"})
            );
            std::process::exit(1);
        }
    }
}
