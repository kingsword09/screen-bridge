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

use crate::SecureDataChannels;

const TUNNEL_TCP_DATA: u8 = 0x7e;
const TUNNEL_TCP_FIN: u8 = 0x7f;
const TCP_CHUNK_BYTES: usize = 16 * 1024;

pub struct ViewerProxy {
    pub local_addr: SocketAddr,
    task: Option<JoinHandle<Result<()>>>,
}

impl ViewerProxy {
    /// Runs the old core viewer against a loopback socket. `advertised_host_udp_port` is the
    /// host's normal TCP control port + 1; the proxy presents that address to the old client
    /// while tunneling all bytes through the ICE DataChannels.
    pub async fn start(session: SecureDataChannels, advertised_host_udp_port: u16) -> Result<Self> {
        let tcp = TcpListener::bind("127.0.0.1:0")
            .await
            .context("bind viewer tunnel TCP proxy")?;
        let local_addr = tcp.local_addr()?;
        let udp = bind_udp_proxy(SocketAddr::new(local_addr.ip(), advertised_host_udp_port))?;
        let task = tokio::spawn(run_viewer_proxy(tcp, udp, session));
        Ok(Self {
            local_addr,
            task: Some(task),
        })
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
                if from != host || len < 8 { continue; }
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
    use screenbridge_core::proto::{MAGIC, U_MOUSE_MOVE};
    use std::time::Duration;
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
        let (controller, host) = secure_local_peers().await?;
        let host_tcp = TcpListener::bind("127.0.0.1:0").await?;
        let host_tcp_addr = host_tcp.local_addr()?;
        let host_udp = Arc::new(UdpSocket::bind("127.0.0.1:0").await?);
        let host_udp_addr = host_udp.local_addr()?;
        // On a real remote host the advertised port equals host_tcp + 1. The loopback test
        // uses a separate proxy-facing port so it can run beside a fake host UDP socket.
        let reservation = UdpSocket::bind("127.0.0.1:0").await?;
        let advertised_udp_port = reservation.local_addr()?.port();
        drop(reservation);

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
        let proxy = ViewerProxy::start(controller, advertised_udp_port).await?;

        let mut tcp = TcpStream::connect(proxy.local_addr).await?;
        tcp.write_all(b"hello world").await?;
        let mut echoed = [0; 11];
        tcp.read_exact(&mut echoed).await?;
        assert_eq!(&echoed, b"hello world");

        let udp_client = UdpSocket::bind("127.0.0.1:0").await?;
        let proxy_udp = SocketAddr::new(proxy.local_addr.ip(), advertised_udp_port);
        let mut packet = vec![0; 8];
        packet[..2].copy_from_slice(&MAGIC.to_le_bytes());
        packet[2] = U_MOUSE_MOVE;
        packet[4..].copy_from_slice(&17u32.to_le_bytes());
        packet.extend_from_slice(b"input");
        udp_client.send_to(&packet, proxy_udp).await?;
        let mut returned = [0; 64];
        let (len, _) =
            tokio::time::timeout(Duration::from_secs(5), udp_client.recv_from(&mut returned))
                .await??;
        assert_eq!(&returned[..len], &packet);

        tcp.shutdown().await?;
        proxy.stop().await?;
        host_bridge.abort();
        tcp_echo.await?;
        udp_echo.await?;
        Ok(())
    }
}
