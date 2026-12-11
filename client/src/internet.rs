//! Synchronous bridge used by the desktop viewer to run the async ICE/DataChannel transport.
//!
//! The existing Windows/macOS session code remains synchronous and continues to consume a
//! `screenbridge_core::net::Client`. This small owner keeps the Tokio runtime and loopback proxy
//! alive for the duration of that client, so the desktop renderer and input code need no second
//! network implementation.

use anyhow::{bail, Context, Result};
use screenbridge_core::{session::SessionRequest, signaling::NetworkPathPolicy};
use screenbridge_internet_transport::{
    join_host_tunnel, join_viewer_tunnel, IceConfiguration, ViewerProxy,
};
use tokio::runtime::Runtime;

pub struct ViewerTunnel {
    proxy: ViewerProxy,
    _runtime: Runtime,
}

pub struct HostTunnel {
    task: tokio::task::JoinHandle<Result<()>>,
    _runtime: Runtime,
}

impl HostTunnel {
    pub fn open(
        signal_url: &str,
        invite_code: &str,
        password: &[u8],
        host_port: u16,
        relay_only: bool,
    ) -> Result<Self> {
        let runtime = Runtime::new().context("创建公网连接运行时失败")?;
        let ice = IceConfiguration {
            servers: Vec::new(),
            relay_only,
        };
        let task = runtime
            .block_on(join_host_tunnel(
                signal_url,
                invite_code,
                password,
                host_port,
                ice,
            ))
            .context("公网被控端连接协商失败")?;
        Ok(Self {
            task,
            _runtime: runtime,
        })
    }
}

impl Drop for HostTunnel {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl ViewerTunnel {
    pub fn open(req: &SessionRequest) -> Result<Option<Self>> {
        if matches!(req.network_path, NetworkPathPolicy::LanOnly)
            || req.signal_url.as_deref().unwrap_or_default().is_empty()
            || req.invite_code.as_deref().unwrap_or_default().is_empty()
        {
            return Ok(None);
        }
        let signal_url = req.signal_url.as_deref().unwrap();
        let invite_code = req.invite_code.as_deref().unwrap();
        let runtime = Runtime::new().context("创建公网连接运行时失败")?;
        let ice = IceConfiguration {
            servers: Vec::new(),
            relay_only: matches!(req.network_path, NetworkPathPolicy::PreferRelay),
        };
        let proxy = runtime
            .block_on(join_viewer_tunnel(
                signal_url,
                invite_code,
                req.password.as_bytes(),
                ice,
            ))
            .context("公网连接协商失败")?;
        Ok(Some(Self {
            proxy,
            _runtime: runtime,
        }))
    }

    pub fn host(&self) -> String {
        self.proxy.local_addr.ip().to_string()
    }

    pub fn port(&self) -> u16 {
        self.proxy.local_addr.port()
    }

    pub fn udp_proxy_addr(&self) -> std::net::SocketAddr {
        self.proxy.local_udp_addr
    }

    pub fn path_label(&self) -> &'static str {
        match self.proxy.selected_path() {
            screenbridge_internet_transport::SelectedPath::Direct => "互联网直连",
            screenbridge_internet_transport::SelectedPath::Relay => "自有中继",
        }
    }
}

pub fn require_lan_only(req: &SessionRequest) -> Result<()> {
    if matches!(req.network_path, NetworkPathPolicy::LanOnly)
        && (req.signal_url.is_some() || req.invite_code.is_some())
    {
        bail!("仅局域网策略不会连接信令或中继服务");
    }
    Ok(())
}
