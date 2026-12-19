//! Shared desktop connector contract for ScreenBridge, Windows RDP, and Apple Screen Sharing.
//!
//! A connector owns its protocol handshake and credentials. The desktop viewer consumes only the
//! events and operations declared by its capability set; protocol selection never chooses a
//! ScreenBridge network path implicitly.

use crate::config::{ConnectionProtocol, ConnectionTarget, ProtocolCredentials};
use crate::signaling::NetworkPathPolicy;
use std::{fmt, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectorFeature {
    VideoFrames,
    MouseInput,
    KeyboardInput,
    Audio,
    Clipboard,
    Files,
    MultipleDisplays,
    Reconnect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectorNetworkPath {
    DirectEndpoint,
    ScreenBridgeIceDirect,
    ScreenBridgeTurnRelay,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectorCapabilities {
    pub video_frames: bool,
    pub mouse_input: bool,
    pub keyboard_input: bool,
    pub audio: bool,
    pub clipboard: bool,
    pub files: bool,
    pub multiple_displays: bool,
    pub reconnect: bool,
    pub network_paths: Vec<ConnectorNetworkPath>,
}

impl ConnectorCapabilities {
    pub fn supports(&self, feature: ConnectorFeature) -> bool {
        match feature {
            ConnectorFeature::VideoFrames => self.video_frames,
            ConnectorFeature::MouseInput => self.mouse_input,
            ConnectorFeature::KeyboardInput => self.keyboard_input,
            ConnectorFeature::Audio => self.audio,
            ConnectorFeature::Clipboard => self.clipboard,
            ConnectorFeature::Files => self.files,
            ConnectorFeature::MultipleDisplays => self.multiple_displays,
            ConnectorFeature::Reconnect => self.reconnect,
        }
    }

    pub fn require(
        &self,
        protocol: ConnectionProtocol,
        feature: ConnectorFeature,
    ) -> Result<(), ConnectorFailure> {
        if self.supports(feature) {
            Ok(())
        } else {
            Err(ConnectorFailure {
                protocol,
                message: format!("{protocol:?} connector does not support {feature:?}"),
                retryable: false,
            })
        }
    }

    pub fn require_network_path(
        &self,
        protocol: ConnectionProtocol,
        policy: NetworkPathPolicy,
    ) -> Result<ConnectorNetworkPath, ConnectorFailure> {
        let path = match policy {
            NetworkPathPolicy::PreferRelay => ConnectorNetworkPath::ScreenBridgeTurnRelay,
            NetworkPathPolicy::PreferDirect
                if self
                    .network_paths
                    .contains(&ConnectorNetworkPath::ScreenBridgeIceDirect) =>
            {
                ConnectorNetworkPath::ScreenBridgeIceDirect
            }
            NetworkPathPolicy::Auto
            | NetworkPathPolicy::PreferDirect
            | NetworkPathPolicy::LanOnly => ConnectorNetworkPath::DirectEndpoint,
        };
        if self.network_paths.contains(&path) {
            Ok(path)
        } else {
            Err(ConnectorFailure {
                protocol,
                message: format!(
                    "{protocol:?} connector does not support requested network path {policy:?}"
                ),
                retryable: false,
            })
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectorState {
    Connecting,
    Connected,
    Failed { reason: String },
    Disconnected,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectorStatus {
    protocol: ConnectionProtocol,
    state: ConnectorState,
}

impl ConnectorStatus {
    pub fn new(protocol: ConnectionProtocol) -> Self {
        Self {
            protocol,
            state: ConnectorState::Disconnected,
        }
    }

    pub fn protocol(&self) -> ConnectionProtocol {
        self.protocol
    }

    pub fn state(&self) -> &ConnectorState {
        &self.state
    }

    pub fn transition(&mut self, next: ConnectorState) -> Result<(), ConnectorFailure> {
        if self.state == next {
            return Ok(());
        }
        let allowed = matches!(
            (&self.state, &next),
            (ConnectorState::Connecting, ConnectorState::Connected)
                | (ConnectorState::Connecting, ConnectorState::Failed { .. })
                | (ConnectorState::Connecting, ConnectorState::Disconnected)
                | (ConnectorState::Connected, ConnectorState::Connecting)
                | (ConnectorState::Connected, ConnectorState::Failed { .. })
                | (ConnectorState::Connected, ConnectorState::Disconnected)
                | (ConnectorState::Failed { .. }, ConnectorState::Connecting)
                | (ConnectorState::Failed { .. }, ConnectorState::Disconnected)
                | (ConnectorState::Disconnected, ConnectorState::Connecting)
        );
        if !allowed {
            return Err(ConnectorFailure {
                protocol: self.protocol,
                message: format!(
                    "invalid connector state transition: {:?} -> {next:?}",
                    self.state
                ),
                retryable: false,
            });
        }
        self.state = next;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectorFailure {
    pub protocol: ConnectionProtocol,
    pub message: String,
    pub retryable: bool,
}

impl fmt::Display for ConnectorFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.protocol, self.message)
    }
}

impl std::error::Error for ConnectorFailure {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectorDisplay {
    pub id: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectorPixelFormat {
    /// Byte order R, G, B, A; alpha is opaque for desktop framebuffers.
    Rgba8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectorFrame {
    pub display_id: u32,
    pub width: u32,
    pub height: u32,
    pub format: ConnectorPixelFormat,
    pub stride_bytes: u32,
    /// Zero means the connector has no comparable source capture timestamp.
    pub captured_at_micros: u64,
    pub keyframe: bool,
    pub bytes: Arc<[u8]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectorInput {
    PointerMove {
        x: u32,
        y: u32,
    },
    PointerButton {
        button: u8,
        pressed: bool,
    },
    PointerWheel {
        /// Wheel delta in units of 120 per detent; positive means right/up.
        horizontal: i32,
        vertical: i32,
    },
    /// PC Set-1 scancode: low byte key, optional E0/E1 prefix in the high byte.
    Key {
        code: u32,
        pressed: bool,
    },
}

impl ConnectorInput {
    pub fn required_feature(&self) -> ConnectorFeature {
        match self {
            Self::PointerMove { .. } | Self::PointerButton { .. } | Self::PointerWheel { .. } => {
                ConnectorFeature::MouseInput
            }
            Self::Key { .. } => ConnectorFeature::KeyboardInput,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectorEvent {
    State(ConnectorState),
    Frame(ConnectorFrame),
    Displays(Vec<ConnectorDisplay>),
}

/// Protocol-specific connection engine consumed by the shared desktop viewer.
pub trait DesktopConnector: Send {
    fn protocol(&self) -> ConnectionProtocol;
    fn capabilities(&self) -> ConnectorCapabilities;
    fn status(&self) -> &ConnectorStatus;
    /// Compatibility viewer entry stays fail-closed until the protocol's real endpoint,
    /// security, and native viewer acceptance gates are reviewed. Local adapter tests are not approval.
    fn ensure_product_acceptance(&self) -> Result<(), ConnectorFailure> {
        Err(ConnectorFailure {
            protocol: self.protocol(),
            message: format!("{:?} 连接器尚未通过产品验收，入口保持关闭。", self.protocol()),
            retryable: false,
        })
    }
    fn connect(
        &mut self,
        target: &ConnectionTarget,
        credentials: &ProtocolCredentials,
    ) -> Result<(), ConnectorFailure>;
    /// Polls without blocking; `None` means no event is currently available. Implementations
    /// must return promptly so the native viewer can cancel and release held input.
    fn next_event(&mut self) -> Result<Option<ConnectorEvent>, ConnectorFailure>;
    fn send_input(&mut self, input: ConnectorInput) -> Result<(), ConnectorFailure>;
    fn displays(&self) -> &[ConnectorDisplay];
    fn reconnect(&mut self) -> Result<(), ConnectorFailure>;
    fn disconnect(&mut self);

    fn require_feature(&self, feature: ConnectorFeature) -> Result<(), ConnectorFailure> {
        self.capabilities().require(self.protocol(), feature)
    }

    fn validate_target(&self, target: &ConnectionTarget) -> Result<(), ConnectorFailure> {
        target.validate().map_err(|message| ConnectorFailure {
            protocol: self.protocol(),
            message: message.to_owned(),
            retryable: false,
        })?;
        if target.protocol == self.protocol() {
            Ok(())
        } else {
            Err(ConnectorFailure {
                protocol: self.protocol(),
                message: format!(
                    "target protocol {:?} does not match connector",
                    target.protocol
                ),
                retryable: false,
            })
        }
    }

    fn validate_input(&self, input: &ConnectorInput) -> Result<(), ConnectorFailure> {
        self.require_feature(input.required_feature())
    }

    fn validate_network_path(
        &self,
        policy: NetworkPathPolicy,
    ) -> Result<ConnectorNetworkPath, ConnectorFailure> {
        self.capabilities()
            .require_network_path(self.protocol(), policy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeConnector {
        status: ConnectorStatus,
        capabilities: ConnectorCapabilities,
        displays: Vec<ConnectorDisplay>,
        failure: Option<ConnectorFailure>,
    }

    impl FakeConnector {
        fn connect_fake(&mut self, fail: Option<&str>) -> Result<(), ConnectorFailure> {
            self.status.transition(ConnectorState::Connecting)?;
            if let Some(reason) = fail {
                let error = ConnectorFailure {
                    protocol: self.status.protocol(),
                    message: reason.into(),
                    retryable: true,
                };
                self.status.transition(ConnectorState::Failed {
                    reason: error.message.clone(),
                })?;
                self.failure = Some(error.clone());
                return Err(error);
            }
            self.status.transition(ConnectorState::Connected)
        }
    }

    impl DesktopConnector for FakeConnector {
        fn protocol(&self) -> ConnectionProtocol {
            self.status.protocol()
        }

        fn capabilities(&self) -> ConnectorCapabilities {
            self.capabilities.clone()
        }

        fn status(&self) -> &ConnectorStatus {
            &self.status
        }

        fn connect(
            &mut self,
            target: &ConnectionTarget,
            _credentials: &ProtocolCredentials,
        ) -> Result<(), ConnectorFailure> {
            self.validate_target(target)?;
            self.connect_fake(None)
        }

        fn next_event(&mut self) -> Result<Option<ConnectorEvent>, ConnectorFailure> {
            Ok(None)
        }

        fn send_input(&mut self, input: ConnectorInput) -> Result<(), ConnectorFailure> {
            self.validate_input(&input)
        }

        fn displays(&self) -> &[ConnectorDisplay] {
            &self.displays
        }

        fn reconnect(&mut self) -> Result<(), ConnectorFailure> {
            self.require_feature(ConnectorFeature::Reconnect)?;
            self.connect_fake(None)
        }

        fn disconnect(&mut self) {
            let _ = self.status.transition(ConnectorState::Disconnected);
        }
    }

    #[test]
    fn capabilities_gate_each_input_type_without_claiming_unavailable_features() {
        let capabilities = ConnectorCapabilities {
            video_frames: true,
            mouse_input: true,
            keyboard_input: false,
            network_paths: vec![ConnectorNetworkPath::DirectEndpoint],
            ..ConnectorCapabilities::default()
        };
        assert!(capabilities
            .require(
                ConnectionProtocol::WindowsRdp,
                ConnectorFeature::VideoFrames
            )
            .is_ok());
        assert!(capabilities
            .require(ConnectionProtocol::WindowsRdp, ConnectorFeature::MouseInput)
            .is_ok());
        let error = capabilities
            .require(
                ConnectionProtocol::WindowsRdp,
                ConnectorFeature::KeyboardInput,
            )
            .unwrap_err();
        assert_eq!(error.protocol, ConnectionProtocol::WindowsRdp);
        assert!(error.message.contains("KeyboardInput"));
        assert!(!error.retryable);

        let mut fake = FakeConnector {
            status: ConnectorStatus::new(ConnectionProtocol::WindowsRdp),
            capabilities,
            displays: Vec::new(),
            failure: None,
        };
        assert!(fake
            .send_input(ConnectorInput::PointerMove { x: 1, y: 1 })
            .is_ok());
        assert!(fake
            .send_input(ConnectorInput::Key {
                code: 0x1e,
                pressed: true
            })
            .is_err());
        let wrong_target = ConnectionTarget {
            protocol: ConnectionProtocol::AppleScreenSharing,
            endpoint: "mac.example.test".into(),
            port: None,
            display_id: 0,
        };
        assert!(fake.validate_target(&wrong_target).is_err());
        assert_eq!(
            fake.validate_network_path(NetworkPathPolicy::Auto),
            Ok(ConnectorNetworkPath::DirectEndpoint)
        );
        assert_eq!(
            fake.validate_network_path(NetworkPathPolicy::PreferDirect),
            Ok(ConnectorNetworkPath::DirectEndpoint)
        );
        assert_eq!(
            fake.validate_network_path(NetworkPathPolicy::LanOnly),
            Ok(ConnectorNetworkPath::DirectEndpoint)
        );
        let relay_error = fake
            .validate_network_path(NetworkPathPolicy::PreferRelay)
            .unwrap_err();
        assert_eq!(relay_error.protocol, ConnectionProtocol::WindowsRdp);
        assert!(relay_error.message.contains("PreferRelay"));
    }

    #[test]
    fn compatibility_connectors_reject_screenbridge_relay_without_protocol_fallback() {
        for protocol in [
            ConnectionProtocol::WindowsRdp,
            ConnectionProtocol::AppleScreenSharing,
        ] {
            let fake = FakeConnector {
                status: ConnectorStatus::new(protocol),
                capabilities: ConnectorCapabilities {
                    network_paths: vec![ConnectorNetworkPath::DirectEndpoint],
                    ..ConnectorCapabilities::default()
                },
                displays: Vec::new(),
                failure: None,
            };

            assert_eq!(
                fake.validate_network_path(NetworkPathPolicy::Auto),
                Ok(ConnectorNetworkPath::DirectEndpoint)
            );
            let error = fake
                .validate_network_path(NetworkPathPolicy::PreferRelay)
                .unwrap_err();
            assert_eq!(error.protocol, protocol);
            assert!(error.message.contains("PreferRelay"));
            assert_eq!(fake.protocol(), protocol);
            assert_eq!(fake.status().state(), &ConnectorState::Disconnected);
        }
    }

    #[test]
    fn connector_rejects_invalid_endpoint_before_any_connection_attempt() {
        let mut fake = FakeConnector {
            status: ConnectorStatus::new(ConnectionProtocol::WindowsRdp),
            capabilities: ConnectorCapabilities::default(),
            displays: Vec::new(),
            failure: None,
        };
        for (endpoint, port, expected) in [
            ("", Some(3389), "连接地址不能为空"),
            (
                "rdp://user:secret@host",
                Some(3389),
                "请输入主机名或 IP；地址不能包含 URL、凭据或路径",
            ),
            ("host.example.test", Some(0), "连接端口必须大于 0"),
        ] {
            let target = ConnectionTarget {
                protocol: ConnectionProtocol::WindowsRdp,
                endpoint: endpoint.into(),
                port,
                display_id: 0,
            };
            let error = fake
                .connect(&target, &ProtocolCredentials::new(None, "not-sent".into()))
                .unwrap_err();
            assert_eq!(error.message, expected);
            assert!(!error.retryable);
            assert!(matches!(fake.status.state, ConnectorState::Disconnected));
        }
    }

    #[test]
    fn status_transitions_preserve_failure_reason_and_allow_explicit_retry() {
        let mut fake = FakeConnector {
            status: ConnectorStatus::new(ConnectionProtocol::AppleScreenSharing),
            capabilities: ConnectorCapabilities::default(),
            displays: Vec::new(),
            failure: None,
        };
        let failure = fake
            .connect_fake(Some("secure RFB mode unavailable"))
            .unwrap_err();
        assert_eq!(failure.message, "secure RFB mode unavailable");
        assert_eq!(
            fake.status.state(),
            &ConnectorState::Failed {
                reason: failure.message.clone()
            }
        );
        assert_eq!(fake.failure, Some(failure));

        fake.connect_fake(None).unwrap();
        assert_eq!(fake.status.state(), &ConnectorState::Connected);
        fake.status
            .transition(ConnectorState::Disconnected)
            .unwrap();
        assert_eq!(fake.status.state(), &ConnectorState::Disconnected);
        assert!(fake.status.transition(ConnectorState::Connected).is_err());
    }

    #[test]
    fn input_events_map_to_their_independent_capabilities() {
        assert_eq!(
            ConnectorInput::PointerMove { x: 1, y: 2 }.required_feature(),
            ConnectorFeature::MouseInput
        );
        assert_eq!(
            ConnectorInput::PointerWheel {
                horizontal: 0,
                vertical: 1
            }
            .required_feature(),
            ConnectorFeature::MouseInput
        );
        assert_eq!(
            ConnectorInput::Key {
                code: 0x1e,
                pressed: true
            }
            .required_feature(),
            ConnectorFeature::KeyboardInput
        );
    }
}
