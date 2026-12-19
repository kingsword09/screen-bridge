use anyhow::{bail, Context as _, Result};
use screenbridge_rdp_connector::{
    pinned_certificate_decision, run_session,
    user_error::{user_diagnostic, RdpFailure, RdpFailureKind},
    RdpConfig, RdpEvent, RdpInput,
};
use std::io::{self, IsTerminal, Read};
use std::process::ExitCode;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use zeroize::Zeroizing;

fn main() -> ExitCode {
    // Read and remove inherited credentials before creating runtime worker threads. Removing
    // environment entries limits subsequent inheritance; it cannot scrub the launcher or every
    // platform/runtime copy of the original environment memory.
    let result = PocOptions::from_environment().and_then(|options| {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .context("create RDP probe runtime")?;
        runtime.block_on(run_poc(options))
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // Do not format the anyhow source chain: CredSSP/TLS errors can contain identities.
            let diagnostic = user_diagnostic(&error);
            eprintln!("{} [{}]", diagnostic.title, diagnostic.code);
            eprintln!("{}", diagnostic.detail);
            eprintln!("{}", diagnostic.suggestion);
            ExitCode::FAILURE
        }
    }
}

struct PocOptions {
    config: RdpConfig,
    trust_sha256: Option<String>,
    frame_out: Option<String>,
}

impl PocOptions {
    /// This is called by synchronous main before any worker threads exist. Remove and reject
    /// the legacy environment credential before reading the replacement from redirected stdin.
    fn from_environment() -> Result<Self> {
        reject_legacy_password_environment()?;
        let username = take_env("SCREENBRIDGE_RDP_POC_USERNAME");
        let domain = take_env("SCREENBRIDGE_RDP_POC_DOMAIN");
        let host = take_env("SCREENBRIDGE_RDP_POC_HOST");
        let port = take_env("SCREENBRIDGE_RDP_POC_PORT");
        let trust_sha256 = take_env("SCREENBRIDGE_RDP_POC_CERT_SHA256");
        let frame_out = take_env("SCREENBRIDGE_RDP_POC_FRAME_OUT");
        let host = host?.context("RDP probe host is required")?;
        let username = username?.context("RDP probe username is required")?;
        let port = port?
            .map(|value| value.parse::<u16>().context("invalid RDP probe port"))
            .transpose()?
            .unwrap_or(3389);
        let password = read_password_stdin()?;
        Ok(Self {
            config: RdpConfig {
                host,
                port,
                username,
                domain: domain?,
                password,
                width: 1280,
                height: 720,
            },
            trust_sha256: trust_sha256?,
            frame_out: frame_out?,
        })
    }
}

const MAX_PASSWORD_BYTES: usize = 4096;

fn reject_legacy_password_environment() -> Result<()> {
    let legacy = std::env::var_os("SCREENBRIDGE_RDP_POC_PASSWORD");
    std::env::remove_var("SCREENBRIDGE_RDP_POC_PASSWORD");
    if let Some(legacy) = legacy {
        drop(legacy);
        bail!(
            "RDP probe password environment variable is no longer accepted; provide it via redirected stdin"
        );
    }
    Ok(())
}

fn read_password_stdin() -> Result<Zeroizing<String>> {
    let stdin = io::stdin();
    read_password(stdin.lock(), stdin.is_terminal())
}

fn read_password(mut reader: impl Read, is_terminal: bool) -> Result<Zeroizing<String>> {
    if is_terminal {
        bail!("RDP probe password requires redirected non-TTY stdin");
    }

    // Read one byte beyond the allowed password and line ending to detect trailing data
    // without buffering an unbounded pipe. The temporary byte buffer is cleared on every exit.
    let mut bytes = Zeroizing::new(Vec::with_capacity(MAX_PASSWORD_BYTES + 2));
    reader
        .by_ref()
        .take((MAX_PASSWORD_BYTES + 3) as u64)
        .read_to_end(&mut bytes)
        .context("read RDP probe password from stdin")?;
    if bytes.len() > MAX_PASSWORD_BYTES + 2 {
        bail!("RDP probe password input is invalid or exceeds the 4096-byte limit");
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
    }
    if bytes.is_empty() {
        bail!("RDP probe password is required on redirected stdin");
    }
    if bytes.len() > MAX_PASSWORD_BYTES || bytes.contains(&b'\n') || bytes.contains(&b'\r') {
        bail!("RDP probe password input is invalid or exceeds the 4096-byte limit");
    }
    let password = std::str::from_utf8(&bytes).context("RDP probe password input must be UTF-8")?;
    Ok(Zeroizing::new(password.to_owned()))
}

fn take_env(name: &str) -> Result<Option<String>> {
    let value = std::env::var(name);
    std::env::remove_var(name);
    match value {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => bail!("RDP probe setting is not valid UTF-8"),
    }
}

async fn run_poc(options: PocOptions) -> Result<()> {
    let PocOptions {
        config,
        trust_sha256,
        frame_out,
    } = options;
    let (input_tx, input_rx) = mpsc::channel(64);
    let (event_tx, event_rx) = mpsc::channel(8);
    let certificate_decision = pinned_certificate_decision(config.endpoint(), trust_sha256);
    let session = tokio::spawn(run_session(
        config,
        certificate_decision,
        input_rx,
        event_tx,
    ));
    observe_owned_session(
        session,
        input_tx,
        event_rx,
        frame_out,
        Duration::from_secs(30),
        Duration::from_secs(2),
    )
    .await
}

/// A JoinHandle normally detaches when dropped. Own it explicitly so every early return and
/// cancellation also cancels the transport and its credential-bearing connector state.
struct OwnedSession(Option<JoinHandle<Result<()>>>);

impl Drop for OwnedSession {
    fn drop(&mut self) {
        if let Some(session) = &self.0 {
            session.abort();
        }
    }
}

impl OwnedSession {
    async fn cancel(&mut self) {
        if let Some(session) = self.0.take() {
            session.abort();
            let _ = session.await;
        }
    }

    async fn finish(&mut self, limit: Duration) -> Result<()> {
        let session = self.0.as_mut().context("RDP probe session already ended")?;
        match tokio::time::timeout(limit, session).await {
            Ok(result) => {
                self.0.take();
                result.context("join RDP session task")?
            }
            Err(_) => {
                self.cancel().await;
                Err(RdpFailure::new(RdpFailureKind::ProtocolError).into())
            }
        }
    }
}

enum Observation {
    Frame,
    SessionEnded,
}

fn observe_owned_session(
    session: JoinHandle<Result<()>>,
    input_tx: mpsc::Sender<RdpInput>,
    mut event_rx: mpsc::Receiver<RdpEvent>,
    frame_out: Option<String>,
    receive_limit: Duration,
    shutdown_limit: Duration,
) -> impl std::future::Future<Output = Result<()>> {
    // Construct the guard before returning the future: an owner cancelled before its very
    // first poll must abort too, rather than dropping an unwrapped, detaching JoinHandle.
    let mut session = OwnedSession(Some(session));
    async move {
        match observe_frames(&input_tx, &mut event_rx, frame_out, receive_limit).await {
            Ok(Observation::Frame) => {
                let _ = input_tx.try_send(RdpInput::Close);
                session.finish(shutdown_limit).await
            }
            Ok(Observation::SessionEnded) => {
                // Preserve an authentication/certificate diagnosis when its event channel closes.
                session.finish(shutdown_limit).await?;
                Err(RdpFailure::new(RdpFailureKind::SessionDisconnected).into())
            }
            Err(error) => {
                // Wait for async cancellation before returning: drop alone only schedules abort.
                session.cancel().await;
                Err(error)
            }
        }
    }
}

async fn observe_frames(
    input_tx: &mpsc::Sender<RdpInput>,
    event_rx: &mut mpsc::Receiver<RdpEvent>,
    frame_out: Option<String>,
    receive_limit: Duration,
) -> Result<Observation> {
    let deadline = tokio::time::Instant::now() + receive_limit;
    let mut connected = false;
    while tokio::time::Instant::now() < deadline {
        let timeout = deadline.saturating_duration_since(tokio::time::Instant::now());
        let event = match tokio::time::timeout(timeout, event_rx.recv()).await {
            Ok(Some(event)) => event,
            Ok(None) => return Ok(Observation::SessionEnded),
            Err(_) => {
                return Err(RdpFailure::new(RdpFailureKind::ProtocolError).into());
            }
        };
        match event {
            RdpEvent::Connected {
                width,
                height,
                input_supported,
            } => {
                connected = true;
                eprintln!("RDP CredSSP/NLA 已连接：{width}×{height}");
                if !input_supported {
                    return Err(RdpFailure::new(RdpFailureKind::InputUnsupported).into());
                }
                input_tx.try_send(RdpInput::MouseMove {
                    x: width / 2,
                    y: height / 2,
                })?;
                // A balanced, non-printing modifier press/release exercises keyboard input
                // without typing text into the test endpoint's active application.
                input_tx.try_send(RdpInput::Key {
                    set1_scancode: 0x2A,
                    down: true,
                })?;
                input_tx.try_send(RdpInput::Key {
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
                if let Some(path) = &frame_out {
                    write_ppm(path, width, height, &pixels)?;
                    eprintln!("首帧已写入操作员指定的本机文件");
                }
                eprintln!(
                    "received first RDP frame: {width}x{height}, {} pixels",
                    pixels.len()
                );
                return Ok(Observation::Frame);
            }
            RdpEvent::Closed(_) => {
                return Err(RdpFailure::new(RdpFailureKind::SessionDisconnected).into());
            }
        }
    }

    Err(RdpFailure::new(RdpFailureKind::ProtocolError).into())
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use tokio::sync::oneshot;

    struct Dropped(Option<oneshot::Sender<()>>);

    impl Drop for Dropped {
        fn drop(&mut self) {
            if let Some(notify) = self.0.take() {
                let _ = notify.send(());
            }
        }
    }

    async fn drop_observed(receiver: oneshot::Receiver<()>) {
        tokio::time::timeout(Duration::from_secs(1), receiver)
            .await
            .expect("session resources stayed live after exit")
            .expect("session drop signal disappeared");
    }

    #[tokio::test]
    async fn invalid_frame_early_exit_cancels_and_joins_session() {
        let (drop_tx, drop_rx) = oneshot::channel();
        let (events, event_rx) = mpsc::channel(8);
        let (input_tx, _inputs) = mpsc::channel(64);
        let task = tokio::spawn(async move {
            let _resources = Dropped(Some(drop_tx));
            events
                .send(RdpEvent::Frame {
                    width: 1,
                    height: 1,
                    pixels: vec![],
                })
                .await
                .unwrap();
            std::future::pending::<Result<()>>().await
        });
        assert!(observe_owned_session(
            task,
            input_tx,
            event_rx,
            None,
            Duration::from_secs(1),
            Duration::from_millis(10)
        )
        .await
        .is_err());
        drop_observed(drop_rx).await;
    }

    #[tokio::test]
    async fn receive_deadline_cancels_task_and_releases_held_resources() {
        let (drop_tx, drop_rx) = oneshot::channel();
        let (events, event_rx) = mpsc::channel(8);
        let (input_tx, _inputs) = mpsc::channel(64);
        let task = tokio::spawn(async move {
            let _resources = Dropped(Some(drop_tx));
            let _events = events;
            std::future::pending::<Result<()>>().await
        });
        assert!(observe_owned_session(
            task,
            input_tx,
            event_rx,
            None,
            Duration::from_millis(10),
            Duration::from_millis(10)
        )
        .await
        .is_err());
        drop_observed(drop_rx).await;
    }

    #[tokio::test]
    async fn successful_frame_cannot_leave_an_unbounded_shutdown_join() {
        let (drop_tx, drop_rx) = oneshot::channel();
        let (events, event_rx) = mpsc::channel(8);
        let (input_tx, _inputs) = mpsc::channel(64);
        let task = tokio::spawn(async move {
            let _resources = Dropped(Some(drop_tx));
            events
                .send(RdpEvent::Connected {
                    width: 1,
                    height: 1,
                    input_supported: true,
                })
                .await
                .unwrap();
            events
                .send(RdpEvent::Frame {
                    width: 1,
                    height: 1,
                    pixels: vec![0],
                })
                .await
                .unwrap();
            std::future::pending::<Result<()>>().await
        });
        let observed = tokio::time::timeout(
            Duration::from_secs(1),
            observe_owned_session(
                task,
                input_tx,
                event_rx,
                None,
                Duration::from_secs(1),
                Duration::from_millis(10),
            ),
        )
        .await;
        assert!(observed.expect("graceful shutdown was unbounded").is_err());
        drop_observed(drop_rx).await;
    }

    #[tokio::test]
    async fn cancellation_of_probe_owner_aborts_its_transport_task() {
        let (drop_tx, drop_rx) = oneshot::channel();
        let (started_tx, started_rx) = oneshot::channel();
        let (events, event_rx) = mpsc::channel(8);
        let (input_tx, _inputs) = mpsc::channel(64);
        let task = tokio::spawn(async move {
            let _resources = Dropped(Some(drop_tx));
            let _events = events;
            let _ = started_tx.send(());
            std::future::pending::<Result<()>>().await
        });
        let owner = tokio::spawn(observe_owned_session(
            task,
            input_tx,
            event_rx,
            None,
            Duration::from_secs(60),
            Duration::from_secs(2),
        ));
        started_rx.await.unwrap();
        tokio::task::yield_now().await;
        owner.abort();
        let _ = owner.await;
        drop_observed(drop_rx).await;
    }

    #[tokio::test]
    async fn dropping_unpolled_probe_future_does_not_detach_transport() {
        let (drop_tx, drop_rx) = oneshot::channel();
        let (started_tx, started_rx) = oneshot::channel();
        let (events, event_rx) = mpsc::channel(8);
        let (input_tx, _inputs) = mpsc::channel(64);
        let task = tokio::spawn(async move {
            let _resources = Dropped(Some(drop_tx));
            let _events = events;
            let _ = started_tx.send(());
            std::future::pending::<Result<()>>().await
        });
        started_rx.await.unwrap();
        let future = observe_owned_session(
            task,
            input_tx,
            event_rx,
            None,
            Duration::from_secs(60),
            Duration::from_secs(2),
        );
        drop(future);
        drop_observed(drop_rx).await;
    }

    #[tokio::test]
    async fn ended_session_preserves_typed_authentication_error() {
        let (events, event_rx) = mpsc::channel(1);
        let (input_tx, _inputs) = mpsc::channel(64);
        let task = tokio::spawn(async move {
            drop(events);
            Err(RdpFailure::new(RdpFailureKind::CredentialsRejected).into())
        });
        let error = observe_owned_session(
            task,
            input_tx,
            event_rx,
            None,
            Duration::from_secs(1),
            Duration::from_millis(10),
        )
        .await
        .unwrap_err();
        assert_eq!(user_diagnostic(&error).code, "rdp_credentials_rejected");
    }

    #[test]
    fn redirected_password_accepts_optional_line_ending_and_preserves_spaces() {
        let password = read_password(Cursor::new(b"  private password  \r\n"), false).unwrap();
        assert_eq!(&*password, "  private password  ");
        let max = vec![b'x'; MAX_PASSWORD_BYTES];
        assert_eq!(
            read_password(Cursor::new(max.clone()), false)
                .unwrap()
                .len(),
            MAX_PASSWORD_BYTES
        );
        let mut max_line = max.clone();
        max_line.extend_from_slice(b"\r\n");
        assert_eq!(
            read_password(Cursor::new(max_line), false).unwrap().len(),
            MAX_PASSWORD_BYTES
        );
        let mut trailing = max;
        trailing.extend_from_slice(b"\r\nextra");
        assert!(read_password(Cursor::new(trailing), false).is_err());
    }

    #[test]
    fn password_reader_rejects_terminal_empty_invalid_and_oversized_input() {
        assert!(read_password(Cursor::new(b"private"), true).is_err());
        assert!(read_password(Cursor::new(b""), false).is_err());
        assert!(read_password(Cursor::new([0xff]), false).is_err());
        assert!(read_password(Cursor::new(vec![b'x'; MAX_PASSWORD_BYTES + 1]), false).is_err());
    }
}
