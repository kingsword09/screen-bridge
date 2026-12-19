use std::{net::SocketAddr, sync::Arc};

use anyhow::{bail, Context, Result};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::tcp::{OwnedReadHalf, OwnedWriteHalf},
};
use tokio::{
    net::{TcpListener, TcpStream, UdpSocket},
    sync::Mutex,
    task::JoinHandle,
};

use crate::{SecureDataChannels, SelectedPath};

const TUNNEL_TCP_DATA: u8 = 0x7e;
const TUNNEL_TCP_FIN: u8 = 0x7f;
const TCP_CHUNK_BYTES: usize = 16 * 1024;

pub struct ViewerProxy {
    pub local_addr: SocketAddr,
    pub local_udp_addr: SocketAddr,
    selected_path: SelectedPath,
    task: Option<JoinHandle<Result<()>>>,
}

impl ViewerProxy {
    /// Runs the old core viewer against a loopback TCP and ephemeral UDP socket. Keeping the UDP
    /// proxy port independent from the host's LAN UDP port allows one machine to control and host
    /// sessions simultaneously.
    pub async fn start(session: SecureDataChannels) -> Result<Self> {
        Self::start_with_path(session, SelectedPath::Direct).await
    }

    pub async fn start_with_path(
        session: SecureDataChannels,
        selected_path: SelectedPath,
    ) -> Result<Self> {
        let tcp = TcpListener::bind("127.0.0.1:0")
            .await
            .context("bind viewer tunnel TCP proxy")?;
        let local_addr = tcp.local_addr()?;
        let udp = bind_udp_proxy(SocketAddr::from(([127, 0, 0, 1], 0)))?;
        let local_udp_addr = udp.local_addr()?;
        let task = tokio::spawn(run_viewer_proxy(tcp, udp, session));
        Ok(Self {
            local_addr,
            local_udp_addr,
            selected_path,
            task: Some(task),
        })
    }

    pub fn selected_path(&self) -> SelectedPath {
        self.selected_path
    }

    pub async fn stop(mut self) -> Result<()> {
        let task = self.task.take().expect("viewer proxy task exists");
        task.abort();
        match task.await {
            Err(error) if error.is_cancelled() => {}
            Err(error) => return Err(error).context("viewer tunnel task panicked"),
            Ok(result) => result?,
        }
        Ok(())
    }
}

impl Drop for ViewerProxy {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

/// Accepts the tunneled viewer stream and connects it to the existing local host service.
/// The macOS Swift host and Windows host continue to own their current LAN sockets.
pub fn serve_host(
    session: SecureDataChannels,
    local_tcp: SocketAddr,
    local_udp: SocketAddr,
) -> JoinHandle<Result<()>> {
    tokio::spawn(async move { run_host_bridge(session, local_tcp, local_udp).await })
}

async fn run_viewer_proxy(
    tcp: TcpListener,
    udp: Arc<UdpSocket>,
    session: SecureDataChannels,
) -> Result<()> {
    let (stream, _) = tcp
        .accept()
        .await
        .context("waiting for local viewer TCP connection")?;
    let stream_task = bridge_tcp(stream, &session);
    let media_task = bridge_viewer_udp(udp, &session);
    tokio::try_join!(stream_task, media_task)?;
    Ok(())
}

async fn run_host_bridge(
    session: SecureDataChannels,
    local_tcp: SocketAddr,
    local_udp: SocketAddr,
) -> Result<()> {
    let stream = TcpStream::connect(local_tcp)
        .await
        .context("connecting to local ScreenBridge host")?;
    let udp = Arc::new(
        UdpSocket::bind("127.0.0.1:0")
            .await
            .context("binding host UDP tunnel socket")?,
    );
    let stream_task = bridge_tcp(stream, &session);
    let media_task = bridge_host_udp(udp, local_udp, &session);
    tokio::try_join!(stream_task, media_task)?;
    Ok(())
}

async fn bridge_tcp(stream: TcpStream, session: &SecureDataChannels) -> Result<()> {
    let (reader, writer) = stream.into_split();
    tokio::try_join!(
        send_tcp_chunks(reader, session),
        receive_tcp_chunks(writer, session)
    )?;
    Ok(())
}

async fn send_tcp_chunks(mut reader: OwnedReadHalf, session: &SecureDataChannels) -> Result<()> {
    let mut buffer = vec![0; TCP_CHUNK_BYTES];
    loop {
        let count = reader.read(&mut buffer).await?;
        if count == 0 {
            session.send_control_record(TUNNEL_TCP_FIN, &[]).await?;
            return Ok(());
        }
        session
            .send_control_record(TUNNEL_TCP_DATA, &buffer[..count])
            .await?;
    }
}

async fn receive_tcp_chunks(
    mut writer: OwnedWriteHalf,
    session: &SecureDataChannels,
) -> Result<()> {
    loop {
        let (kind, payload) = session.receive_control_record().await?;
        match kind {
            TUNNEL_TCP_DATA => writer.write_all(&payload).await?,
            TUNNEL_TCP_FIN if payload.is_empty() => {
                writer.shutdown().await?;
                return Ok(());
            }
            _ => bail!("invalid WebRTC tunnel TCP record type"),
        }
    }
}

async fn bridge_viewer_udp(socket: Arc<UdpSocket>, session: &SecureDataChannels) -> Result<()> {
    let peer_addr = Arc::new(Mutex::new(None));
    let mut inbound = vec![0; u16::MAX as usize];
    loop {
        tokio::select! {
            received = socket.recv_from(&mut inbound) => {
                let (len, from) = received?;
                if len < 8 { continue; }
                *peer_addr.lock().await = Some(from);
                let mut header = [0; 8];
                header.copy_from_slice(&inbound[..8]);
                session.send_media_packet(&header, &inbound[8..len]).await?;
            }
            packet = session.receive_media_packet() => {
                let (header, body) = packet?;
                let Some(to) = *peer_addr.lock().await else { continue; };
                let mut datagram = Vec::with_capacity(8 + body.len());
                datagram.extend_from_slice(&header);
                datagram.extend_from_slice(&body);
                socket.send_to(&datagram, to).await?;
            }
        }
    }
}

async fn bridge_host_udp(
    socket: Arc<UdpSocket>,
    host: SocketAddr,
    session: &SecureDataChannels,
) -> Result<()> {
    let mut inbound = vec![0; u16::MAX as usize];
    loop {
        tokio::select! {
            packet = session.receive_media_packet() => {
                let (header, body) = packet?;
                let mut datagram = Vec::with_capacity(8 + body.len());
                datagram.extend_from_slice(&header);
                datagram.extend_from_slice(&body);
                socket.send_to(&datagram, host).await?;
            }
            received = socket.recv_from(&mut inbound) => {
                let (len, from) = received?;
                // The local host service uses its own UDP port, so replies arrive from the
                // host's address but not from `host`'s destination port (the bridge socket is
                // ephemeral). Keep the loopback/IP boundary while accepting that source port.
                if from.ip() != host.ip() || len < 8 { continue; }
                let mut header = [0; 8];
                header.copy_from_slice(&inbound[..8]);
                session.send_media_packet(&header, &inbound[8..len]).await?;
            }
        }
    }
}

fn bind_udp_proxy(address: SocketAddr) -> Result<Arc<UdpSocket>> {
    let domain = match address {
        SocketAddr::V4(_) => socket2::Domain::IPV4,
        SocketAddr::V6(_) => socket2::Domain::IPV6,
    };
    let socket = socket2::Socket::new(domain, socket2::Type::DGRAM, Some(socket2::Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.bind(&address.into())?;
    socket.set_nonblocking(true)?;
    Ok(Arc::new(UdpSocket::from_std(socket.into())?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        accept_offer, authenticate_controller, authenticate_host, create_offer, finish_answer,
        finish_offer, IceConfiguration, PeerSession,
    };
    use anyhow::Result;
    use screenbridge_core::{
        net::{self, Params},
        proto::{self, MAGIC, U_MOUSE_MOVE},
        secure,
    };
    use std::{
        io::Read,
        net::{TcpListener as StdTcpListener, UdpSocket as StdUdpSocket},
        thread,
        time::Duration,
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    async fn secure_local_peers() -> Result<(SecureDataChannels, SecureDataChannels)> {
        let (pending, offer) =
            create_offer(IceConfiguration::default(), vec!["127.0.0.1:0"]).await?;
        let (pending_answer, answer) =
            accept_offer(IceConfiguration::default(), vec!["127.0.0.1:0"], offer).await?;
        let controller: PeerSession = finish_offer(pending, answer).await?;
        let host = finish_answer(pending_answer).await?;
        let (controller, host) = tokio::try_join!(
            authenticate_controller(controller, b"local tunnel password"),
            authenticate_host(host, b"local tunnel password"),
        )?;
        Ok((controller, host))
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn loopback_proxy_carries_existing_tcp_stream_and_udp_datagrams() -> Result<()> {
        let _ice_test_guard = crate::ICE_INTEGRATION_TEST_LOCK.lock().await;
        let (controller, host) = secure_local_peers().await?;
        let host_tcp = TcpListener::bind("127.0.0.1:0").await?;
        let host_tcp_addr = host_tcp.local_addr()?;
        let host_udp = Arc::new(UdpSocket::bind("127.0.0.1:0").await?);
        let host_udp_addr = host_udp.local_addr()?;
        let tcp_echo = tokio::spawn(async move {
            let (mut stream, _) = host_tcp.accept().await.unwrap();
            let mut input = vec![0; 11];
            stream.read_exact(&mut input).await.unwrap();
            stream.write_all(&input).await.unwrap();
        });
        let udp_echo = tokio::spawn(async move {
            let mut packet = [0; 128];
            let (len, from) = host_udp.recv_from(&mut packet).await.unwrap();
            host_udp.send_to(&packet[..len], from).await.unwrap();
        });

        let host_bridge = serve_host(host, host_tcp_addr, host_udp_addr);
        let proxy = ViewerProxy::start(controller).await?;

        let mut tcp = TcpStream::connect(proxy.local_addr).await?;
        tcp.write_all(b"hello world").await?;
        let mut echoed = [0; 11];
        tcp.read_exact(&mut echoed).await?;
        assert_eq!(&echoed, b"hello world");

        let proxy_udp = proxy.local_udp_addr;
        let mut packet = vec![0; 8];
        packet[..2].copy_from_slice(&MAGIC.to_le_bytes());
        packet[2] = U_MOUSE_MOVE;
        packet[4..].copy_from_slice(&17u32.to_le_bytes());
        packet.extend_from_slice(b"input");
        let expected = packet.clone();
        let echoed = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
            let udp_client = StdUdpSocket::bind("127.0.0.1:0")?;
            udp_client.set_read_timeout(Some(Duration::from_secs(5)))?;
            udp_client.send_to(&packet, proxy_udp)?;
            let mut returned = [0; 64];
            let (len, _) = udp_client.recv_from(&mut returned)?;
            Ok(returned[..len].to_vec())
        })
        .await??;
        assert_eq!(echoed, expected);

        tcp.shutdown().await?;
        proxy.stop().await?;
        host_bridge.abort();
        tcp_echo.await?;
        udp_echo.await?;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn existing_v3_viewer_connects_through_ice_tcp_and_udp_proxies() -> Result<()> {
        let _ice_test_guard = crate::ICE_INTEGRATION_TEST_LOCK.lock().await;
        let (controller, host) = secure_local_peers().await?;
        let host_tcp = StdTcpListener::bind("127.0.0.1:0")?;
        let host_tcp_addr = host_tcp.local_addr()?;
        let host_udp = StdUdpSocket::bind("127.0.0.1:0")?;
        let host_udp_addr = host_udp.local_addr()?;
        host_udp.set_read_timeout(Some(Duration::from_secs(10)))?;

        let host_thread = thread::spawn(move || -> Result<()> {
            let (mut tcp, _) = host_tcp.accept().context("fake host TCP accept")?;
            let password = b"legacy viewer through ICE";
            let (kind, init) =
                secure::read_handshake_message(&mut tcp).context("fake host read PAKE init")?;
            assert_eq!(kind, secure::MSG_PAKE_INIT);
            let (mut opener, mut sealer, mut udp_opener, mut udp_sealer, purpose) =
                secure::host_handshake(&mut tcp, password, &init)
                    .context("fake host complete PAKE")?;
            assert_eq!(purpose, secure::PakePurpose::Control);
            let (kind, _hello) = opener
                .read_message(&mut tcp)
                .context("fake host read v3 Hello")?;
            assert_eq!(kind, proto::T_HELLO);

            let mut ack = proto::Writer::default();
            ack.u8(0)
                .u32(91)
                .u16(host_udp_addr.port())
                .u16(1920)
                .u16(1080)
                .u16(60)
                .u32(20_000)
                .u8(0)
                .u8(0)
                .u32(0);
            proto::write_displays(&mut ack, &[]);
            ack.str8("ICE Tunnel Test").u8(proto::OS_WINDOWS);
            sealer
                .write_message(&mut tcp, proto::T_HELLO_ACK, &ack.0)
                .context("fake host write HelloAck")?;

            let mut packet = [0u8; 2048];
            let (length, peer) = host_udp
                .recv_from(&mut packet)
                .context("fake host receive UDP proxy datagram")?;
            let (header, body) = udp_opener
                .open(&packet[..length])
                .context("fake host authenticate UDP proxy datagram")?;
            assert_eq!(u32::from_le_bytes(header[4..8].try_into().unwrap()), 91);
            assert!(matches!(header[2], proto::U_PING | proto::U_HEARTBEAT));
            let mut response_header = header;
            response_header[2] = proto::U_PONG;
            let client_time = u64::from_le_bytes(body[..8].try_into().unwrap());
            let host_time = screenbridge_core::net::now_us();
            let mut pong_body = proto::Writer::default();
            pong_body.u64(client_time).u64(host_time).u64(host_time);
            let response = udp_sealer
                .seal(&response_header, &pong_body.0)
                .context("fake host seal UDP response")?;
            host_udp
                .send_to(&response, peer)
                .context("fake host send UDP response")?;

            let mut one = [0u8; 1];
            let _ = tcp.read(&mut one);
            Ok(())
        });

        let host_bridge = serve_host(host, host_tcp_addr, host_udp_addr);
        let proxy = ViewerProxy::start(controller).await?;
        let params = Params {
            width: 1920,
            height: 1080,
            fps: 60,
            bitrate_kbps: 20_000,
            hevc: false,
            chroma_444: false,
            cursor_in_video: false,
            audio: false,
            clipboard: false,
            display_id: 0,
            password: "legacy viewer through ICE".into(),
            swap_ctrl_cmd: false,
            viewport: None,
            screen: None,
            udp_proxy_addr: Some(proxy.local_udp_addr),
        };
        let tcp_addr = proxy.local_addr;
        let client_result = tokio::task::spawn_blocking(move || {
            net::connect(&tcp_addr.ip().to_string(), tcp_addr.port(), &params)
        })
        .await?;
        let client = match client_result {
            Ok(client) => client,
            Err(error) => {
                let host_result = host_thread.join().expect("fake host thread panicked");
                bail!("v3 viewer connect failed: {error:#}; fake host result: {host_result:#?}");
            }
        };
        assert_eq!(client.info.host_name, "ICE Tunnel Test");
        assert_eq!(client.info.addr.port(), proxy.local_addr.port());
        assert!(
            !proxy.task.as_ref().unwrap().is_finished(),
            "viewer proxy task ended early"
        );
        assert!(!host_bridge.is_finished(), "host bridge task ended early");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while client
            .stats
            .rtt_us
            .load(std::sync::atomic::Ordering::Relaxed)
            == 0
            && std::time::Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            client
                .stats
                .rtt_us
                .load(std::sync::atomic::Ordering::Relaxed)
                > 0,
            "v3 UDP ping/pong did not traverse the ICE tunnel"
        );
        drop(client);

        proxy.stop().await?;
        host_bridge.abort();
        host_thread.join().expect("v3 fake host thread panicked")?;
        Ok(())
    }
}
