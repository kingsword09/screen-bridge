//! RDP client transport and desktop-frame adapter for ScreenBridge.
//!
//! The connector advertises only CredSSP/NLA, verifies TLS certificates through a strict
//! platform trust check plus an endpoint-scoped user confirmation callback, and exposes
//! framebuffer/input events without claiming ScreenBridge-specific session features.

use anyhow::{bail, Context, Result};
use ironrdp_async::{connect_begin, connect_finalize, mark_as_upgraded, FramedWrite as _};
use ironrdp_connector::{
    BitmapConfig, ClientConnector, Config as ConnectorConfig, ConnectionOutcome, Credentials,
    DesktopSize, ServerName,
};
use ironrdp_graphics::image_processing::PixelFormat;
use ironrdp_pdu::{
    gcc::KeyboardType,
    input::fast_path::{FastPathInputEvent, KeyboardFlags},
    rdp::{
        capability_sets::{client_codecs_capabilities, MajorPlatformType},
        client_info::{CompressionType, PerformanceFlags, TimezoneInfo},
    },
};
use ironrdp_session::{image::DecodedImage, ActiveStageBuilder, ActiveStageOutput};
use ironrdp_tls::CertificateValidationCallback;
use ironrdp_tokio::{reqwest::ReqwestNetworkClient, split_tokio_framed, TokioFramed};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tokio::{net::TcpStream, sync::mpsc};
use zeroize::Zeroizing;

pub struct RdpConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub domain: Option<String>,
    pub password: Zeroizing<String>,
    pub width: u16,
    pub height: u16,
}

impl RdpConfig {
    pub fn endpoint(&self) -> String {
        if self.host.parse::<std::net::Ipv6Addr>().is_ok() {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

#[derive(Debug, Clone)]
pub enum RdpInput {
    Key {
        set1_scancode: u16,
        down: bool,
    },
    MouseMove {
        x: u16,
        y: u16,
    },
    MouseButton {
        button: u8,
        down: bool,
        x: u16,
        y: u16,
    },
    Wheel {
        vertical: bool,
        delta: i16,
        x: u16,
        y: u16,
    },
    Close,
}

#[derive(Debug)]
pub enum RdpEvent {
    Connected {
        width: u16,
        height: u16,
    },
    Frame {
        width: u16,
        height: u16,
        pixels: Vec<u32>,
    },
    Closed(String),
}

/// Connects to an existing RDP endpoint. `certificate_decision` is called only when platform
/// trust validation fails; returning true accepts that exact certificate for this handshake.
pub async fn run_session(
    mut config: RdpConfig,
    certificate_decision: CertificateValidationCallback,
    mut inputs: mpsc::UnboundedReceiver<RdpInput>,
    events: mpsc::Sender<RdpEvent>,
) -> Result<()> {
    let endpoint = config.endpoint();
    let stream = TcpStream::connect(&endpoint)
        .await
        .with_context(|| format!("connect to RDP endpoint {endpoint}"))?;
    let client_address = stream
        .local_addr()
        .context("get local RDP socket address")?;
    let mut framed = TokioFramed::new(stream);
    let connector_config = connector_config(&mut config)?;
    let mut connector = ClientConnector::new(connector_config, client_address);

    let should_upgrade = connect_begin(&mut framed, &mut connector)
        .await
        .context("RDP security negotiation")?;
    if !connector.should_perform_credssp() {
        bail!("RDP server did not negotiate CredSSP/NLA; legacy TLS-only connections are disabled");
    }

    let (tcp, leftover) = framed.into_inner();
    let (tls, certificate) =
        ironrdp_tls::upgrade_with_certificate_validation_callback_for_endpoint(
            tcp,
            &config.host,
            &endpoint,
            certificate_decision,
        )
        .await
        .context("validate RDP server certificate")?;
    let public_key = ironrdp_tls::extract_tls_server_public_key(&certificate)
        .context("extract RDP server public key for CredSSP")?
        .to_vec();
    let upgraded = mark_as_upgraded(should_upgrade, &mut connector);
    let mut framed = TokioFramed::new_with_leftover(tls, leftover);
    let outcome = connect_finalize(
        upgraded,
        connector,
        &mut framed,
        &mut ReqwestNetworkClient::new(),
        ServerName::new(config.host.clone()),
        public_key,
        None,
    )
    .await
    .context("complete RDP CredSSP/NLA connection")?;
    let connection = match outcome {
        ConnectionOutcome::Connected(connection) => connection,
        ConnectionOutcome::Redirected(redirect) => {
            bail!("RDP server requested session redirection (session {}) which this connector has not verified", redirect.session_id)
        }
    };
    let size = connection.desktop_size;
    let input_supported = connection.input_flags.intersects(
        ironrdp_pdu::rdp::capability_sets::InputFlags::FASTPATH_INPUT
            | ironrdp_pdu::rdp::capability_sets::InputFlags::FASTPATH_INPUT_2,
    );
    events
        .send(RdpEvent::Connected {
            width: size.width,
            height: size.height,
        })
        .await
        .map_err(|_| anyhow::anyhow!("RDP event receiver closed"))?;

    let mut image = DecodedImage::new(PixelFormat::RgbA32, size.width, size.height);
    let mut active = ActiveStageBuilder {
        static_channels: connection.static_channels,
        user_channel_id: connection.user_channel_id,
        io_channel_id: connection.io_channel_id,
        message_channel_id: connection.message_channel_id,
        share_id: connection.share_id,
        compression_type: connection.compression_type,
        enable_server_pointer: connection.enable_server_pointer,
        pointer_software_rendering: connection.pointer_software_rendering,
    }
    .build();
    let (mut reader, mut writer) = split_tokio_framed(framed);

    loop {
        let outputs = tokio::select! {
            packet = reader.read_pdu() => {
                let (action, payload) = packet.context("read RDP session PDU")?;
                active.process(&mut image, action, &payload, None).context("decode RDP session PDU")?
            }
            input = inputs.recv() => {
                let input = input.ok_or_else(|| anyhow::anyhow!("RDP input channel closed"))?;
                if matches!(input, RdpInput::Close) {
                    events.send(RdpEvent::Closed("disconnected by user".into())).await
                        .map_err(|_| anyhow::anyhow!("RDP event receiver closed"))?;
                    return Ok(());
                }
                let fastpath = encode_input(input, input_supported)?;
                active.process_fastpath_input(&mut image, &fastpath).context("encode RDP input")?
            }
        };

        let mut changed = false;
        for output in outputs {
            match output {
                ActiveStageOutput::ResponseFrame(frame) => writer
                    .write_all(&frame)
                    .await
                    .context("write RDP response")?,
                ActiveStageOutput::GraphicsUpdate(_) => changed = true,
                ActiveStageOutput::Terminate(reason) => {
                    let _ = events
                        .send(RdpEvent::Closed(format!(
                            "RDP server closed the session: {reason:?}"
                        )))
                        .await;
                    return Ok(());
                }
                _ => {}
            }
        }
        if changed {
            let pixels = image
                .data()
                .chunks_exact(4)
                .map(|pixel| u32::from_be_bytes([0, pixel[0], pixel[1], pixel[2]]))
                .collect();
            events
                .send(RdpEvent::Frame {
                    width: image.width(),
                    height: image.height(),
                    pixels,
                })
                .await
                .map_err(|_| anyhow::anyhow!("RDP event receiver closed"))?;
        }
    }
}

fn connector_config(config: &mut RdpConfig) -> Result<ConnectorConfig> {
    let codecs = client_codecs_capabilities(&[]).map_err(anyhow::Error::msg)?;
    Ok(ConnectorConfig {
        desktop_size: DesktopSize {
            width: config.width,
            height: config.height,
        },
        monitor_layout: None,
        desktop_scale_factor: 100,
        desktop_physical_size: None,
        desktop_orientation: None,
        device_scale_factor: None,
        monitor_extended_layout: None,
        relative_mouse_input: false,
        enable_tls: false,    // Do not advertise legacy TLS-only graphical logon.
        enable_credssp: true, // Advertise only CredSSP/NLA (HYBRID/HYBRID_EX).
        enable_standard_rdp_security: false,
        credentials: Credentials::UsernamePassword {
            username: config.username.clone(),
            // Move the secret into the connector once; do not retain a duplicate in
            // RdpConfig for the lifetime of the remote desktop session.
            password: std::mem::take(&mut *config.password),
        },
        domain: config.domain.clone(),
        client_build: 2600,
        client_name: "ScreenBridge".into(),
        keyboard_type: KeyboardType::IBM_ENHANCED,
        keyboard_subtype: 0,
        keyboard_layout: 0,
        keyboard_functional_keys_count: 12,
        connection_type: ironrdp_pdu::gcc::ConnectionType::Lan,
        ime_file_name: String::new(),
        bitmap: Some(BitmapConfig {
            color_depth: 32,
            lossy_compression: true,
            codecs,
        }),
        dig_product_id: String::new(),
        client_dir: String::new(),
        alternate_shell: String::new(),
        work_dir: String::new(),
        remote_application_mode: false,
        rail_support_level: ironrdp_pdu::rdp::capability_sets::RailSupportLevel::empty(),
        platform: MajorPlatformType::WINDOWS,
        hardware_id: None,
        request_data: None,
        autologon: false,
        enable_audio_playback: false,
        enable_audio_capture: false,
        performance_flags: PerformanceFlags::default(),
        license_cache: None,
        timezone_info: TimezoneInfo::default(),
        compression_type: Some(CompressionType::K64),
        enable_server_pointer: false,
        pointer_software_rendering: false,
        multitransport_flags: None,
        support_dyn_vc_gfx_protocol: false,
    })
}

pub fn encode_input(input: RdpInput, input_supported: bool) -> Result<Vec<FastPathInputEvent>> {
    use ironrdp_pdu::input::mouse::{MousePdu, PointerFlags};

    if !input_supported && !matches!(input, RdpInput::Close) {
        bail!("RDP server did not negotiate fast-path input support");
    }

    Ok(match input {
        RdpInput::Key {
            set1_scancode,
            down,
        } => {
            let prefix = set1_scancode & 0xFF00;
            let mut flags = KeyboardFlags::empty();
            if !down {
                flags |= KeyboardFlags::RELEASE;
            }
            if prefix == 0xE000 {
                flags |= KeyboardFlags::EXTENDED;
            } else if prefix == 0xE100 {
                flags |= KeyboardFlags::EXTENDED1;
            }
            vec![FastPathInputEvent::KeyboardEvent(
                flags,
                set1_scancode as u8,
            )]
        }
        RdpInput::MouseMove { x, y } => vec![FastPathInputEvent::MouseEvent(MousePdu {
            flags: PointerFlags::MOVE,
            number_of_wheel_rotation_units: 0,
            x_position: x,
            y_position: y,
        })],
        RdpInput::MouseButton { button, down, x, y } => {
            let flag = match button {
                0 => PointerFlags::LEFT_BUTTON,
                1 => PointerFlags::RIGHT_BUTTON,
                2 => PointerFlags::MIDDLE_BUTTON_OR_WHEEL,
                _ => bail!("RDP PoC supports left, right, and middle mouse buttons"),
            };
            let mut flags = flag;
            if down {
                flags |= PointerFlags::DOWN;
            }
            vec![FastPathInputEvent::MouseEvent(MousePdu {
                flags,
                number_of_wheel_rotation_units: 0,
                x_position: x,
                y_position: y,
            })]
        }
        RdpInput::Wheel {
            vertical,
            delta,
            x,
            y,
        } => {
            let mut flags = if vertical {
                PointerFlags::VERTICAL_WHEEL
            } else {
                PointerFlags::HORIZONTAL_WHEEL
            };
            if delta < 0 {
                flags |= PointerFlags::WHEEL_NEGATIVE;
            }
            vec![FastPathInputEvent::MouseEvent(MousePdu {
                flags,
                number_of_wheel_rotation_units: delta.clamp(-256, 255),
                x_position: x,
                y_position: y,
            })]
        }
        RdpInput::Close => Vec::new(),
    })
}

/// Certificate fingerprint used by controlled PoCs and future user-confirmation UI.
pub fn certificate_sha256(der: &[u8]) -> String {
    hex::encode(Sha256::digest(der))
}

pub fn pinned_certificate_decision(
    expected_sha256: Option<String>,
) -> CertificateValidationCallback {
    Arc::new(move |certificate, _endpoint, _reason| {
        let actual = certificate_sha256(certificate);
        let accepted = expected_sha256
            .as_ref()
            .is_some_and(|expected| actual.eq_ignore_ascii_case(expected));
        if !accepted {
            eprintln!("RDP TLS certificate not trusted; SHA-256 fingerprint: {actual}");
        }
        accepted
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connector_configuration_moves_password_out_of_session_config() {
        let mut config = RdpConfig {
            host: "rdp.test".into(),
            port: 3389,
            username: "viewer".into(),
            domain: None,
            password: Zeroizing::new("sensitive test password".into()),
            width: 1280,
            height: 720,
        };

        let connector = connector_config(&mut config).unwrap();

        assert!(config.password.is_empty());
        assert!(
            matches!(connector.credentials, Credentials::UsernamePassword { ref username, .. } if username == "viewer")
        );
        assert!(!config.password.contains("sensitive"));
    }
}
