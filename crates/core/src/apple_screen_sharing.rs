//! Candidate plan for handing an Apple Screen Sharing destination to macOS's system viewer.
//!
//! This module has no process, networking, credential, or URL-handler invocation code. Product
//! launch remains disabled until the real endpoint/security and system-viewer lifecycle gates
//! are verified. A successful OS handoff would not prove authentication, encryption, or frames.

use crate::config::{ConnectionProtocol, ConnectionTarget};
use crate::signaling::NetworkPathPolicy;
use std::fmt;

pub const SYSTEM_VIEWER_BUNDLE_ID: &str = "com.apple.ScreenSharing";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppleViewerPlatform {
    MacOS,
    Unsupported,
}

impl AppleViewerPlatform {
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOS
        } else {
            Self::Unsupported
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppleSystemViewerError {
    WrongProtocol,
    UnsupportedPlatform,
    InvalidTarget,
    UnsupportedNetworkPath,
    EndpointSecurityValidationPending,
    InvalidLaunchTransition,
}

impl fmt::Display for AppleSystemViewerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::WrongProtocol => "当前目标不是 Apple Screen Sharing；不会改用其他协议。",
            Self::UnsupportedPlatform => "系统托管的 Apple Screen Sharing viewer 仅适用于 macOS。",
            Self::InvalidTarget => {
                "Apple 目标必须是主机名或 IP 和有效端口，不能包含 URL、账户、密码或路径。"
            }
            Self::UnsupportedNetworkPath => {
                "Apple 目标未参与 ScreenBridge 信令，不能使用 ScreenBridge ICE/TURN 中继。"
            }
            Self::EndpointSecurityValidationPending => {
                "Apple 系统托管路径尚未完成真实服务端安全与生命周期验收，产品入口保持关闭。"
            }
            Self::InvalidLaunchTransition => "系统 viewer 启动状态转换无效。",
        })
    }
}

impl std::error::Error for AppleSystemViewerError {}

/// Non-executable preparation only. Deliberately neither Debug nor serializable: a destination
/// must not silently enter diagnostics, while credentials are not accepted by this API at all.
pub struct AppleSystemViewerPlan {
    candidate_url: String,
}

impl AppleSystemViewerPlan {
    pub fn candidate(
        target: &ConnectionTarget,
        policy: NetworkPathPolicy,
        platform: AppleViewerPlatform,
    ) -> Result<Self, AppleSystemViewerError> {
        if target.protocol != ConnectionProtocol::AppleScreenSharing {
            return Err(AppleSystemViewerError::WrongProtocol);
        }
        if platform != AppleViewerPlatform::MacOS {
            return Err(AppleSystemViewerError::UnsupportedPlatform);
        }
        if policy == NetworkPathPolicy::PreferRelay {
            return Err(AppleSystemViewerError::UnsupportedNetworkPath);
        }
        target
            .validate()
            .map_err(|_| AppleSystemViewerError::InvalidTarget)?;

        // The shared target validator accepts only ASCII DNS names and bare IP addresses.
        // Therefore no untrusted URL components or percent-encoded userinfo are interpolated.
        let host = if target.endpoint.contains(':') {
            format!("[{}]", target.endpoint)
        } else {
            target.endpoint.clone()
        };
        Ok(Self {
            candidate_url: format!("vnc://{host}:{}", target.effective_port()),
        })
    }

    /// For review/tests only; callers must not execute it while the product gate is pending.
    pub fn candidate_url(&self) -> &str {
        &self.candidate_url
    }

    /// URL for an explicit, user-triggered handoff to the macOS system viewer.
    /// This does not satisfy the embedded connector's security gate, start a ScreenBridge
    /// session, or prove what RFB security mode the external application negotiates.
    pub fn explicit_system_handoff_url(&self) -> &str {
        &self.candidate_url
    }

    pub fn require_product_launch_acceptance(&self) -> Result<(), AppleSystemViewerError> {
        // A generated URL, a TCP probe, or a system process start cannot satisfy this gate.
        Err(AppleSystemViewerError::EndpointSecurityValidationPending)
    }
}

/// External app progress is intentionally separate from ConnectorState and has no Connected
/// variant. LaunchServices accepting an open request does not report an RFB session outcome.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppleExternalLaunchState {
    #[default]
    NotRequested,
    Requested,
    HandedToSystem,
    LaunchFailed,
}

impl AppleExternalLaunchState {
    pub fn transition(self, next: Self) -> Result<Self, AppleSystemViewerError> {
        if self == next
            || matches!(
                (self, next),
                (Self::NotRequested, Self::Requested)
                    | (Self::Requested, Self::HandedToSystem | Self::LaunchFailed)
                    | (Self::HandedToSystem | Self::LaunchFailed, Self::Requested)
                    | (
                        Self::HandedToSystem | Self::LaunchFailed,
                        Self::NotRequested
                    )
            )
        {
            Ok(next)
        } else {
            Err(AppleSystemViewerError::InvalidLaunchTransition)
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::NotRequested => "尚未请求系统 viewer",
            Self::Requested => "正在请求系统 viewer",
            Self::HandedToSystem => {
                "已交给 macOS 系统 viewer；连接与安全状态未由 ScreenBridge 验证"
            }
            Self::LaunchFailed => "未能打开 macOS 系统 viewer；未建立 ScreenBridge 会话",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(endpoint: &str, port: Option<u16>) -> ConnectionTarget {
        ConnectionTarget {
            protocol: ConnectionProtocol::AppleScreenSharing,
            endpoint: endpoint.into(),
            port,
            display_id: 0,
        }
    }

    #[test]
    fn candidate_contains_only_validated_host_and_explicit_port() {
        for (endpoint, port, expected) in [
            ("mac.example.test", None, "vnc://mac.example.test:5900"),
            ("192.0.2.9", Some(5902), "vnc://192.0.2.9:5902"),
            ("2001:db8::9", None, "vnc://[2001:db8::9]:5900"),
        ] {
            let plan = AppleSystemViewerPlan::candidate(
                &target(endpoint, port),
                NetworkPathPolicy::Auto,
                AppleViewerPlatform::MacOS,
            )
            .unwrap();
            assert_eq!(plan.candidate_url(), expected);
            assert_eq!(plan.explicit_system_handoff_url(), expected);
            assert_eq!(SYSTEM_VIEWER_BUNDLE_ID, "com.apple.ScreenSharing");
            assert_eq!(
                plan.require_product_launch_acceptance(),
                Err(AppleSystemViewerError::EndpointSecurityValidationPending)
            );
        }
    }

    #[test]
    fn credentials_paths_and_uri_injection_are_never_embedded_in_a_plan() {
        for endpoint in [
            "vnc://alice:secret@mac:5900",
            "alice@mac",
            "mac/path",
            "mac?token=secret",
            "mac#secret",
            "mac%40alice",
            "mac\n",
            "[::1]",
            "mac:5900",
            "a:b:c",
        ] {
            let error = AppleSystemViewerPlan::candidate(
                &target(endpoint, None),
                NetworkPathPolicy::Auto,
                AppleViewerPlatform::MacOS,
            )
            .err()
            .unwrap();
            assert_eq!(error, AppleSystemViewerError::InvalidTarget);
            assert!(!error.to_string().contains("alice"));
            assert!(!error.to_string().contains("secret"));
        }
        assert!(AppleSystemViewerPlan::candidate(
            &target("mac", Some(0)),
            NetworkPathPolicy::Auto,
            AppleViewerPlatform::MacOS
        )
        .is_err());
    }

    #[test]
    fn protocol_platform_and_relay_are_rejected_without_fallback() {
        let mut destination = target("mac.example.test", None);
        assert_eq!(
            AppleSystemViewerPlan::candidate(
                &destination,
                NetworkPathPolicy::Auto,
                AppleViewerPlatform::Unsupported
            )
            .err(),
            Some(AppleSystemViewerError::UnsupportedPlatform)
        );
        assert_eq!(
            AppleSystemViewerPlan::candidate(
                &destination,
                NetworkPathPolicy::PreferRelay,
                AppleViewerPlatform::MacOS
            )
            .err(),
            Some(AppleSystemViewerError::UnsupportedNetworkPath)
        );
        for policy in [
            NetworkPathPolicy::Auto,
            NetworkPathPolicy::PreferDirect,
            NetworkPathPolicy::LanOnly,
        ] {
            assert!(AppleSystemViewerPlan::candidate(
                &destination,
                policy,
                AppleViewerPlatform::MacOS
            )
            .is_ok());
        }
        destination.protocol = ConnectionProtocol::WindowsRdp;
        assert_eq!(
            AppleSystemViewerPlan::candidate(
                &destination,
                NetworkPathPolicy::Auto,
                AppleViewerPlatform::MacOS
            )
            .err(),
            Some(AppleSystemViewerError::WrongProtocol)
        );
        assert_eq!(destination.protocol, ConnectionProtocol::WindowsRdp);
    }

    #[test]
    fn os_handoff_is_distinct_from_an_authenticated_connected_session() {
        let state = AppleExternalLaunchState::NotRequested
            .transition(AppleExternalLaunchState::Requested)
            .unwrap()
            .transition(AppleExternalLaunchState::HandedToSystem)
            .unwrap();
        assert!(state.label().contains("未由 ScreenBridge 验证"));
        assert!(AppleExternalLaunchState::NotRequested
            .transition(AppleExternalLaunchState::HandedToSystem)
            .is_err());
        assert_eq!(
            AppleExternalLaunchState::Requested
                .transition(AppleExternalLaunchState::LaunchFailed)
                .unwrap(),
            AppleExternalLaunchState::LaunchFailed
        );
        assert!(AppleExternalLaunchState::LaunchFailed
            .transition(AppleExternalLaunchState::Requested)
            .is_ok());
    }
}
