//! Shared RDP host runtime helpers (validation, status formatting, bind IP parsing) used by
//! both macOS and Windows ScreenBridge RDP desktop hosts.

use screenbridge_macos_rdp_server::{DesktopInfo, SessionStatus, MAX_HEIGHT, MAX_WIDTH};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

pub(crate) const DEFAULT_RDP_PORT: u16 = 3389;

pub(crate) fn validate_rdp_credentials(username: &str, password: &str) -> anyhow::Result<()> {
    if username.trim().is_empty()
        || username.len() > 256
        || username.chars().any(char::is_control)
        || username.contains(['\\', '/', '@'])
    {
        anyhow::bail!("RDP 用户名必须是 1–256 字节的本地用户名（不含 \\ / @ 或控制字符）");
    }
    if password.is_empty()
        || password.len() > 1024
        || password.chars().any(char::is_control)
    {
        anyhow::bail!("RDP 密码必须是 1–1024 字节的可打印字符");
    }
    Ok(())
}

pub(crate) fn parse_rdp_bind_ip(lan_bind: Option<&str>) -> anyhow::Result<IpAddr> {
    let Some(value) = lan_bind.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(IpAddr::V4(Ipv4Addr::LOCALHOST));
    };
    let ip: IpAddr = value
        .parse()
        .map_err(|_| anyhow::anyhow!("请输入本机私网 IPv4 地址（例如 192.168.1.20）"))?;
    let IpAddr::V4(ipv4) = ip else {
        anyhow::bail!("局域网 RDP 绑定目前只支持明确指定的私网 IPv4 地址");
    };
    if ipv4.is_loopback()
        || ipv4.is_unspecified()
        || ipv4.is_multicast()
        || ipv4.is_broadcast()
        || !(ipv4.is_private() || ipv4.is_link_local())
    {
        anyhow::bail!("局域网 RDP 绑定仅允许本机私网或链路本地 IPv4 地址");
    }
    Ok(IpAddr::V4(ipv4))
}

pub(crate) fn parse_rdp_bind_addr(lan_bind: Option<&str>, port: u16) -> anyhow::Result<SocketAddr> {
    anyhow::ensure!(port > 0, "RDP 端口必须在 1–65535 之间");
    let ip = parse_rdp_bind_ip(lan_bind)?;
    Ok(SocketAddr::new(ip, port))
}

pub(crate) fn session_status_label(status: SessionStatus) -> Option<&'static str> {
    match status {
        SessionStatus::Waiting => Some("等待 RDP 客户端连接"),
        SessionStatus::Authenticating => Some("正在 NLA 认证"),
        SessionStatus::AuthenticationRejected => Some("已拒绝错误凭据"),
        SessionStatus::Connected => Some("客户端已连接"),
        SessionStatus::Disconnected => Some("等待重新连接"),
        SessionStatus::DesktopUnavailable => Some("桌面或权限不可用"),
        SessionStatus::Stopped => None,
    }
}

/// Scales a native display resolution to fit inside RDP's bounded 4K capture envelope while
/// preserving aspect ratio.
pub(crate) fn bounded_rdp_size(native_width: u32, native_height: u32) -> anyhow::Result<DesktopInfo> {
    anyhow::ensure!(
        native_width >= 200 && native_height >= 200,
        "主显示器尺寸过小，无法作为 RDP 桌面提供"
    );
    let max_w = f64::from(MAX_WIDTH);
    let max_h = f64::from(MAX_HEIGHT);
    let scale = (max_w / f64::from(native_width))
        .min(max_h / f64::from(native_height))
        .min(1.0);
    let width = ((f64::from(native_width) * scale).floor() as u32).clamp(200, u32::from(MAX_WIDTH));
    let height =
        ((f64::from(native_height) * scale).floor() as u32).clamp(200, u32::from(MAX_HEIGHT));
    Ok(DesktopInfo {
        width: u16::try_from(width)?,
        height: u16::try_from(height)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_ip_defaults_to_loopback_and_rejects_public_or_wildcard() {
        assert_eq!(parse_rdp_bind_ip(None).unwrap(), IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_eq!(
            parse_rdp_bind_ip(Some("192.168.1.20")).unwrap(),
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20))
        );
        assert!(parse_rdp_bind_ip(Some("0.0.0.0")).is_err());
        assert!(parse_rdp_bind_ip(Some("127.0.0.1")).is_err());
        assert!(parse_rdp_bind_ip(Some("8.8.8.8")).is_err());
        assert_eq!(
            parse_rdp_bind_addr(None, DEFAULT_RDP_PORT).unwrap(),
            SocketAddr::from((Ipv4Addr::LOCALHOST, 3389))
        );
        assert_eq!(
            parse_rdp_bind_addr(Some("192.168.1.20"), 3390).unwrap(),
            SocketAddr::from((Ipv4Addr::new(192, 168, 1, 20), 3390))
        );
        assert!(parse_rdp_bind_addr(None, 0).is_err());
    }

    #[test]
    fn bounded_size_preserves_aspect_within_4k() {
        assert_eq!(
            bounded_rdp_size(1920, 1080).unwrap(),
            DesktopInfo { width: 1920, height: 1080 }
        );
        assert_eq!(
            bounded_rdp_size(5120, 2880).unwrap(),
            DesktopInfo { width: 3840, height: 2160 }
        );
    }
}
