use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{anyhow, bail, Context, Result};
use tokio::sync::{mpsc, oneshot};
use webrtc::{
    data_channel::{DataChannel, DataChannelEvent},
    peer_connection::{
        PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler, RTCConfigurationBuilder,
        RTCIceCandidateType, RTCIceGatheringState, RTCIceServer, RTCIceTransportPolicy,
        RTCSessionDescription,
    },
    runtime::{default_runtime, Runtime},
};

use crate::{channel_options, ChannelKind};
use screenbridge_core::signaling::NetworkPathPolicy;

const GATHER_TIMEOUT: Duration = Duration::from_secs(20);
const CHANNEL_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Default)]
pub struct IceConfiguration {
    pub servers: Vec<RTCIceServer>,
    /// When true, ICE includes only TURN relay candidates (Prefer Relay privacy policy).
    pub relay_only: bool,
}

impl IceConfiguration {
    /// Builds ICE settings for a user-visible network path policy. LAN-only is represented by
    /// an empty configuration and is handled by the existing IP transport before this crate is
    /// invoked.
    pub fn for_policy(policy: NetworkPathPolicy, servers: Vec<RTCIceServer>) -> Self {
        Self {
            servers,
            relay_only: matches!(policy, NetworkPathPolicy::PreferRelay),
        }
    }
}

pub struct PendingOffer {
    peer: Arc<dyn PeerConnection>,
    control: Arc<dyn DataChannel>,
    media: Arc<dyn DataChannel>,
}

pub struct PendingAnswer {
    peer: Arc<dyn PeerConnection>,
    incoming: mpsc::UnboundedReceiver<Arc<dyn DataChannel>>,
}

#[derive(Clone)]
pub struct PeerSession {
    peer: Arc<dyn PeerConnection>,
    pub control: Arc<dyn DataChannel>,
    pub media: Arc<dyn DataChannel>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectedPath {
    Direct,
    Relay,
}

struct PeerEvents {
    gathering_complete: Mutex<Option<oneshot::Sender<()>>>,
    channels: mpsc::UnboundedSender<Arc<dyn DataChannel>>,
}

#[async_trait::async_trait]
impl PeerConnectionEventHandler for PeerEvents {
    async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
        if state == RTCIceGatheringState::Complete {
            if let Some(tx) = self.gathering_complete.lock().unwrap().take() {
                let _ = tx.send(());
            }
        }
    }

    async fn on_data_channel(&self, channel: Arc<dyn DataChannel>) {
        let _ = self.channels.send(channel);
    }
}

fn new_events() -> (
    Arc<PeerEvents>,
    oneshot::Receiver<()>,
    mpsc::UnboundedReceiver<Arc<dyn DataChannel>>,
) {
    let (gather_tx, gather_rx) = oneshot::channel();
    let (channels_tx, channels_rx) = mpsc::unbounded_channel();
    (
        Arc::new(PeerEvents {
            gathering_complete: Mutex::new(Some(gather_tx)),
            channels: channels_tx,
        }),
        gather_rx,
        channels_rx,
    )
}

fn configuration(ice: IceConfiguration) -> webrtc::peer_connection::RTCConfiguration {
    let mut builder = RTCConfigurationBuilder::new().with_ice_servers(ice.servers);
    if ice.relay_only {
        builder = builder.with_ice_transport_policy(RTCIceTransportPolicy::Relay);
    }
    builder.build()
}

async fn build_peer(
    ice: IceConfiguration,
    runtime: Arc<dyn Runtime>,
    events: Arc<PeerEvents>,
    udp_addrs: Vec<&'static str>,
) -> Result<Arc<dyn PeerConnection>> {
    let peer = PeerConnectionBuilder::new()
        .with_configuration(configuration(ice))
        .with_handler(events)
        .with_runtime(runtime)
        .with_udp_addrs(udp_addrs)
        .with_data_channel_send_buffer_limit(8 * 1024 * 1024)
        .build()
        .await?;
    Ok(Arc::new(peer))
}

async fn wait_for_gathering(receiver: oneshot::Receiver<()>) -> Result<()> {
    tokio::time::timeout(GATHER_TIMEOUT, receiver)
        .await
        .context("ICE candidate gathering timed out")?
        .context("ICE gathering event stream stopped")
}

async fn await_channel_open(channel: &Arc<dyn DataChannel>) -> Result<()> {
    tokio::time::timeout(CHANNEL_TIMEOUT, async {
        while let Some(event) = channel.poll().await {
            match event {
                DataChannelEvent::OnOpen => return Ok(()),
                DataChannelEvent::OnClose | DataChannelEvent::OnError => {
                    bail!("ICE data channel closed before opening")
                }
                DataChannelEvent::OnMessage(_) => bail!("data arrived before channel attachment"),
                _ => {}
            }
        }
        bail!("ICE data channel event stream ended before opening")
    })
    .await
    .context("ICE data channel open timed out")?
}

async fn take_channels(
    channels: &mut mpsc::UnboundedReceiver<Arc<dyn DataChannel>>,
) -> Result<(Arc<dyn DataChannel>, Arc<dyn DataChannel>)> {
    tokio::time::timeout(CHANNEL_TIMEOUT, async {
        let mut control = None;
        let mut media = None;
        while let Some(channel) = channels.recv().await {
            match channel.label().await.as_deref() {
                Ok(crate::CONTROL_CHANNEL) if control.is_none() => control = Some(channel),
                Ok(crate::MEDIA_CHANNEL) if media.is_none() => media = Some(channel),
                _ => bail!("peer created an unexpected or duplicate ICE data channel"),
            }
            if control.is_some() && media.is_some() {
                return Ok((control.unwrap(), media.unwrap()));
            }
        }
        Err(anyhow!("peer closed before both ICE data channels arrived"))
    })
    .await
    .context("waiting for ICE data channels timed out")?
}

/// Creates and locally gathers a non-trickle SDP offer with reliable-control and low-latency
/// media channels. Candidate strings travel only through the caller's authenticated WSS invite.
pub async fn create_offer(
    ice: IceConfiguration,
    udp_addrs: Vec<&'static str>,
) -> Result<(PendingOffer, RTCSessionDescription)> {
    let runtime = default_runtime().ok_or_else(|| anyhow!("WebRTC runtime is not enabled"))?;
    let (events, gathered, _incoming) = new_events();
    let peer = build_peer(ice, runtime, events, udp_addrs).await?;
    let control = peer
        .create_data_channel(
            crate::CONTROL_CHANNEL,
            Some(channel_options(ChannelKind::Control)),
        )
        .await?;
    let media = peer
        .create_data_channel(
            crate::MEDIA_CHANNEL,
            Some(channel_options(ChannelKind::Media)),
        )
        .await?;
    let offer = peer.create_offer(None).await?;
    peer.set_local_description(offer).await?;
    wait_for_gathering(gathered).await?;
    let offer = peer
        .local_description()
        .await
        .context("local ICE offer is missing")?;
    Ok((
        PendingOffer {
            peer,
            control,
            media,
        },
        offer,
    ))
}

pub async fn finish_offer(
    pending: PendingOffer,
    answer: RTCSessionDescription,
) -> Result<PeerSession> {
    pending.peer.set_remote_description(answer).await?;
    await_channel_open(&pending.control).await?;
    await_channel_open(&pending.media).await?;
    Ok(PeerSession {
        peer: pending.peer,
        control: pending.control,
        media: pending.media,
    })
}

/// Applies a fully gathered SDP offer, creates a fully gathered answer, and waits for both
/// negotiated DataChannels. The returned session has not authorized the ScreenBridge v3 PAKE yet.
pub async fn accept_offer(
    ice: IceConfiguration,
    udp_addrs: Vec<&'static str>,
    offer: RTCSessionDescription,
) -> Result<(PendingAnswer, RTCSessionDescription)> {
    let runtime = default_runtime().ok_or_else(|| anyhow!("WebRTC runtime is not enabled"))?;
    let (events, gathered, incoming) = new_events();
    let peer = build_peer(ice, runtime, events, udp_addrs).await?;
    peer.set_remote_description(offer).await?;
    let answer = peer.create_answer(None).await?;
    peer.set_local_description(answer).await?;
    wait_for_gathering(gathered).await?;
    let answer = peer
        .local_description()
        .await
        .context("local ICE answer is missing")?;
    Ok((PendingAnswer { peer, incoming }, answer))
}

pub async fn finish_answer(mut pending: PendingAnswer) -> Result<PeerSession> {
    let (control, media) = take_channels(&mut pending.incoming).await?;
    await_channel_open(&control).await?;
    await_channel_open(&media).await?;
    Ok(PeerSession {
        peer: pending.peer,
        control,
        media,
    })
}

impl PeerSession {
    pub async fn selected_path(&self) -> Result<Option<SelectedPath>> {
        let Some(sctp) = self.peer.sctp().await else {
            return Ok(None);
        };
        let ice = sctp.transport().ice_transport();
        let Some(pair) = ice.get_selected_candidate_pair().await? else {
            return Ok(None);
        };
        let path = if pair.local().typ == RTCIceCandidateType::Relay
            || pair.remote().typ == RTCIceCandidateType::Relay
        {
            SelectedPath::Relay
        } else {
            SelectedPath::Direct
        };
        Ok(Some(path))
    }

    pub async fn send_control(&self, record: &[u8]) -> Result<()> {
        self.control
            .send(bytes::BytesMut::from(record))
            .await
            .map_err(Into::into)
    }

    pub async fn send_media(&self, packet: &[u8]) -> Result<()> {
        self.media
            .send(bytes::BytesMut::from(packet))
            .await
            .map_err(Into::into)
    }

    pub async fn receive_control(&self) -> Result<Vec<u8>> {
        receive_message(&self.control, "control").await
    }

    pub async fn receive_media(&self) -> Result<Vec<u8>> {
        receive_message(&self.media, "media").await
    }

    pub async fn close(&self) -> Result<()> {
        let _ = self.control.close().await;
        let _ = self.media.close().await;
        self.peer.close().await.map_err(Into::into)
    }
}

async fn receive_message(channel: &Arc<dyn DataChannel>, label: &str) -> Result<Vec<u8>> {
    tokio::time::timeout(CHANNEL_TIMEOUT, async {
        while let Some(event) = channel.poll().await {
            match event {
                DataChannelEvent::OnMessage(message) => return Ok(message.data.to_vec()),
                DataChannelEvent::OnClose | DataChannelEvent::OnError => {
                    bail!("{label} data channel closed")
                }
                _ => {}
            }
        }
        bail!("{label} data channel event stream ended")
    })
    .await
    .with_context(|| format!("waiting for {label} message timed out"))?
}
