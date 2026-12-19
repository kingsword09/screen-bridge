//! Structured, redacted RDP diagnostics for user-facing surfaces.
//!
//! Classify typed failures at the stage where they occur. Never infer the Windows edition,
//! firewall configuration, or an incorrect password from a generic transport/protocol failure.

use ironrdp_connector::{sspi, ConnectorError, ConnectorErrorKind};
use ironrdp_pdu::nego::FailureCode;
use ironrdp_session::GracefulDisconnectReason;
use ironrdp_tls::CertificateValidationCallback;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::{fmt, io};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RdpFailureKind {
    UnsupportedHostEdition,
    ConnectionRefused,
    ConnectionTimedOut,
    HandshakeTimedOut,
    NetworkUnavailable,
    CredentialsRejected,
    AccessDenied,
    CertificateRejected,
    TlsHandshakeFailed,
    NlaUnsupported,
    SecurityNegotiationFailed,
    SessionDisconnected,
    UserDisconnected,
    RedirectionUnsupported,
    ProtocolError,
    InputUnsupported,
    InputBackpressure,
    FrameSizeUnsupported,
    Unknown,
}

/// A known edition comes from operator/device inventory, never from a timeout or refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowsHostEdition {
    Home,
    Pro,
    Enterprise,
    Server,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RdpFailureStage {
    TcpConnect,
    SecurityNegotiation,
    CredSspAuthentication,
    ActiveSession,
}

/// All text is static and safe to display. Raw errors and server-provided text are excluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RdpDiagnostic {
    pub code: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
    pub suggestion: &'static str,
    pub retryable: bool,
}

/// Context attached to an anyhow error while preserving its source for deliberate developer use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RdpFailure {
    pub kind: RdpFailureKind,
}

impl RdpFailure {
    pub const fn new(kind: RdpFailureKind) -> Self {
        Self { kind }
    }

    pub fn known_host_edition(edition: WindowsHostEdition) -> Option<Self> {
        (edition == WindowsHostEdition::Home)
            .then_some(Self::new(RdpFailureKind::UnsupportedHostEdition))
    }

    pub fn from_io(stage: RdpFailureStage, error: &io::Error) -> Self {
        use io::ErrorKind;
        let kind = match (stage, error.kind()) {
            (RdpFailureStage::TcpConnect, ErrorKind::ConnectionRefused) => {
                RdpFailureKind::ConnectionRefused
            }
            (RdpFailureStage::TcpConnect, ErrorKind::TimedOut) => {
                RdpFailureKind::ConnectionTimedOut
            }
            (RdpFailureStage::TcpConnect, _) => RdpFailureKind::NetworkUnavailable,
            (RdpFailureStage::ActiveSession, _) => RdpFailureKind::SessionDisconnected,
            _ => RdpFailureKind::SecurityNegotiationFailed,
        };
        Self::new(kind)
    }

    pub fn from_connector(stage: RdpFailureStage, error: &ConnectorError) -> Self {
        let kind = match error.kind() {
            ConnectorErrorKind::AccessDenied => RdpFailureKind::AccessDenied,
            ConnectorErrorKind::Credssp(error) => match error.error_type {
                sspi::ErrorKind::LogonDenied
                | sspi::ErrorKind::UnknownCredentials
                | sspi::ErrorKind::NoCredentials
                | sspi::ErrorKind::IncompleteCredentials => RdpFailureKind::CredentialsRejected,
                sspi::ErrorKind::UnsupportedFunction
                | sspi::ErrorKind::OperationNotSupported
                | sspi::ErrorKind::SecurityPackageNotFound => RdpFailureKind::NlaUnsupported,
                _ => RdpFailureKind::SecurityNegotiationFailed,
            },
            ConnectorErrorKind::Negotiation(failure)
                if failure.code() == FailureCode::SSL_NOT_ALLOWED_BY_SERVER =>
            {
                RdpFailureKind::NlaUnsupported
            }
            // Other negotiation failure codes do not establish that the host lacks NLA.
            ConnectorErrorKind::Negotiation(_) => RdpFailureKind::SecurityNegotiationFailed,
            _ if stage == RdpFailureStage::ActiveSession => RdpFailureKind::SessionDisconnected,
            _ => RdpFailureKind::SecurityNegotiationFailed,
        };
        Self::new(kind)
    }

    /// Only the strict certificate callback can confirm an explicit trust-policy rejection.
    pub fn tls_failure(certificate_rejected: bool) -> Self {
        Self::new(if certificate_rejected {
            RdpFailureKind::CertificateRejected
        } else {
            RdpFailureKind::TlsHandshakeFailed
        })
    }

    pub fn from_disconnect(reason: &GracefulDisconnectReason) -> Self {
        Self::new(match reason {
            GracefulDisconnectReason::UserInitiated => RdpFailureKind::UserDisconnected,
            GracefulDisconnectReason::ServerInitiated | GracefulDisconnectReason::Other(_) => {
                RdpFailureKind::SessionDisconnected
            }
        })
    }

    pub fn diagnostic(self) -> RdpDiagnostic {
        use RdpFailureKind::*;
        let (code, title, detail, suggestion, retryable) = match self.kind {
            UnsupportedHostEdition => (
                "rdp_host_edition_unsupported",
                "Windows Home 不能作为 RDP 被控端",
                "已确认的 Windows Home 版本不提供入站远程桌面主机能力。",
                "请在目标电脑核对系统版本；使用支持入站远程桌面的 Windows Pro、Enterprise 或 Server，并启用 Remote Desktop。",
                false,
            ),
            ConnectionRefused => (
                "rdp_connection_refused",
                "RDP 端口拒绝了连接",
                "尚未建立 RDP 连接；可能是服务未启用、端口不对或网络设备拒绝访问，当前证据不能确定具体原因。",
                "在目标电脑检查 Remote Desktop、监听端口和允许访问的防火墙规则，再检查当前网络或已获准 VPN 是否能到达目标。",
                true,
            ),
            ConnectionTimedOut => (
                "rdp_connection_timed_out",
                "RDP 连接超时",
                "未在连接时限内收到响应；不能仅据超时认定是 Windows Home、RDP 未开启或防火墙阻断。",
                "确认目标已开机、地址和端口正确，核对路由/VPN、Remote Desktop 设置及主机或网络防火墙；请管理员在目标端检查日志。",
                true,
            ),
            NetworkUnavailable => (
                "rdp_network_unavailable",
                "当前网络无法建立 RDP 连接",
                "地址解析、路由、系统网络权限或 TCP 连接失败；当前没有足够证据确定服务端设置。",
                "检查主机名或 IP、端口、当前路由和获准 VPN；RDP 目标没有参与 ScreenBridge signaling，不能使用当前 ScreenBridge ICE/TURN 中继。",
                true,
            ),
            HandshakeTimedOut => (
                "rdp_handshake_timed_out",
                "RDP 安全握手超时",
                "连接未在完整握手时限内完成；当前不能据此判断证书、凭据或服务端安全模式是否有误。",
                "检查目标网络和 RDP/CredSSP/TLS 服务状态后重试；连接已终止，不降低安全要求或自动切换目标。",
                true,
            ),
            CredentialsRejected => (
                "rdp_credentials_rejected",
                "RDP 登录凭据被拒绝",
                "CredSSP 返回明确的凭据拒绝或凭据缺失状态；账户策略也可能阻止登录，不能只认定是密码输错。",
                "在目标端核对用户名、DOMAIN\\user 格式、密码和账户状态，并确认该账户被允许远程桌面登录。不要将 RDP 账户密码填写为 ScreenBridge 主机密码。",
                true,
            ),
            AccessDenied => (
                "rdp_access_denied",
                "RDP 服务器拒绝登录",
                "服务器返回访问被拒绝；这可能涉及登录权限、账户策略或凭据，不能单凭该状态区分。",
                "请目标管理员核对账户的远程登录权限、锁定/过期状态和 NLA 策略，再重新输入凭据。",
                true,
            ),
            CertificateRejected => (
                "rdp_certificate_rejected",
                "RDP 服务器身份未获信任",
                "严格 TLS 证书校验未通过，且本次 endpoint 专属证书确认没有接受该证书；连接已停止。",
                "请管理员修复证书链、主机名或有效期；确需自签名证书时，通过独立可信渠道核对该目标的 SHA-256 指纹后逐次确认，不能关闭证书校验。",
                false,
            ),
            TlsHandshakeFailed => (
                "rdp_tls_handshake_failed",
                "RDP 安全连接未能建立",
                "TLS 握手或证书解析失败；没有证据可将其直接归因为证书不受信任或凭据错误。",
                "核对目标地址、TLS 配置、证书和服务端日志；保留严格证书校验，不改用 legacy TLS-only 或 Standard RDP security。",
                true,
            ),
            NlaUnsupported => (
                "rdp_nla_unsupported",
                "RDP 安全认证模式不受支持",
                "本次安全协商未能提供此连接器要求的 CredSSP/NLA 能力；未启动远程桌面。",
                "请目标管理员启用或修复 CredSSP/NLA 及受支持的 TLS 配置；连接器不会降级为 TLS-only、Standard RDP 或其他协议。",
                false,
            ),
            SecurityNegotiationFailed => (
                "rdp_security_negotiation_failed",
                "RDP 安全协商失败",
                "RDP/CredSSP 协商没有完成；当前类型信息不足以判定密码错误或服务端不支持 NLA。",
                "核对账户域、目标身份、系统时间和 CredSSP/NLA 配置，并由管理员检查服务端日志；保持现有安全要求后重试。",
                true,
            ),
            SessionDisconnected => (
                "rdp_session_disconnected",
                "RDP 会话已断开",
                "连接已结束或传输中断；服务器附带的任意文本不会直接显示为可信故障诊断。",
                "检查目标会话状态及网络后重新发起连接；如反复断开，请管理员查看 RDP 会话日志。不会自动改用 ScreenBridge 或其他协议。",
                true,
            ),
            UserDisconnected => (
                "rdp_user_disconnected",
                "RDP 会话已结束",
                "会话通过用户发起的断开路径结束。",
                "需要继续时请重新连接原 RDP 目标。",
                true,
            ),
            RedirectionUnsupported => (
                "rdp_redirection_unsupported",
                "RDP 服务器要求重定向",
                "此连接器尚未验收服务器重定向；未自动连接到新的目标。",
                "请管理员提供明确、直接可达且身份可验证的 RDP endpoint；新目标须单独核对证书和授权。",
                false,
            ),
            ProtocolError | Unknown => (
                "rdp_connection_failed",
                "RDP 连接未完成",
                "连接器遇到未分类的配置或协议错误，当前不能据此判断远端系统版本、凭据或网络原因。",
                "核对连接配置，保留脱敏的失败阶段交给管理员排查；不降低 TLS/NLA 要求，也不切换协议重试。",
                true,
            ),
            InputUnsupported => (
                "rdp_input_unsupported",
                "RDP 输入方式未协商成功",
                "服务端没有提供当前连接器支持的键鼠输入通道。",
                "请管理员检查服务端能力；不发送未协商的输入，也不改用其他协议。",
                false,
            ),
            InputBackpressure => (
                "rdp_input_backpressure",
                "RDP 输入处理未能及时跟上",
                "输入队列达到有界上限；为避免遗漏按键释放，连接已结束。",
                "检查服务端和网络负载后重新连接；不会静默丢弃按键或无限积压输入。",
                true,
            ),
            FrameSizeUnsupported => (
                "rdp_frame_size_unsupported",
                "RDP 桌面尺寸超出限制",
                "请求或服务端协商的桌面尺寸无效，或单帧 RGBA 数据超过 64 MiB；已在分配画面前拒绝。",
                "请降低请求或服务端桌面尺寸后重新连接；不会按异常尺寸继续分配内存。",
                false,
            ),
        };
        RdpDiagnostic {
            code,
            title,
            detail,
            suggestion,
            retryable,
        }
    }
}

impl fmt::Display for RdpFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let diagnostic = self.diagnostic();
        write!(formatter, "{}：{}", diagnostic.title, diagnostic.detail)
    }
}

impl std::error::Error for RdpFailure {}

/// Resolve typed context without rendering the source chain (which may contain identities).
pub fn user_diagnostic(error: &anyhow::Error) -> RdpDiagnostic {
    error
        .downcast_ref::<RdpFailure>()
        .copied()
        .unwrap_or_else(|| RdpFailure::new(RdpFailureKind::Unknown))
        .diagnostic()
}

/// The TLS error type alone does not distinguish transport failure from a declined trust
/// decision. Observe the existing strict-validation callback without changing its decision.
pub(crate) fn track_certificate_rejection(
    decision: CertificateValidationCallback,
) -> (CertificateValidationCallback, Arc<AtomicBool>) {
    let rejected = Arc::new(AtomicBool::new(false));
    let observed = rejected.clone();
    let callback = Arc::new(move |certificate: &[u8], endpoint: &str, reason: &str| {
        let accepted = decision(certificate, endpoint, reason);
        if !accepted {
            observed.store(true, Ordering::Relaxed);
        }
        accepted
    });
    (callback, rejected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observes_certificate_decline_without_overriding_policy() {
        let (accept, accepted) = track_certificate_rejection(Arc::new(|_, _, _| true));
        assert!(accept(b"certificate", "private-endpoint", "private-reason"));
        assert!(!accepted.load(Ordering::Relaxed));
        let (decline, rejected) = track_certificate_rejection(Arc::new(|_, _, _| false));
        assert!(!decline(
            b"certificate",
            "private-endpoint",
            "private-reason"
        ));
        assert!(rejected.load(Ordering::Relaxed));
    }
}
