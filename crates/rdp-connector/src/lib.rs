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
use std::future::Future;
use std::sync::Arc;
use tokio::{io::AsyncWriteExt, net::TcpStream, sync::mpsc};
use zeroize::Zeroizing;

pub mod adapter;
pub mod user_error;
use user_error::{RdpFailure, RdpFailureKind, RdpFailureStage};

pub(crate) const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;

fn validate_desktop_size(width: u16, height: u16) -> Result<()> {
    let pixels = usize::from(width).checked_mul(usize::from(height));
    if width == 0 || height == 0 || pixels.is_none_or(|count| count > MAX_FRAME_BYTES / 4) {
        return Err(RdpFailure::new(RdpFailureKind::FrameSizeUnsupported).into());
    }
    Ok(())
}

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
        input_supported: bool,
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
    mut inputs: mpsc::Receiver<RdpInput>,
    events: mpsc::Sender<RdpEvent>,
) -> Result<()> {
    let handshake = async {
        let endpoint = config.endpoint();
        let stream = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            TcpStream::connect(&endpoint),
        )
        .await
        .map_err(|error| {
            anyhow::Error::new(error).context(RdpFailure::new(RdpFailureKind::ConnectionTimedOut))
        })?
        .map_err(|error| {
            let failure = RdpFailure::from_io(RdpFailureStage::TcpConnect, &error);
            anyhow::Error::new(error).context(failure)
        })?;
        let client_address = stream
            .local_addr()
            .context("get local RDP socket address")?;
        let mut framed = TokioFramed::new(stream);
        let connector_config = connector_config(&mut config)?;
        let mut connector = ClientConnector::new(connector_config, client_address);

        let should_upgrade = connect_begin(&mut framed, &mut connector)
            .await
            .map_err(|error| {
                let failure =
                    RdpFailure::from_connector(RdpFailureStage::SecurityNegotiation, &error);
                anyhow::Error::new(error).context(failure)
            })?;
        let (tcp, leftover) = framed.into_inner();
        let (certificate_decision, certificate_rejected) =
            user_error::track_certificate_rejection(certificate_decision);
        let (tls, certificate) =
            upgrade_strict_tls_without_keylog(tcp, &config.host, &endpoint, certificate_decision)
                .await
                .map_err(|error| {
                    anyhow::Error::new(error).context(RdpFailure::tls_failure(
                        certificate_rejected.load(std::sync::atomic::Ordering::Relaxed),
                    ))
                })?;
        let public_key = ironrdp_tls::extract_tls_server_public_key(&certificate)
            .context(RdpFailure::tls_failure(false))?
            .to_vec();
        let upgraded = mark_as_upgraded(should_upgrade, &mut connector);
        // connect_begin stops at EnhancedSecurityUpgrade. CredSSP becomes the current
        // state only after the verified TLS stream has been marked as upgraded.
        if !connector.should_perform_credssp() {
            return Err(RdpFailure::new(RdpFailureKind::NlaUnsupported).into());
        }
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
        .map_err(|error| {
            let failure =
                RdpFailure::from_connector(RdpFailureStage::CredSspAuthentication, &error);
            anyhow::Error::new(error).context(failure)
        })?;
        let connection = match outcome {
            ConnectionOutcome::Connected(connection) => connection,
            ConnectionOutcome::Redirected(_) => {
                return Err(RdpFailure::new(RdpFailureKind::RedirectionUnsupported).into());
            }
        };
        Ok((framed, connection))
    };
    let Some((framed, connection)) = await_handshake(
        handshake,
        &mut inputs,
        &events,
        std::time::Duration::from_secs(30),
    )
    .await?
    else {
        return Ok(());
    };
    let (active_tx, mut active_inputs) = mpsc::channel(64);
    let active_session = async {
        let size = connection.desktop_size;
        // A server's Bitmap capability need not honor our requested dimensions. Bound the
        // negotiated allocation before notifying a viewer or constructing DecodedImage.
        validate_desktop_size(size.width, size.height)?;
        let input_supported = connection.input_flags.intersects(
            ironrdp_pdu::rdp::capability_sets::InputFlags::FASTPATH_INPUT
                | ironrdp_pdu::rdp::capability_sets::InputFlags::FASTPATH_INPUT_2,
        );
        events
            .send(RdpEvent::Connected {
                width: size.width,
                height: size.height,
                input_supported,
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
                    let (action, payload) = packet.map_err(|error| {
                        let failure = RdpFailure::from_io(RdpFailureStage::ActiveSession, &error);
                        anyhow::Error::new(error).context(failure)
                    })?;
                    active.process(&mut image, action, &payload, None)
                        .context(RdpFailure::new(RdpFailureKind::ProtocolError))?
                }
                input = active_inputs.recv() => {
                    let input = input.ok_or_else(|| anyhow::anyhow!("RDP input channel closed"))?;
                    if matches!(input, RdpInput::Close) {
                        events.send(RdpEvent::Closed(RdpFailure::new(RdpFailureKind::UserDisconnected).to_string())).await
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
                    ActiveStageOutput::ResponseFrame(frame) => {
                        writer.write_all(&frame).await.map_err(|error| {
                            let failure =
                                RdpFailure::from_io(RdpFailureStage::ActiveSession, &error);
                            anyhow::Error::new(error).context(failure)
                        })?
                    }
                    ActiveStageOutput::GraphicsUpdate(_) => changed = true,
                    ActiveStageOutput::Terminate(reason) => {
                        let _ = events
                            .send(RdpEvent::Closed(
                                RdpFailure::from_disconnect(&reason).to_string(),
                            ))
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
    };
    await_active_session(active_session, &mut inputs, &events, active_tx).await
}

/// Strict platform trust plus endpoint-scoped confirmation. Never consult SSLKEYLOGFILE:
/// TLS session secrets must not be written to an ambient path in an unattended connector.
async fn upgrade_strict_tls_without_keylog<S>(
    stream: S,
    server_name: &str,
    endpoint: &str,
    callback: CertificateValidationCallback,
) -> std::io::Result<(tokio_rustls::client::TlsStream<S>, x509_cert::Certificate)>
where
    S: Unpin + tokio::io::AsyncRead + tokio::io::AsyncWrite,
{
    use std::sync::Arc;
    use tokio_rustls::rustls::pki_types::ServerName;
    use x509_cert::der::Decode as _;

    let config = strict_tls_client_config_without_keylog(endpoint, callback)?;
    let domain = ServerName::try_from(server_name.to_owned()).map_err(std::io::Error::other)?;
    let mut tls = tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(domain, stream)
        .await?;
    tls.flush().await?;
    let leaf = tls
        .get_ref()
        .1
        .peer_certificates()
        .and_then(|certificates| certificates.first())
        .ok_or_else(|| std::io::Error::other("peer certificate is missing"))?;
    let certificate =
        x509_cert::Certificate::from_der(leaf.as_ref()).map_err(std::io::Error::other)?;
    Ok((tls, certificate))
}

fn strict_tls_client_config_without_keylog(
    endpoint: &str,
    callback: CertificateValidationCallback,
) -> std::io::Result<tokio_rustls::rustls::ClientConfig> {
    use tokio_rustls::rustls;
    // Keep the existing ring backend selected by this connector's locked TLS feature set.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let certificates = rustls_native_certs::load_native_certs();
    let mut roots = rustls::RootCertStore::empty();
    let (added, _) = roots.add_parsable_certificates(certificates.certs);
    if added == 0 {
        return Err(std::io::Error::other(
            "platform trust store has no usable roots",
        ));
    }
    let verifier = rustls::client::WebPkiServerVerifier::builder_with_provider(
        Arc::new(roots),
        provider.clone(),
    )
    .build()
    .map_err(std::io::Error::other)?;
    let mut config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(std::io::Error::other)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(EndpointCertificateVerifier {
            strict: verifier,
            endpoint: endpoint.to_owned(),
            callback,
        }))
        .with_no_client_auth();
    // Do not construct KeyLogFile at all: even replacing it could create the ambient file.
    config.key_log = Arc::new(rustls::NoKeyLog);
    config.resumption = rustls::client::Resumption::disabled();
    Ok(config)
}

struct EndpointCertificateVerifier {
    strict: Arc<tokio_rustls::rustls::client::WebPkiServerVerifier>,
    endpoint: String,
    callback: CertificateValidationCallback,
}

impl std::fmt::Debug for EndpointCertificateVerifier {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("EndpointCertificateVerifier")
    }
}

impl tokio_rustls::rustls::client::danger::ServerCertVerifier for EndpointCertificateVerifier {
    fn verify_server_cert(
        &self,
        leaf: &tokio_rustls::rustls::pki_types::CertificateDer<'_>,
        intermediates: &[tokio_rustls::rustls::pki_types::CertificateDer<'_>],
        name: &tokio_rustls::rustls::pki_types::ServerName<'_>,
        ocsp: &[u8],
        now: tokio_rustls::rustls::pki_types::UnixTime,
    ) -> Result<tokio_rustls::rustls::client::danger::ServerCertVerified, tokio_rustls::rustls::Error>
    {
        use tokio_rustls::rustls::client::danger::ServerCertVerified;
        match self
            .strict
            .verify_server_cert(leaf, intermediates, name, ocsp, now)
        {
            Ok(verified) => Ok(verified),
            Err(error) if (self.callback)(leaf.as_ref(), &self.endpoint, &error.to_string()) => {
                Ok(ServerCertVerified::assertion())
            }
            Err(error) => Err(error),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &tokio_rustls::rustls::pki_types::CertificateDer<'_>,
        signature: &tokio_rustls::rustls::DigitallySignedStruct,
    ) -> Result<
        tokio_rustls::rustls::client::danger::HandshakeSignatureValid,
        tokio_rustls::rustls::Error,
    > {
        self.strict
            .verify_tls12_signature(message, certificate, signature)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &tokio_rustls::rustls::pki_types::CertificateDer<'_>,
        signature: &tokio_rustls::rustls::DigitallySignedStruct,
    ) -> Result<
        tokio_rustls::rustls::client::danger::HandshakeSignatureValid,
        tokio_rustls::rustls::Error,
    > {
        self.strict
            .verify_tls13_signature(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<tokio_rustls::rustls::SignatureScheme> {
        self.strict.supported_verify_schemes()
    }
}

/// Watch ownership and cancellation outside every active-session await, including blocked
/// event sends and socket writes. Ordinary input is forwarded only while the session is alive.
async fn await_active_session(
    session: impl Future<Output = Result<()>>,
    inputs: &mut mpsc::Receiver<RdpInput>,
    events: &mpsc::Sender<RdpEvent>,
    active_tx: mpsc::Sender<RdpInput>,
) -> Result<()> {
    tokio::pin!(session);
    loop {
        tokio::select! {
            // Fair polling prevents a stream of input from starving protocol progress.
            _ = events.closed() => return Ok(()),
            input = inputs.recv() => {
                match input {
                    Some(RdpInput::Close) | None => {
                        let _ = events.try_send(RdpEvent::Closed(
                            RdpFailure::new(RdpFailureKind::UserDisconnected).to_string(),
                        ));
                        return Ok(());
                    }
                    Some(input) => {
                        if active_tx.try_send(input).is_err() {
                            return Err(RdpFailure::new(RdpFailureKind::InputBackpressure).into());
                        }
                    }
                }
            }
            result = &mut session => return result,
        }
    }
}

/// The whole TCP/security/TLS/CredSSP exchange has a deadline and owns its resources.
/// Dropping its future closes the socket and releases the connector's credential state.
/// Input arriving before an authenticated desktop exists is discarded, never replayed.
async fn await_handshake<T>(
    handshake: impl Future<Output = Result<T>>,
    inputs: &mut mpsc::Receiver<RdpInput>,
    events: &mpsc::Sender<RdpEvent>,
    timeout: std::time::Duration,
) -> Result<Option<T>> {
    tokio::pin!(handshake);
    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            biased;
            _ = events.closed() => return Ok(None),
            _ = &mut deadline => return Err(RdpFailure::new(RdpFailureKind::HandshakeTimedOut).into()),
            input = inputs.recv() => {
                match input {
                    Some(RdpInput::Close) | None => {
                        // Cancellation must not wait on a full UI event queue.
                        let _ = events.try_send(RdpEvent::Closed(
                            RdpFailure::new(RdpFailureKind::UserDisconnected).to_string(),
                        ));
                        return Ok(None);
                    }
                    Some(_) => {}
                }
            }
            result = &mut handshake => return result.map(Some),
        }
    }
}

#[allow(deprecated)] // IronRDP 0.13 retains the legacy public field but the explicit mode is authoritative.
fn connector_config(config: &mut RdpConfig) -> Result<ConnectorConfig> {
    validate_desktop_size(config.width, config.height)?;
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
            // The current viewer consumes bitmap updates, not RDP drawing orders.
            drawing_orders: false,
        }),
        dig_product_id: String::new(),
        client_dir: String::new(),
        alternate_shell: String::new(),
        work_dir: String::new(),
        remote_application_mode: false,
        rail_support_level: ironrdp_pdu::rdp::capability_sets::RailSupportLevel::empty(),
        platform: MajorPlatformType::WINDOWS,
        hardware_id: None,
        // IronRDP otherwise puts the username in the plaintext X.224 mstshash cookie.
        // Authentication still receives the real identity only after strict TLS negotiation.
        request_data: Some(ironrdp_pdu::nego::NegoRequestData::cookie(
            "ScreenBridge".into(),
        )),
        autologon: false,
        enable_audio_playback: false,
        enable_audio_capture: false,
        audio_playback_mode: Some(ironrdp_connector::AudioPlaybackMode::Disabled),
        performance_flags: PerformanceFlags::default(),
        license_cache: None,
        timezone_info: TimezoneInfo::default(),
        compression_type: Some(CompressionType::K64),
        enable_server_pointer: false,
        pointer_software_rendering: false,
        multitransport_flags: None,
        support_dyn_vc_gfx_protocol: false,
        // Preserve the version previously emitted by the 0.12 connector.
        rdp_version: ironrdp_pdu::gcc::RdpVersion::V5_PLUS,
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
    expected_endpoint: String,
    expected_sha256: Option<String>,
) -> CertificateValidationCallback {
    Arc::new(move |certificate, endpoint, _reason| {
        let actual = certificate_sha256(certificate);
        let accepted = endpoint == expected_endpoint
            && expected_sha256.as_ref().is_some_and(|expected| {
                expected.len() == 64
                    && expected.bytes().all(|byte| byte.is_ascii_hexdigit())
                    && actual.eq_ignore_ascii_case(expected)
            });
        if !accepted {
            eprintln!("RDP TLS certificate not trusted; SHA-256 fingerprint: {actual}");
        }
        accepted
    })
}

/// Accepts a server certificate whose SHA-256 matches `expected_sha256` (stripping optional
/// whitespace or `:` separators) for `expected_endpoint`. Records the observed server SHA-256
/// fingerprint when validation declines so the UI can show it to the user for out-of-band
/// verification.
pub fn pinned_certificate_decision_with_observed(
    expected_endpoint: String,
    expected_sha256: Option<String>,
    observed_sha256: Arc<std::sync::Mutex<Option<String>>>,
) -> CertificateValidationCallback {
    let normalized = expected_sha256.map(|raw| {
        raw.chars()
            .filter(|ch| !ch.is_whitespace() && *ch != ':')
            .collect::<String>()
    });
    Arc::new(move |certificate, endpoint, _reason| {
        let actual = certificate_sha256(certificate);
        let accepted = endpoint == expected_endpoint
            && normalized.as_ref().is_some_and(|expected| {
                expected.len() == 64
                    && expected.bytes().all(|byte| byte.is_ascii_hexdigit())
                    && actual.eq_ignore_ascii_case(expected)
            });
        if !accepted {
            if let Ok(mut slot) = observed_sha256.lock() {
                *slot = Some(actual.clone());
            }
            eprintln!("RDP TLS certificate not trusted; SHA-256 fingerprint: {actual}");
        }
        accepted
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn desktop_size_is_bounded_before_any_framebuffer_allocation() {
        for (width, height) in [(0, 1080), (1920, 0), (u16::MAX, u16::MAX), (4096, 4097)] {
            let error = validate_desktop_size(width, height).unwrap_err();
            assert_eq!(
                user_error::user_diagnostic(&error).code,
                "rdp_frame_size_unsupported"
            );
        }
        for (width, height) in [(1, 1), (3840, 2160), (4096, 4096)] {
            assert!(validate_desktop_size(width, height).is_ok());
        }
    }

    struct DropFlag(Arc<AtomicBool>);
    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    fn hanging_handshake(flag: Arc<AtomicBool>) -> impl Future<Output = Result<()>> {
        let guard = DropFlag(flag);
        async move {
            let _guard = guard;
            std::future::pending().await
        }
    }

    #[tokio::test]
    async fn active_cancellation_releases_pending_socket_work_even_with_full_event_queue() {
        let (tx, mut inputs) = mpsc::channel(64);
        let (events, _rx) = mpsc::channel(1);
        events
            .try_send(RdpEvent::Connected {
                width: 1,
                height: 1,
                input_supported: true,
            })
            .unwrap();
        let (active_tx, _active_rx) = mpsc::channel(64);
        let dropped = Arc::new(AtomicBool::new(false));
        tx.try_send(RdpInput::Close).unwrap();
        tokio::time::timeout(
            std::time::Duration::from_secs(1),
            await_active_session(
                hanging_handshake(dropped.clone()),
                &mut inputs,
                &events,
                active_tx,
            ),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(dropped.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn active_input_backpressure_stops_instead_of_losing_a_key_release() {
        let (tx, mut inputs) = mpsc::channel(64);
        let (events, _rx) = mpsc::channel(1);
        let (active_tx, _active_rx) = mpsc::channel(1);
        active_tx
            .try_send(RdpInput::Key {
                set1_scancode: 0x1e,
                down: true,
            })
            .unwrap();
        tx.try_send(RdpInput::Key {
            set1_scancode: 0x1e,
            down: false,
        })
        .unwrap();
        let dropped = Arc::new(AtomicBool::new(false));
        let error = await_active_session(
            hanging_handshake(dropped.clone()),
            &mut inputs,
            &events,
            active_tx,
        )
        .await
        .unwrap_err();
        assert!(dropped.load(Ordering::SeqCst));
        assert_eq!(
            user_error::user_diagnostic(&error).code,
            "rdp_input_backpressure"
        );
    }

    #[tokio::test]
    async fn active_event_receiver_drop_closes_silent_transport_and_input_is_forwarded() {
        let (tx, mut inputs) = mpsc::channel(64);
        let (events, rx) = mpsc::channel(1);
        let (active_tx, mut active_rx) = mpsc::channel(64);
        tx.try_send(RdpInput::MouseMove { x: 5, y: 9 }).unwrap();
        let active = async {
            assert!(matches!(
                active_rx.recv().await,
                Some(RdpInput::MouseMove { x: 5, y: 9 })
            ));
            drop(rx);
            std::future::pending::<Result<()>>().await
        };
        tokio::time::timeout(
            std::time::Duration::from_secs(1),
            await_active_session(active, &mut inputs, &events, active_tx),
        )
        .await
        .unwrap()
        .unwrap();
    }

    #[tokio::test]
    async fn handshake_deadline_drops_pending_authentication_and_has_specific_diagnosis() {
        let (_tx, mut inputs) = mpsc::channel(64);
        let (events, _rx) = mpsc::channel(1);
        let dropped = Arc::new(AtomicBool::new(false));
        let error = await_handshake(
            hanging_handshake(dropped.clone()),
            &mut inputs,
            &events,
            std::time::Duration::from_millis(10),
        )
        .await
        .unwrap_err();
        assert!(dropped.load(Ordering::SeqCst));
        assert_eq!(
            user_error::user_diagnostic(&error).code,
            "rdp_handshake_timed_out"
        );
    }

    #[tokio::test]
    async fn close_cancels_handshake_even_when_event_queue_is_full() {
        let (tx, mut inputs) = mpsc::channel(64);
        let (events, _rx) = mpsc::channel(1);
        events
            .try_send(RdpEvent::Closed("existing event".into()))
            .unwrap();
        tx.try_send(RdpInput::Close).unwrap();
        let dropped = Arc::new(AtomicBool::new(false));
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            await_handshake(
                hanging_handshake(dropped.clone()),
                &mut inputs,
                &events,
                std::time::Duration::from_secs(30),
            ),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(result.is_none());
        assert!(dropped.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn closing_either_owner_channel_releases_handshake_resources() {
        for close_input in [true, false] {
            let (tx, mut inputs) = mpsc::channel(64);
            let (events, rx) = mpsc::channel(1);
            if close_input {
                drop(tx);
            } else {
                drop(rx);
            }
            let dropped = Arc::new(AtomicBool::new(false));
            assert!(await_handshake(
                hanging_handshake(dropped.clone()),
                &mut inputs,
                &events,
                std::time::Duration::from_secs(30)
            )
            .await
            .unwrap()
            .is_none());
            assert!(dropped.load(Ordering::SeqCst));
        }
    }

    #[test]
    fn strict_tls_disables_ambient_session_key_logging() {
        let config =
            strict_tls_client_config_without_keylog("rdp.test:3389", Arc::new(|_, _, _| false))
                .unwrap();
        assert!(!config.key_log.will_log("CLIENT_TRAFFIC_SECRET_0"));
    }

    #[test]
    fn inherited_keylog_path_does_not_even_create_a_file() {
        let path = std::env::temp_dir().join(format!(
            "screenbridge-test-keylog-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::strict_tls_disables_ambient_session_key_logging",
            ])
            .env("SSLKEYLOGFILE", &path)
            .output()
            .unwrap();
        let existed = path.exists();
        if existed {
            let _ = std::fs::remove_file(path);
        }
        assert!(
            result.status.success(),
            "TLS configuration subprocess failed"
        );
        assert!(!existed, "ambient TLS key-log file was created");
    }

    #[tokio::test]
    async fn actual_tls_accepts_only_endpoint_pin_and_validates_handshake_signatures() {
        use tokio_rustls::rustls::{
            self,
            pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer},
        };
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let issued = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let der = issued.cert.der().clone();
        let key =
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(issued.signing_key.serialize_der()));
        let server_config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![der.clone()], key)
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server_config));
            let mut successes = 0;
            for _ in 0..3 {
                let (socket, _) = listener.accept().await.unwrap();
                if acceptor.accept(socket).await.is_ok() {
                    successes += 1;
                }
            }
            successes
        });
        let hash = certificate_sha256(der.as_ref());
        for (endpoint, pin, accepted) in [
            (address.to_string(), Some(hash.clone()), true),
            ("other.test:3389".into(), Some(hash), false),
            (address.to_string(), None, false),
        ] {
            let socket = TcpStream::connect(address).await.unwrap();
            let result = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                upgrade_strict_tls_without_keylog(
                    socket,
                    "localhost",
                    &address.to_string(),
                    pinned_certificate_decision(endpoint, pin),
                ),
            )
            .await
            .unwrap();
            assert_eq!(result.is_ok(), accepted);
        }
        assert_eq!(
            tokio::time::timeout(std::time::Duration::from_secs(3), server)
                .await
                .unwrap()
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn input_queued_before_authentication_is_not_replayed() {
        let (tx, mut inputs) = mpsc::channel(64);
        let (events, _rx) = mpsc::channel(1);
        tx.try_send(RdpInput::Key {
            set1_scancode: 0x1e,
            down: true,
        })
        .unwrap();
        assert_eq!(
            await_handshake(
                async { Ok(42) },
                &mut inputs,
                &events,
                std::time::Duration::from_secs(30)
            )
            .await
            .unwrap(),
            Some(42)
        );
        assert!(inputs.try_recv().is_err());
    }

    #[tokio::test]
    async fn closing_during_real_tcp_negotiation_ends_session_and_closes_socket() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (input_tx, input_rx) = mpsc::channel(64);
        let (events, mut rx) = mpsc::channel(1);
        let config = RdpConfig {
            host: "127.0.0.1".into(),
            port: listener.local_addr().unwrap().port(),
            username: "test-user".into(),
            domain: None,
            password: Zeroizing::new("test-secret-not-sent-before-nla".into()),
            width: 1280,
            height: 720,
        };
        let endpoint = config.endpoint();
        let session = tokio::spawn(run_session(
            config,
            pinned_certificate_decision(endpoint, None),
            input_rx,
            events,
        ));
        let (socket, _) = listener.accept().await.unwrap();
        // Consume the actual negotiation request; the stub never answers it.
        let mut bytes = [0; 4096];
        let count = tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                socket.readable().await.unwrap();
                match socket.try_read(&mut bytes) {
                    Ok(count) => break count,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(error) => panic!("unexpected loopback error: {error}"),
                }
            }
        })
        .await
        .unwrap();
        assert!(count > 0);
        assert!(!bytes[..count].windows(9).any(|part| part == b"test-user"));
        assert!(!bytes[..count]
            .windows(15)
            .any(|part| part == b"test-secret-not"));
        input_tx.try_send(RdpInput::Close).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), session)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(matches!(rx.recv().await, Some(RdpEvent::Closed(_))));
        let eof = tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                socket.readable().await.unwrap();
                match socket.try_read(&mut bytes) {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(error) => panic!("unexpected loopback error: {error}"),
                }
            }
        })
        .await;
        assert!(eof.is_ok());
    }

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
