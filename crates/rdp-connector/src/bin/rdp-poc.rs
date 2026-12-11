use anyhow::{bail, Context as _, Result};
use screenbridge_rdp_connector::{
    pinned_certificate_decision, run_session, RdpConfig, RdpEvent, RdpInput,
};
use std::time::Duration;
use tokio::sync::mpsc;
use zeroize::Zeroizing;

#[tokio::main]
async fn main() -> Result<()> {
    let host = env_required("SCREENBRIDGE_RDP_POC_HOST")?;
    let username = env_required("SCREENBRIDGE_RDP_POC_USERNAME")?;
    let password = Zeroizing::new(env_required("SCREENBRIDGE_RDP_POC_PASSWORD")?);
    let port = std::env::var("SCREENBRIDGE_RDP_POC_PORT")
        .ok()
        .map(|value| {
            value
                .parse::<u16>()
                .context("invalid SCREENBRIDGE_RDP_POC_PORT")
        })
        .transpose()?
        .unwrap_or(3389);
    let trust_sha256 = std::env::var("SCREENBRIDGE_RDP_POC_CERT_SHA256").ok();

    let config = RdpConfig {
        host,
        port,
        username,
        domain: std::env::var("SCREENBRIDGE_RDP_POC_DOMAIN").ok(),
        password,
        width: 1280,
        height: 720,
    };
    let endpoint = config.endpoint();
    let (input_tx, input_rx) = mpsc::unbounded_channel();
    let (event_tx, mut event_rx) = mpsc::channel(8);
    let certificate_decision = pinned_certificate_decision(trust_sha256);
    let session = tokio::spawn(run_session(
        config,
        certificate_decision,
        input_rx,
        event_tx,
    ));

    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    let mut connected = false;
    let mut got_frame = false;
    while tokio::time::Instant::now() < deadline {
        let timeout = deadline.saturating_duration_since(tokio::time::Instant::now());
        let event = tokio::time::timeout(timeout, event_rx.recv())
            .await
            .context("timed out waiting for the RDP server")?
            .ok_or_else(|| anyhow::anyhow!("RDP connector ended without an event"))?;
        match event {
            RdpEvent::Connected { width, height } => {
                connected = true;
                eprintln!("RDP CredSSP/NLA connected to {endpoint} at {width}x{height}");
                input_tx.send(RdpInput::MouseMove {
                    x: width / 2,
                    y: height / 2,
                })?;
                // A balanced, non-printing modifier press/release exercises keyboard input
                // without typing text into the test endpoint's active application.
                input_tx.send(RdpInput::Key {
                    set1_scancode: 0x2A,
                    down: true,
                })?;
                input_tx.send(RdpInput::Key {
                    set1_scancode: 0x2A,
                    down: false,
                })?;
            }
            RdpEvent::Frame {
                width,
                height,
                pixels,
            } => {
                if !connected {
                    bail!("RDP framebuffer arrived before the connected event");
                }
                if pixels.len() != usize::from(width) * usize::from(height) {
                    bail!("RDP framebuffer dimensions do not match its pixel buffer");
                }
                if let Ok(path) = std::env::var("SCREENBRIDGE_RDP_POC_FRAME_OUT") {
                    write_ppm(&path, width, height, &pixels)?;
                    eprintln!("saved first RDP frame to {path}");
                }
                eprintln!(
                    "received first RDP frame: {width}x{height}, {} pixels",
                    pixels.len()
                );
                got_frame = true;
                break;
            }
            RdpEvent::Closed(reason) => {
                bail!("RDP connection closed before a framebuffer: {reason}")
            }
        }
    }

    if !got_frame {
        bail!("RDP endpoint did not send a framebuffer within 30 seconds");
    }
    let _ = input_tx.send(RdpInput::Close);
    session.await.context("join RDP session task")??;
    Ok(())
}

fn env_required(name: &str) -> Result<String> {
    std::env::var(name).with_context(|| {
        format!(
            "{name} must be set; credentials are read from environment, not command-line arguments"
        )
    })
}

fn write_ppm(path: &str, width: u16, height: u16, pixels: &[u32]) -> Result<()> {
    let mut bytes = format!("P6\n{width} {height}\n255\n").into_bytes();
    bytes.reserve(pixels.len() * 3);
    for pixel in pixels {
        let [_, red, green, blue] = pixel.to_be_bytes();
        bytes.extend_from_slice(&[red, green, blue]);
    }
    std::fs::write(path, bytes).with_context(|| format!("write RDP frame to {path}"))
}
