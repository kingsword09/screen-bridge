use axum::{
    extract::{
        ws::{Message, WebSocket},
        Query, State, WebSocketUpgrade,
    },
    http::HeaderMap,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

use crate::{HubError, PeerRole, SignalHub, SignalMessage, TurnCredentialIssuer};
use screenbridge_core::signaling::TurnCredentials;

const MAX_SIGNAL_MESSAGE_BYTES: usize = 64 * 1024;

#[derive(Clone)]
struct WebState {
    hub: SignalHub,
    turn: Option<TurnCredentialIssuer>,
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
}

#[derive(Deserialize)]
struct JoinQuery {
    role: String,
}

#[derive(Serialize)]
struct ApiErrorBody {
    error: String,
}

#[derive(Debug, Error)]
enum ApiError {
    #[error(transparent)]
    Hub(#[from] HubError),
    #[error("TURN credentials are not configured")]
    TurnDisabled,
    #[error("system clock is before Unix epoch")]
    Clock,
    #[error(transparent)]
    Turn(#[from] crate::TurnCredentialError),
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match &self {
            Self::Hub(HubError::NotFound | HubError::Consumed) => StatusCode::NOT_FOUND,
            Self::Hub(HubError::Expired) => StatusCode::GONE,
            Self::Hub(HubError::RoleAlreadyJoined | HubError::PeerNotReady) => StatusCode::CONFLICT,
            Self::Hub(HubError::Capacity | HubError::QueueFull) => StatusCode::SERVICE_UNAVAILABLE,
            Self::Hub(HubError::RateLimited) => StatusCode::TOO_MANY_REQUESTS,
            Self::Hub(HubError::InvalidMessage | HubError::RandomUnavailable) => {
                StatusCode::BAD_REQUEST
            }
            Self::TurnDisabled | Self::Turn(_) | Self::Clock => StatusCode::SERVICE_UNAVAILABLE,
        };
        (
            status,
            Json(ApiErrorBody {
                error: self.to_string(),
            }),
        )
            .into_response()
    }
}

/// Builds the self-hosted signaling API. TLS is expected to be terminated by the deployment's
/// reverse proxy; production clients must connect to it over WSS/HTTPS.
pub fn router(hub: SignalHub, turn: Option<TurnCredentialIssuer>) -> Router {
    let state = WebState { hub, turn };
    Router::new()
        .route("/healthz", get(health))
        .route("/v1/invites", post(create_invite))
        .route("/v1/ice/ws", get(join_websocket))
        .route("/v1/ice/turn-credentials", get(turn_credentials))
        .with_state(state)
}

async fn health() -> Json<Health> {
    Json(Health { status: "ok" })
}

async fn create_invite(
    State(state): State<WebState>,
) -> Result<(StatusCode, Json<crate::Invite>), ApiError> {
    let invite = state.hub.create_invite().await?;
    Ok((StatusCode::CREATED, Json(invite)))
}

async fn turn_credentials(
    State(state): State<WebState>,
    headers: HeaderMap,
) -> Result<Json<crate::TurnCredentials>, ApiError> {
    let code = invite_from_bearer(&headers)?;
    if !state.hub.is_paired(&code).await {
        return Err(HubError::NotFound.into());
    }
    let turn = state.turn.ok_or(ApiError::TurnDisabled)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| ApiError::Clock)?
        .as_secs();
    Ok(Json(turn.issue(&code, now)?))
}

async fn join_websocket(
    State(state): State<WebState>,
    headers: HeaderMap,
    Query(query): Query<JoinQuery>,
    websocket: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let code = invite_from_bearer(&headers)?;
    let role = match query.role.as_str() {
        "host" => PeerRole::Host,
        "viewer" => PeerRole::Viewer,
        _ => return Err(HubError::InvalidMessage.into()),
    };
    Ok(websocket
        .max_message_size(MAX_SIGNAL_MESSAGE_BYTES)
        .max_frame_size(MAX_SIGNAL_MESSAGE_BYTES)
        .on_upgrade(move |socket| serve_socket(socket, state.hub, state.turn, code, role)))
}

fn invite_from_bearer(headers: &HeaderMap) -> Result<String, ApiError> {
    let authorization = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| !value.is_empty())
        .ok_or(HubError::NotFound)?;
    Ok(authorization.to_owned())
}

async fn serve_socket(
    socket: WebSocket,
    hub: SignalHub,
    turn: Option<TurnCredentialIssuer>,
    code: String,
    role: PeerRole,
) {
    let participant = match hub.join(&code, role).await {
        Ok(participant) => participant,
        Err(error) => {
            send_error(socket, error.to_string()).await;
            return;
        }
    };
    let (sender, mut incoming) = participant.into_parts();
    let (mut writer, mut reader) = socket.split();
    loop {
        tokio::select! {
            client_message = reader.next() => {
                let Some(Ok(message)) = client_message else { break };
                match message {
                    Message::Text(text) => {
                        if text.len() > MAX_SIGNAL_MESSAGE_BYTES {
                            break;
                        }
                        let signal = match serde_json::from_str::<SignalMessage>(text.as_str()) {
                            Ok(signal) if signal.is_client_negotiation() => signal,
                            _ => {
                                let error = SignalMessage::Error { reason: "只允许发送 SDP、ICE candidate 或结束消息".into() };
                                if let Ok(text) = serde_json::to_string(&error) {
                                    let _ = writer.send(Message::Text(text.into())).await;
                                }
                                break;
                            }
                        };
                        if sender.send(signal).await.is_err() {
                            break;
                        }
                    }
                    Message::Ping(payload) => {
                        if writer.send(Message::Pong(payload)).await.is_err() { break; }
                    }
                    Message::Close(_) => break,
                    Message::Binary(_) | Message::Pong(_) => break,
                }
            }
            peer_message = incoming.recv() => {
                let Some(message) = peer_message else { break };
                let message = match message {
                    SignalMessage::PeerReady { .. } => {
                        match turn_credentials_for_invite(turn.as_ref(), &code).await {
                            Ok(turn) => SignalMessage::PeerReady { turn },
                            Err(error) => {
                                let _ = writer.send(Message::Text(serde_json::to_string(&SignalMessage::Error { reason: error.to_string() }).unwrap().into())).await;
                                break;
                            }
                        }
                    }
                    message => message,
                };
                let Ok(text) = serde_json::to_string(&message) else { break };
                if writer.send(Message::Text(text.into())).await.is_err() { break; }
            }
        }
    }
    sender.close().await;
}

async fn turn_credentials_for_invite(
    issuer: Option<&TurnCredentialIssuer>,
    invite_code: &str,
) -> Result<Option<TurnCredentials>, ApiError> {
    let Some(issuer) = issuer else {
        return Ok(None);
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| ApiError::Clock)?
        .as_secs();
    Ok(Some(issuer.issue(invite_code, now)?))
}

async fn send_error(mut socket: WebSocket, reason: String) {
    if let Ok(text) = serde_json::to_string(&SignalMessage::Error { reason }) {
        let _ = socket.send(Message::Text(text.into())).await;
    }
    let _ = socket.send(Message::Close(None)).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::Message as ClientMessage;
    use tower::ServiceExt;

    #[tokio::test]
    async fn exposes_health_and_creates_an_invite() {
        let app = router(
            SignalHub::new(
                4,
                std::time::Duration::from_secs(120),
                std::time::Duration::from_secs(120),
                std::time::Duration::from_secs(600),
            ),
            None,
        );
        let health = app
            .clone()
            .oneshot(Request::get("/healthz").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(health.status(), StatusCode::OK);

        let response = app
            .oneshot(Request::post("/v1/invites").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let invite: crate::Invite = serde_json::from_slice(&body).unwrap();
        assert_eq!(invite.code.len(), 32);
        assert_eq!(invite.expires_in_seconds, 120);
    }

    #[tokio::test]
    async fn websocket_pairs_by_bearer_and_relays_only_negotiation() {
        let hub = SignalHub::new(
            4,
            std::time::Duration::from_secs(120),
            std::time::Duration::from_secs(120),
            std::time::Duration::from_secs(600),
        );
        let invite = hub.create_invite().await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let service = router(hub, None);
        let server = tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });

        let url = format!("ws://{address}/v1/ice/ws?role=host");
        let mut host_request = url.into_client_request().unwrap();
        host_request.headers_mut().insert(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {}", invite.code).parse().unwrap(),
        );
        let (mut host, _) = tokio_tungstenite::connect_async(host_request)
            .await
            .unwrap();

        let url = format!("ws://{address}/v1/ice/ws?role=viewer");
        let mut viewer_request = url.into_client_request().unwrap();
        viewer_request.headers_mut().insert(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {}", invite.code).parse().unwrap(),
        );
        let (mut viewer, _) = tokio_tungstenite::connect_async(viewer_request)
            .await
            .unwrap();

        for peer in [&mut host, &mut viewer] {
            let message = tokio::time::timeout(std::time::Duration::from_secs(2), peer.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            let ClientMessage::Text(text) = message else {
                panic!("expected JSON signal")
            };
            let signal: SignalMessage = serde_json::from_str(&text).unwrap();
            assert!(matches!(signal, SignalMessage::PeerReady { turn: None }));
        }

        let offer = SignalMessage::Offer {
            sdp: "v=0\r\n".into(),
        };
        host.send(ClientMessage::Text(
            serde_json::to_string(&offer).unwrap().into(),
        ))
        .await
        .unwrap();
        let message = tokio::time::timeout(std::time::Duration::from_secs(2), viewer.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let ClientMessage::Text(text) = message else {
            panic!("expected forwarded signal")
        };
        assert_eq!(serde_json::from_str::<SignalMessage>(&text).unwrap(), offer);

        host.send(ClientMessage::Text(r#"{"type":"peer_ready"}"#.into()))
            .await
            .unwrap();
        let message = tokio::time::timeout(std::time::Duration::from_secs(2), host.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let ClientMessage::Text(text) = message else {
            panic!("expected error signal")
        };
        assert!(matches!(
            serde_json::from_str::<SignalMessage>(&text).unwrap(),
            SignalMessage::Error { .. }
        ));

        drop(host);
        let message = tokio::time::timeout(std::time::Duration::from_secs(2), viewer.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let ClientMessage::Text(text) = message else {
            panic!("expected peer-left signal")
        };
        assert_eq!(
            serde_json::from_str::<SignalMessage>(&text).unwrap(),
            SignalMessage::PeerLeft
        );
        drop(viewer);
        server.abort();
    }

    #[tokio::test]
    async fn paired_websocket_receives_short_lived_turn_credentials() {
        let hub = SignalHub::new(
            4,
            std::time::Duration::from_secs(120),
            std::time::Duration::from_secs(120),
            std::time::Duration::from_secs(600),
        );
        let invite = hub.create_invite().await.unwrap();
        let turn = TurnCredentialIssuer::new(
            vec!["turns:turn.example.test:5349?transport=tcp".into()],
            vec![0xA5; 32],
            std::time::Duration::from_secs(600),
        )
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, router(hub, Some(turn)))
                .await
                .unwrap()
        });

        let url = format!("ws://{address}/v1/ice/ws?role=host");
        let mut request = url.into_client_request().unwrap();
        request.headers_mut().insert(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {}", invite.code).parse().unwrap(),
        );
        let (mut host, _) = tokio_tungstenite::connect_async(request).await.unwrap();

        let url = format!("ws://{address}/v1/ice/ws?role=viewer");
        let mut request = url.into_client_request().unwrap();
        request.headers_mut().insert(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {}", invite.code).parse().unwrap(),
        );
        let (mut viewer, _) = tokio_tungstenite::connect_async(request).await.unwrap();

        for socket in [&mut host, &mut viewer] {
            let message = tokio::time::timeout(std::time::Duration::from_secs(2), socket.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            let ClientMessage::Text(text) = message else {
                panic!("expected JSON signal")
            };
            let SignalMessage::PeerReady {
                turn: Some(credentials),
            } = serde_json::from_str(&text).unwrap()
            else {
                panic!("paired signaling peer must receive TURN credentials")
            };
            assert_eq!(
                credentials.urls,
                ["turns:turn.example.test:5349?transport=tcp"]
            );
            assert!(!credentials.username.contains(&invite.code));
            let (expiry, opaque_id) = credentials.username.split_once(':').unwrap();
            assert_eq!(expiry.parse::<u64>().unwrap(), credentials.expires_at_unix);
            assert_eq!(opaque_id.len(), 32);
            assert!(opaque_id.bytes().all(|byte| byte.is_ascii_hexdigit()));
            assert!(!credentials.credential.is_empty());
        }
        drop(host);
        drop(viewer);
        server.abort();
    }
}
