use anyhow::{bail, Context, Result};
use futures_util::{SinkExt, StreamExt};
use screenbridge_core::signaling::{PeerRole, SignalMessage, TurnCredentials};
use std::{net::SocketAddr, time::Duration};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, http::header::AUTHORIZATION, Message},
};
use webrtc::peer_connection::RTCSessionDescription;

use crate::{
    accept_offer, authenticate_controller, authenticate_host, create_offer, finish_answer,
    finish_offer, serve_host, IceConfiguration, PeerSession, SecureDataChannels, ViewerProxy,
};

const SIGNAL_TIMEOUT: Duration = Duration::from_secs(60);

/// Joins as the host, authenticates the v3 PAKE inside ICE, then bridges the secure channels to
/// the already-running local host sockets (TCP `port`, UDP `port + 1`).
pub async fn join_host_tunnel(
    signal_base: &str,
    invite_code: &str,
    password: &[u8],
    host_control_port: u16,
    ice: IceConfiguration,
) -> Result<tokio::task::JoinHandle<Result<()>>> {
    let udp_port = host_control_port
        .checked_add(1)
        .context("host UDP port overflow")?;
    let peer = join_host(signal_base, invite_code, ice).await?;
    let secure = authenticate_host(peer, password).await?;
    let tcp = SocketAddr::from(([127, 0, 0, 1], host_control_port));
    let udp = SocketAddr::from(([127, 0, 0, 1], udp_port));
    Ok(serve_host(secure, tcp, udp))
}

/// Joins as the controller, authenticates v3 PAKE inside ICE, and returns a loopback proxy
/// address usable by the existing `screenbridge_core::net::connect` implementation.
pub async fn join_viewer_tunnel(
    signal_base: &str,
    invite_code: &str,
    password: &[u8],
    ice: IceConfiguration,
) -> Result<ViewerProxy> {
    let peer = join_viewer(signal_base, invite_code, ice).await?;
    let selected_path = peer
        .selected_path()
        .await?
        .unwrap_or(crate::SelectedPath::Direct);
    let secure: SecureDataChannels = authenticate_controller(peer, password).await?;
    Ok(ViewerProxy::start_with_path(secure, selected_path).await?)
}

/// Joins an existing invitation as the host. `signal_base` is the operator-configured `wss://`
/// origin; the invitation is carried in Authorization so it does not appear in ordinary URL logs.
pub async fn join_host(
    signal_base: &str,
    invite_code: &str,
    ice: IceConfiguration,
) -> Result<PeerSession> {
    join_host_with_udp_addrs(signal_base, invite_code, ice, vec!["0.0.0.0:0"]).await
}

async fn join_host_with_udp_addrs(
    signal_base: &str,
    invite_code: &str,
    ice: IceConfiguration,
    udp_addrs: Vec<&'static str>,
) -> Result<PeerSession> {
    let mut socket = connect_invite(signal_base, invite_code, PeerRole::Host).await?;
    let turn = expect_peer_ready(&mut socket).await?;
    let ice = add_turn_credentials(ice, turn);
    let offer = match recv_signal(&mut socket).await? {
        SignalMessage::Offer { sdp } => serde_json::from_str::<RTCSessionDescription>(&sdp)
            .context("invalid WebRTC SDP offer from signaling service")?,
        SignalMessage::Error { reason } => bail!("signaling service rejected invitation: {reason}"),
        other => bail!("unexpected signaling message while waiting for offer: {other:?}"),
    };
    let (pending, answer) = accept_offer(ice, udp_addrs, offer).await?;
    send_signal(
        &mut socket,
        SignalMessage::Answer {
            sdp: serde_json::to_string(&answer)?,
        },
    )
    .await?;
    let session = finish_answer(pending).await?;
    let _ = socket.close(None).await;
    Ok(session)
}

/// Joins an existing invitation as the viewer and initiates ICE negotiation.
pub async fn join_viewer(
    signal_base: &str,
    invite_code: &str,
    ice: IceConfiguration,
) -> Result<PeerSession> {
    join_viewer_with_udp_addrs(signal_base, invite_code, ice, vec!["0.0.0.0:0"]).await
}

async fn join_viewer_with_udp_addrs(
    signal_base: &str,
    invite_code: &str,
    ice: IceConfiguration,
    udp_addrs: Vec<&'static str>,
) -> Result<PeerSession> {
    let mut socket = connect_invite(signal_base, invite_code, PeerRole::Viewer).await?;
    let turn = expect_peer_ready(&mut socket).await?;
    let ice = add_turn_credentials(ice, turn);
    let (pending, offer) = create_offer(ice, udp_addrs).await?;
    send_signal(
        &mut socket,
        SignalMessage::Offer {
            sdp: serde_json::to_string(&offer)?,
        },
    )
    .await?;
    let answer = match recv_signal(&mut socket).await? {
        SignalMessage::Answer { sdp } => serde_json::from_str::<RTCSessionDescription>(&sdp)
            .context("invalid WebRTC SDP answer from signaling service")?,
        SignalMessage::Error { reason } => {
            bail!("signaling service rejected negotiation: {reason}")
        }
        other => bail!("unexpected signaling message while waiting for answer: {other:?}"),
    };
    let session = finish_offer(pending, answer).await?;
    let _ = socket.close(None).await;
    Ok(session)
}

async fn connect_invite(
    signal_base: &str,
    invite_code: &str,
    role: PeerRole,
) -> Result<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
> {
    let role = match role {
        PeerRole::Host => "host",
        PeerRole::Viewer => "viewer",
    };
    let base = validate_signal_base(signal_base)?;
    let url = format!(
        "{}/v1/ice/ws?role={role}",
        base.as_str().trim_end_matches('/')
    );
    let mut request = url
        .into_client_request()
        .context("invalid signaling service URL")?;
    request
        .headers_mut()
        .insert(AUTHORIZATION, format!("Bearer {invite_code}").parse()?);
    let (socket, _) = tokio::time::timeout(SIGNAL_TIMEOUT, connect_async(request))
        .await
        .context("connecting to signaling service timed out")??;
    Ok(socket)
}

fn validate_signal_base(signal_base: &str) -> Result<url::Url> {
    let url = url::Url::parse(signal_base.trim())
        .context("signaling service URL must be an absolute URL")?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        bail!("signaling service URL must not embed credentials, query parameters or fragments");
    }
    let allowed = match url.scheme() {
        "wss" => true,
        "ws" => url.host_str().is_some_and(|host| {
            host.eq_ignore_ascii_case("localhost")
                || host
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
        }),
        _ => false,
    };
    if !allowed {
        bail!("signaling requires wss://; ws:// is allowed only for loopback development tests");
    }
    if !matches!(url.path(), "" | "/") {
        bail!("signaling service URL must be an origin without a path");
    }
    Ok(url)
}

async fn recv_signal(
    socket: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
) -> Result<SignalMessage> {
    loop {
        let message = tokio::time::timeout(SIGNAL_TIMEOUT, socket.next())
            .await
            .context("waiting for signaling message timed out")?
            .context("signaling service closed the WebSocket")??;
        match message {
            Message::Text(text) => {
                return serde_json::from_str(&text).context("invalid signaling JSON");
            }
            Message::Ping(payload) => socket.send(Message::Pong(payload)).await?,
            Message::Close(_) => bail!("signaling WebSocket closed"),
            Message::Binary(_) | Message::Pong(_) | Message::Frame(_) => {
                bail!("unsupported signaling WebSocket frame")
            }
        }
    }
}

async fn send_signal(
    socket: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    message: SignalMessage,
) -> Result<()> {
    let text = serde_json::to_string(&message)?;
    tokio::time::timeout(SIGNAL_TIMEOUT, socket.send(Message::Text(text.into())))
        .await
        .context("sending signaling message timed out")??;
    Ok(())
}

async fn expect_peer_ready(
    socket: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
) -> Result<Option<TurnCredentials>> {
    match recv_signal(socket).await? {
        SignalMessage::PeerReady { turn } => Ok(turn),
        SignalMessage::Error { reason } => bail!("signaling service rejected invitation: {reason}"),
        other => bail!("unexpected signaling message before pairing: {other:?}"),
    }
}

fn add_turn_credentials(
    mut ice: IceConfiguration,
    turn: Option<TurnCredentials>,
) -> IceConfiguration {
    if let Some(turn) = turn {
        ice.servers.push(webrtc::peer_connection::RTCIceServer {
            urls: turn.urls,
            username: turn.username,
            credential: turn.credential,
        });
    }
    ice
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{authenticate_controller, authenticate_host, SessionRole};
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use hmac::{Hmac, Mac};
    use screenbridge_signaling::{router, SignalHub, TurnCredentialIssuer};
    use sha1::Sha1;
    use std::{net::SocketAddr, sync::Arc};
    use tokio::net::{TcpListener, UdpSocket};
    use turn::{
        auth::{generate_auth_key, AuthHandler},
        relay::relay_none::RelayAddressGeneratorNone,
        server::{
            config::{ConnConfig, ServerConfig},
            Server as TurnServer,
        },
    };
    use webrtc::peer_connection::RTCIceServer;
    use webrtc_util::vnet::net::Net;

    fn ice_failure_class(error: &anyhow::Error) -> String {
        let has = |message: &str| error.chain().any(|cause| cause.to_string() == message);
        let class = if has("waiting for ICE data channels timed out") {
            "remote_data_channels_timeout"
        } else if has("ICE data channel open timed out") {
            "ice_channel_open_timeout"
        } else if has("ICE candidate gathering timed out") {
            "ice_candidate_gather_timeout"
        } else if has("ICE data channel closed before opening") {
            "ice_channel_closed_before_open"
        } else if has("ICE data channel event stream ended before opening") {
            "ice_channel_event_stream_ended"
        } else {
            "other_failure"
        };
        let snapshot = error.chain().find_map(|cause| {
            cause
                .to_string()
                .strip_prefix("transport state snapshot: ")
                .map(str::to_owned)
        });
        let Some(snapshot) = snapshot else {
            return class.into();
        };
        let fields: Vec<_> = snapshot.split(',').collect();
        let state_is_safe = |prefix: &str, allowed: &[&str]| {
            fields
                .iter()
                .find_map(|field| field.strip_prefix(prefix))
                .is_some_and(|value| allowed.contains(&value))
        };
        let valid = fields.len() == 4
            && state_is_safe(
                "sctp=",
                &[
                    "not_negotiated",
                    "New",
                    "Connecting",
                    "Connected",
                    "Closed",
                    "Failed",
                    "unavailable",
                ],
            )
            && state_is_safe(
                "dtls=",
                &[
                    "New",
                    "Connecting",
                    "Connected",
                    "Closed",
                    "Failed",
                    "unavailable",
                ],
            )
            && state_is_safe(
                "ice=",
                &[
                    "New",
                    "Checking",
                    "Connected",
                    "Completed",
                    "Failed",
                    "Disconnected",
                    "Closed",
                    "unavailable",
                ],
            )
            && state_is_safe("selected_pair=", &["true", "false"]);
        if valid {
            format!("{class};{snapshot}")
        } else {
            class.into()
        }
    }

    #[test]
    fn signaling_url_requires_tls_except_for_loopback_development() {
        assert!(validate_signal_base("wss://signal.example.test").is_ok());
        assert!(validate_signal_base("ws://127.0.0.1:8787").is_ok());
        assert!(validate_signal_base("ws://localhost:8787").is_ok());
        assert!(validate_signal_base("ws://signal.example.test").is_err());
        assert!(validate_signal_base("https://signal.example.test").is_err());
        assert!(validate_signal_base("wss://user:pass@signal.example.test").is_err());
        assert!(validate_signal_base("wss://signal.example.test/path").is_err());
    }

    struct TestTurnAuth {
        secret: String,
    }

    impl AuthHandler for TestTurnAuth {
        fn auth_handle(
            &self,
            username: &str,
            realm: &str,
            _source: SocketAddr,
        ) -> Result<Vec<u8>, turn::Error> {
            let Some((expiry, _invite)) = username.split_once(':') else {
                return Err(turn::Error::ErrFakeErr);
            };
            let Ok(expiry) = expiry.parse::<u64>() else {
                return Err(turn::Error::ErrFakeErr);
            };
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| turn::Error::ErrFakeErr)?
                .as_secs();
            if expiry <= now {
                return Err(turn::Error::ErrFakeErr);
            }
            let mut mac = Hmac::<Sha1>::new_from_slice(self.secret.as_bytes())
                .map_err(|_| turn::Error::ErrFakeErr)?;
            mac.update(username.as_bytes());
            let password = STANDARD.encode(mac.finalize().into_bytes());
            Ok(generate_auth_key(username, realm, &password))
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn self_hosted_signaling_completes_direct_ice_and_both_data_channels() -> Result<()> {
        let _ice_test_guard = crate::ICE_INTEGRATION_TEST_LOCK.lock().await;
        let hub = SignalHub::new(
            8,
            Duration::from_secs(10),
            Duration::from_secs(10),
            Duration::from_secs(60),
        );
        let invite = hub.create_invite().await?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let service_hub = hub.clone();
        let server = tokio::spawn(async move {
            axum::serve(listener, router(service_hub, None))
                .await
                .unwrap()
        });
        let signaling = format!("ws://{address}");

        let host_signal = signaling.clone();
        let code = invite.code.clone();
        // This verifies signaling and the authenticated application payload over local ICE.
        // Wildcard/interface candidate behavior is diagnosed separately so a local firewall or
        // multihoming change cannot make the signaling contract flaky.
        let mut host = tokio::spawn(async move {
            join_host_with_udp_addrs(
                &host_signal,
                &code,
                IceConfiguration::default(),
                vec!["127.0.0.1:0"],
            )
            .await
            .context("initial host signaling/ICE setup")
        });
        tokio::time::sleep(Duration::from_millis(30)).await;
        let viewer = join_viewer_with_udp_addrs(
            &signaling,
            &invite.code,
            IceConfiguration::default(),
            vec!["127.0.0.1:0"],
        )
        .await;
        let (viewer, host) = match viewer {
            Ok(viewer) => (
                viewer,
                host.await
                    .context("initial host signaling task panicked")??,
            ),
            Err(viewer_error) => {
                let host_outcome = tokio::time::timeout(Duration::from_secs(2), &mut host).await;
                let host_class = match host_outcome {
                    Ok(Ok(Ok(session))) => {
                        let _ = session.close().await;
                        "host_session_opened".to_owned()
                    }
                    Ok(Ok(Err(error))) => ice_failure_class(&error),
                    Ok(Err(_)) => "host_task_panicked".to_owned(),
                    Err(_) => {
                        host.abort();
                        "host_task_cancelled_after_timeout".to_owned()
                    }
                };
                server.abort();
                return Err(viewer_error
                    .context("initial viewer signaling/ICE setup")
                    .context(format!("sanitized host-side outcome: {host_class}")));
            }
        };

        assert_eq!(
            viewer.selected_path().await?,
            Some(crate::SelectedPath::Direct)
        );
        assert_eq!(
            host.selected_path().await?,
            Some(crate::SelectedPath::Direct)
        );
        let (viewer, host) = tokio::try_join!(
            authenticate_controller(viewer, b"correct WAN password"),
            authenticate_host(host, b"correct WAN password"),
        )?;
        assert_eq!(viewer.role(), SessionRole::Controller);
        assert_eq!(host.role(), SessionRole::Host);
        viewer
            .send_control_record(0x44, b"PAKE-authenticated WAN control record")
            .await?;
        assert_eq!(
            host.receive_control_record().await?,
            (0x44, b"PAKE-authenticated WAN control record".to_vec())
        );
        let large_control_record = vec![0xA5; 40 * 1024];
        viewer
            .send_control_record(0x45, &large_control_record)
            .await?;
        assert_eq!(
            host.receive_control_record().await?,
            (0x45, large_control_record)
        );
        let mut route = [0u8; 8];
        route[..2].copy_from_slice(&screenbridge_core::proto::MAGIC.to_le_bytes());
        route[2] = screenbridge_core::proto::U_MOUSE_MOVE;
        route[4..].copy_from_slice(&0x1234u32.to_le_bytes());
        viewer
            .send_media_packet(&route, b"PAKE-authenticated WAN media packet")
            .await?;
        assert_eq!(
            host.receive_media_packet().await?,
            (route, b"PAKE-authenticated WAN media packet".to_vec())
        );

        // The existing media protocol's recovery request and resent fragment use the same
        // authenticated, unordered channel as the LAN UDP packet adapter.
        route[2] = screenbridge_core::proto::U_NACK;
        viewer
            .send_media_packet(&route, b"frame=7 missing-fragment=0")
            .await?;
        assert_eq!(
            host.receive_media_packet().await?,
            (route, b"frame=7 missing-fragment=0".to_vec())
        );
        route[2] = screenbridge_core::proto::U_VIDEO;
        host.send_media_packet(&route, b"retransmitted frame fragment")
            .await?;
        assert_eq!(
            viewer.receive_media_packet().await?,
            (route, b"retransmitted frame fragment".to_vec())
        );

        viewer.close().await?;
        host.close().await?;

        let wrong_password_invite = hub.create_invite().await?;
        let host_signal = signaling.clone();
        let host_code = wrong_password_invite.code.clone();
        let host = tokio::spawn(async move {
            join_host_with_udp_addrs(
                &host_signal,
                &host_code,
                IceConfiguration::default(),
                vec!["127.0.0.1:0"],
            )
            .await
            .context("rejection host signaling/ICE setup")
        });
        tokio::time::sleep(Duration::from_millis(30)).await;
        let viewer = join_viewer_with_udp_addrs(
            &signaling,
            &wrong_password_invite.code,
            IceConfiguration::default(),
            vec!["127.0.0.1:0"],
        )
        .await
        .context("rejection viewer signaling/ICE setup")?;
        let host = host.await.context("wrong-password host task panicked")??;
        let (controller_auth, host_auth) = tokio::join!(
            authenticate_controller(viewer, b"wrong WAN password"),
            authenticate_host(host, b"correct WAN password"),
        );
        assert!(controller_auth.is_err());
        assert!(host_auth.is_err());
        server.abort();
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn relay_only_ice_uses_self_hosted_turn_and_still_carries_session_payload() -> Result<()>
    {
        let _ice_test_guard = crate::ICE_INTEGRATION_TEST_LOCK.lock().await;
        const TURN_SECRET: &str = "test-only-screenbridge-turn-secret-32-bytes";
        let listener = Arc::new(UdpSocket::bind("127.0.0.1:0").await?);
        let turn_port = listener.local_addr()?.port();
        let turn_server = TurnServer::new(ServerConfig {
            conn_configs: vec![ConnConfig {
                conn: listener,
                relay_addr_generator: Box::new(RelayAddressGeneratorNone {
                    address: "127.0.0.1".into(),
                    net: Arc::new(Net::new(None)),
                }),
            }],
            realm: "screenbridge.test".into(),
            auth_handler: Arc::new(TestTurnAuth {
                secret: TURN_SECRET.into(),
            }),
            channel_bind_timeout: Duration::ZERO,
            alloc_close_notify: None,
        })
        .await?;

        let issuer = TurnCredentialIssuer::new(
            vec![format!("turn:127.0.0.1:{turn_port}?transport=udp")],
            TURN_SECRET.as_bytes().to_vec(),
            Duration::from_secs(120),
        )?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs();
        let credentials = issuer.issue("test-invite", now)?;
        let ice = IceConfiguration {
            servers: vec![RTCIceServer {
                urls: credentials.urls,
                username: credentials.username,
                credential: credentials.credential,
            }],
            relay_only: true,
        };

        let (pending, offer) = create_offer(ice.clone(), vec!["127.0.0.1:0"]).await?;
        let (pending_answer, answer) = accept_offer(ice, vec!["127.0.0.1:0"], offer).await?;
        let viewer = finish_offer(pending, answer).await?;
        let host = finish_answer(pending_answer).await?;
        assert_eq!(
            viewer.selected_path().await?,
            Some(crate::SelectedPath::Relay)
        );
        assert_eq!(
            host.selected_path().await?,
            Some(crate::SelectedPath::Relay)
        );

        let (viewer, host) = tokio::try_join!(
            authenticate_controller(viewer, b"correct TURN password"),
            authenticate_host(host, b"correct TURN password"),
        )?;
        viewer
            .send_control_record(0x44, b"PAKE-authenticated TURN control record")
            .await?;
        assert_eq!(
            host.receive_control_record().await?,
            (0x44, b"PAKE-authenticated TURN control record".to_vec())
        );
        let mut route = [0u8; 8];
        route[..2].copy_from_slice(&screenbridge_core::proto::MAGIC.to_le_bytes());
        route[2] = screenbridge_core::proto::U_MOUSE_MOVE;
        route[4..].copy_from_slice(&0x1234u32.to_le_bytes());
        viewer
            .send_media_packet(&route, b"PAKE-authenticated TURN media packet")
            .await?;
        assert_eq!(
            host.receive_media_packet().await?,
            (route, b"PAKE-authenticated TURN media packet".to_vec())
        );

        viewer.close().await?;
        host.close().await?;
        turn_server.close().await?;
        Ok(())
    }
}
