//! Candidate bridge from the strict RDP session engine to the shared desktop connector contract.
//!
//! No product entry point constructs this adapter yet. Endpoint interoperability and certificate
//! UX still require the real-device gate; local backend tests only verify this bridge's behavior.

use crate::{
    run_session, user_error::user_diagnostic, RdpConfig, RdpEvent, RdpInput, MAX_FRAME_BYTES,
};
use ironrdp_tls::CertificateValidationCallback;
use screenbridge_core::{
    config::{ConnectionProtocol, ConnectionTarget, ProtocolCredentials},
    connector::{
        ConnectorCapabilities, ConnectorDisplay, ConnectorEvent, ConnectorFailure, ConnectorFrame,
        ConnectorInput, ConnectorNetworkPath, ConnectorPixelFormat, ConnectorState,
        ConnectorStatus, DesktopConnector,
    },
    signaling::NetworkPathPolicy,
};
use std::{
    collections::VecDeque,
    future::Future,
    pin::Pin,
    sync::{mpsc as sync_mpsc, Arc, Mutex},
    thread::{self, JoinHandle},
};
use tokio::sync::{mpsc, oneshot};
use zeroize::Zeroizing;

const INPUT_CAPACITY: usize = 64;
const ENGINE_EVENT_CAPACITY: usize = 1;
const STATUS_CAPACITY: usize = 4;

#[derive(Clone, Copy, Debug)]
pub struct RdpAdapterOptions {
    pub width: u16,
    pub height: u16,
}

impl Default for RdpAdapterOptions {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
        }
    }
}

type SessionFuture = Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send>>;

trait SessionBackend: Send + Sync {
    fn run(
        &self,
        config: RdpConfig,
        certificate_decision: CertificateValidationCallback,
        inputs: mpsc::Receiver<RdpInput>,
        events: mpsc::Sender<RdpEvent>,
    ) -> SessionFuture;
}

struct StrictSessionBackend;

impl SessionBackend for StrictSessionBackend {
    fn run(
        &self,
        config: RdpConfig,
        certificate_decision: CertificateValidationCallback,
        inputs: mpsc::Receiver<RdpInput>,
        events: mpsc::Sender<RdpEvent>,
    ) -> SessionFuture {
        Box::pin(run_session(config, certificate_decision, inputs, events))
    }
}

enum WorkerStatus {
    Connected {
        width: u16,
        height: u16,
        input_supported: bool,
    },
}

enum Terminal {
    Disconnected,
    Failed(ConnectorFailure),
}

#[derive(Default)]
struct SharedOutput {
    latest_frame: Option<ConnectorFrame>,
    terminal: Option<Terminal>,
}

struct Worker {
    input: mpsc::Sender<RdpInput>,
    cancel: oneshot::Sender<()>,
    statuses: sync_mpsc::Receiver<WorkerStatus>,
    output: Arc<Mutex<SharedOutput>>,
    thread: JoinHandle<()>,
}

/// Explicitly constructed candidate; does not retain credentials for reconnect or disk storage.
pub struct RdpDesktopConnector {
    options: RdpAdapterOptions,
    policy: NetworkPathPolicy,
    certificate_decision: CertificateValidationCallback,
    direct_enabled: bool,
    backend: Arc<dyn SessionBackend>,
    status: ConnectorStatus,
    worker: Option<Worker>,
    pending: VecDeque<ConnectorEvent>,
    displays: Vec<ConnectorDisplay>,
    input_supported: bool,
    pointer: (u16, u16),
}

fn failure(message: &str, retryable: bool) -> ConnectorFailure {
    ConnectorFailure {
        protocol: ConnectionProtocol::WindowsRdp,
        message: message.to_owned(),
        retryable,
    }
}

impl RdpDesktopConnector {
    /// Candidate construction only. The certificate callback must make an immediate decision
    /// from a previously confirmed endpoint policy; it must not block waiting on a UI prompt.
    /// Future cancellation cannot interrupt arbitrary synchronous callback code.
    pub fn candidate(
        options: RdpAdapterOptions,
        policy: NetworkPathPolicy,
        certificate_decision: CertificateValidationCallback,
    ) -> Result<Self, ConnectorFailure> {
        if options.width < 320
            || options.height < 240
            || usize::from(options.width) * usize::from(options.height) > MAX_FRAME_BYTES / 4
        {
            return Err(failure("RDP 候选画面尺寸无效。", false));
        }
        Ok(Self {
            options,
            policy,
            certificate_decision,
            direct_enabled: false,
            backend: Arc::new(StrictSessionBackend),
            status: ConnectorStatus::new(ConnectionProtocol::WindowsRdp),
            worker: None,
            pending: VecDeque::new(),
            displays: Vec::new(),
            input_supported: false,
            pointer: (0, 0),
        })
    }

    /// Enables an explicitly user-initiated direct RDP session (Mac↔Windows, Windows↔Windows,
    /// Mac↔Mac) while preserving strict TLS+CredSSP/NLA and endpoint-scoped certificate checks.
    pub fn direct(
        options: RdpAdapterOptions,
        policy: NetworkPathPolicy,
        certificate_decision: CertificateValidationCallback,
    ) -> Result<Self, ConnectorFailure> {
        let mut connector = Self::candidate(options, policy, certificate_decision)?;
        connector.direct_enabled = true;
        Ok(connector)
    }

    pub fn require_product_acceptance(&self) -> Result<(), ConnectorFailure> {
        if self.direct_enabled {
            return Ok(());
        }
        Err(failure(
            "RDP connector 尚未通过真实 endpoint 与桌面 viewer 验收，产品入口保持关闭。",
            false,
        ))
    }

    fn stop_worker(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.cancel.send(());
            // No shared-output lock is held during join. Cancellation drops the session future,
            // including sockets, pending event sends and the one connection's credential state.
            let _ = worker.thread.join();
        }
        self.input_supported = false;
        self.displays.clear();
        self.pointer = (0, 0);
    }

    fn fail_and_stop(&mut self, error: ConnectorFailure) -> ConnectorFailure {
        self.stop_worker();
        self.pending.clear();
        let _ = self.status.transition(ConnectorState::Failed {
            reason: error.message.clone(),
        });
        error
    }

    fn map_input(
        &self,
        input: ConnectorInput,
    ) -> Result<(Vec<RdpInput>, Option<(u16, u16)>), ConnectorFailure> {
        let invalid = || failure("RDP 输入超出当前桌面或受支持的 Set-1/鼠标范围。", false);
        let coordinate = |x: u32, y: u32| -> Result<(u16, u16), ConnectorFailure> {
            let display = self.displays.first().ok_or_else(invalid)?;
            if x >= display.width || y >= display.height {
                return Err(invalid());
            }
            Ok((
                u16::try_from(x).map_err(|_| invalid())?,
                u16::try_from(y).map_err(|_| invalid())?,
            ))
        };
        Ok(match input {
            ConnectorInput::PointerMove { x, y } => {
                let (x, y) = coordinate(x, y)?;
                (vec![RdpInput::MouseMove { x, y }], Some((x, y)))
            }
            ConnectorInput::PointerButton { button, pressed } => {
                if button > 2 {
                    return Err(invalid());
                }
                let (x, y) = self.pointer;
                (
                    vec![RdpInput::MouseButton {
                        button,
                        down: pressed,
                        x,
                        y,
                    }],
                    None,
                )
            }
            ConnectorInput::PointerWheel {
                horizontal,
                vertical,
            } => {
                if !(-256..=255).contains(&horizontal) || !(-256..=255).contains(&vertical) {
                    return Err(invalid());
                }
                let (x, y) = self.pointer;
                let mut inputs = Vec::with_capacity(2);
                if horizontal != 0 {
                    inputs.push(RdpInput::Wheel {
                        vertical: false,
                        delta: horizontal as i16,
                        x,
                        y,
                    });
                }
                if vertical != 0 {
                    inputs.push(RdpInput::Wheel {
                        vertical: true,
                        delta: vertical as i16,
                        x,
                        y,
                    });
                }
                (inputs, None)
            }
            ConnectorInput::Key { code, pressed } => {
                let code = u16::try_from(code).map_err(|_| invalid())?;
                if !matches!(code & 0xff00, 0 | 0xe000 | 0xe100)
                    || !(1..=0x7f).contains(&(code & 0xff))
                {
                    return Err(invalid());
                }
                (
                    vec![RdpInput::Key {
                        set1_scancode: code,
                        down: pressed,
                    }],
                    None,
                )
            }
        })
    }
}

impl DesktopConnector for RdpDesktopConnector {
    fn protocol(&self) -> ConnectionProtocol {
        ConnectionProtocol::WindowsRdp
    }

    fn capabilities(&self) -> ConnectorCapabilities {
        let connected = self.status.state() == &ConnectorState::Connected;
        ConnectorCapabilities {
            video_frames: true,
            mouse_input: connected && self.input_supported,
            keyboard_input: connected && self.input_supported,
            network_paths: vec![ConnectorNetworkPath::DirectEndpoint],
            ..ConnectorCapabilities::default()
        }
    }

    fn status(&self) -> &ConnectorStatus {
        &self.status
    }

    fn ensure_product_acceptance(&self) -> Result<(), ConnectorFailure> {
        self.require_product_acceptance()
    }

    fn connect(
        &mut self,
        target: &ConnectionTarget,
        credentials: &ProtocolCredentials,
    ) -> Result<(), ConnectorFailure> {
        self.validate_target(target)?;
        self.validate_network_path(self.policy)?;
        if self.worker.is_some() {
            return Err(failure("RDP 候选连接仍在进行；请先断开。", false));
        }
        let username = credentials
            .username()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| failure("请输入此 RDP 目标的账户名。", false))?;
        if username.chars().any(char::is_control)
            || credentials.password().is_empty()
            || credentials.password().chars().any(|value| value == '\0')
        {
            return Err(failure("RDP 账户凭据无效。", false));
        }
        let (domain, username) = match username.split_once('\\') {
            Some((domain, username))
                if !domain.is_empty() && !username.is_empty() && !username.contains('\\') =>
            {
                (Some(domain.to_owned()), username.to_owned())
            }
            Some(_) => return Err(failure("RDP 账户应使用有效的 DOMAIN\\user 格式。", false)),
            None => (None, username.to_owned()),
        };
        let config = RdpConfig {
            host: target.endpoint.clone(),
            port: target.effective_port(),
            username,
            domain,
            password: Zeroizing::new(credentials.password().to_owned()),
            width: self.options.width,
            height: self.options.height,
        };
        let (input, inputs) = mpsc::channel(INPUT_CAPACITY);
        let (cancel, canceled) = oneshot::channel();
        let (statuses, status_rx) = sync_mpsc::sync_channel(STATUS_CAPACITY);
        let output = Arc::new(Mutex::new(SharedOutput::default()));
        let worker_output = output.clone();
        let backend = self.backend.clone();
        let decision = self.certificate_decision.clone();
        self.pending.clear();
        self.displays.clear();
        self.input_supported = false;
        self.status.transition(ConnectorState::Connecting)?;
        let spawned = thread::Builder::new()
            .name("screenbridge-rdp-adapter".into())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                let terminal = match result {
                    Ok(runtime) => {
                        let terminal = runtime.block_on(run_worker(
                            backend,
                            config,
                            decision,
                            inputs,
                            canceled,
                            statuses,
                            &worker_output,
                        ));
                        // Tokio's blocking DNS lookup can outlive its canceled connect future.
                        // Do not make disconnect join wait indefinitely on the system resolver.
                        // The session/credentials have already been dropped; any resolver work
                        // left behind owns only its lookup arguments.
                        runtime.shutdown_background();
                        terminal
                    }
                    Err(_) => Terminal::Failed(failure("无法启动 RDP 会话执行器。", true)),
                };
                if let Ok(mut output) = worker_output.lock() {
                    output.latest_frame = None;
                    output.terminal = Some(terminal);
                }
            });
        match spawned {
            Ok(thread) => {
                self.worker = Some(Worker {
                    input,
                    cancel,
                    statuses: status_rx,
                    output,
                    thread,
                });
                self.pending
                    .push_back(ConnectorEvent::State(ConnectorState::Connecting));
                Ok(())
            }
            Err(_) => Err(self.fail_and_stop(failure("无法启动 RDP 会话线程。", true))),
        }
    }

    fn next_event(&mut self) -> Result<Option<ConnectorEvent>, ConnectorFailure> {
        if let Some(event) = self.pending.pop_front() {
            return Ok(Some(event));
        }
        let Some(worker) = self.worker.as_ref() else {
            return Ok(None);
        };
        if let Ok(WorkerStatus::Connected {
            width,
            height,
            input_supported,
        }) = worker.statuses.try_recv()
        {
            self.status.transition(ConnectorState::Connected)?;
            self.input_supported = input_supported;
            self.displays = vec![ConnectorDisplay {
                id: 0,
                name: "RDP desktop".into(),
                width: width.into(),
                height: height.into(),
                primary: true,
            }];
            self.pending
                .push_back(ConnectorEvent::Displays(self.displays.clone()));
            return Ok(Some(ConnectorEvent::State(ConnectorState::Connected)));
        }
        let (mut terminal, frame) = {
            let mut output = worker
                .output
                .lock()
                .map_err(|_| failure("RDP 输出队列不可用。", false))?;
            (output.terminal.take(), output.latest_frame.take())
        };
        if terminal.is_none() && worker.thread.is_finished() {
            // The worker can publish its terminal result between the first lock and this
            // completion check. Recheck before classifying a panic/abnormal thread exit.
            terminal = worker
                .output
                .lock()
                .ok()
                .and_then(|mut output| output.terminal.take());
            if terminal.is_none() {
                return Err(self.fail_and_stop(failure("RDP 会话线程意外结束。", true)));
            }
        }
        if let Some(terminal) = terminal {
            return match terminal {
                Terminal::Disconnected => {
                    self.stop_worker();
                    self.status.transition(ConnectorState::Disconnected)?;
                    Ok(Some(ConnectorEvent::State(ConnectorState::Disconnected)))
                }
                Terminal::Failed(error) => Err(self.fail_and_stop(error)),
            };
        }
        Ok(frame.map(ConnectorEvent::Frame))
    }

    fn send_input(&mut self, input: ConnectorInput) -> Result<(), ConnectorFailure> {
        self.validate_input(&input)?;
        if self.status.state() != &ConnectorState::Connected {
            return Err(failure("RDP 桌面尚未连接；未发送输入。", false));
        }
        let (inputs, pointer) = self.map_input(input)?;
        if inputs.is_empty() {
            return Ok(());
        }
        let sender = self
            .worker
            .as_ref()
            .ok_or_else(|| failure("RDP 会话已停止。", true))?
            .input
            .clone();
        // Reserve both wheel axes together: partial key/button/wheel delivery is not silent.
        match sender.try_reserve_many(inputs.len()) {
            Ok(permits) => {
                for (permit, input) in permits.zip(inputs) {
                    permit.send(input);
                }
            }
            Err(_) => {
                return Err(self.fail_and_stop(failure(
                    "RDP 输入队列已满或会话已结束，已停止连接；请重新连接。",
                    true,
                )))
            }
        }
        if let Some(pointer) = pointer {
            self.pointer = pointer;
        }
        Ok(())
    }

    fn displays(&self) -> &[ConnectorDisplay] {
        &self.displays
    }

    fn reconnect(&mut self) -> Result<(), ConnectorFailure> {
        Err(failure(
            "RDP 候选连接不保留重连凭据；请重新提供凭据发起连接。",
            false,
        ))
    }

    fn disconnect(&mut self) {
        self.stop_worker();
        self.pending.clear();
        let _ = self.status.transition(ConnectorState::Disconnected);
        self.pending
            .push_back(ConnectorEvent::State(ConnectorState::Disconnected));
    }
}

impl Drop for RdpDesktopConnector {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

async fn run_worker(
    backend: Arc<dyn SessionBackend>,
    config: RdpConfig,
    decision: CertificateValidationCallback,
    inputs: mpsc::Receiver<RdpInput>,
    mut canceled: oneshot::Receiver<()>,
    statuses: sync_mpsc::SyncSender<WorkerStatus>,
    output: &Arc<Mutex<SharedOutput>>,
) -> Terminal {
    let (events, mut event_rx) = mpsc::channel(ENGINE_EVENT_CAPACITY);
    let mut session = backend.run(config, decision, inputs, events);
    let mut dimensions = None;
    let mut events_open = true;
    loop {
        tokio::select! {
            _ = &mut canceled => return Terminal::Disconnected,
            event = event_rx.recv(), if events_open => {
                let Some(event) = event else {
                    events_open = false;
                    continue;
                };
                if let Err(terminal) = forward_event(event, &statuses, output, &mut dimensions) { return terminal; }
            }
            result = &mut session => {
                while let Ok(event) = event_rx.try_recv() {
                    if let Err(terminal) = forward_event(event, &statuses, output, &mut dimensions) { return terminal; }
                }
                return session_terminal(result);
            }
        }
    }
}

fn session_terminal(result: anyhow::Result<()>) -> Terminal {
    match result {
        Ok(()) => Terminal::Disconnected,
        Err(error) => {
            let diagnostic = user_diagnostic(&error);
            Terminal::Failed(failure(
                &format!(
                    "{}：{} {}",
                    diagnostic.title, diagnostic.detail, diagnostic.suggestion
                ),
                diagnostic.retryable,
            ))
        }
    }
}

fn forward_event(
    event: RdpEvent,
    statuses: &sync_mpsc::SyncSender<WorkerStatus>,
    output: &Arc<Mutex<SharedOutput>>,
    dimensions: &mut Option<(u16, u16)>,
) -> Result<(), Terminal> {
    let invalid = || Terminal::Failed(failure("RDP 返回了无效或超出内存上限的桌面画面。", false));
    match event {
        RdpEvent::Connected {
            width,
            height,
            input_supported,
        } => {
            if dimensions.is_some()
                || width == 0
                || height == 0
                || usize::from(width) * usize::from(height) > MAX_FRAME_BYTES / 4
            {
                return Err(invalid());
            }
            *dimensions = Some((width, height));
            statuses
                .try_send(WorkerStatus::Connected {
                    width,
                    height,
                    input_supported,
                })
                .map_err(|_| {
                    Terminal::Failed(failure("RDP 状态队列已满或已关闭，已停止连接。", false))
                })?;
        }
        RdpEvent::Frame {
            width,
            height,
            pixels,
        } => {
            let count = usize::from(width) * usize::from(height);
            if *dimensions != Some((width, height))
                || pixels.len() != count
                || count > MAX_FRAME_BYTES / 4
            {
                return Err(invalid());
            }
            let mut rgba = Vec::with_capacity(count * 4);
            for pixel in pixels {
                rgba.extend_from_slice(&[
                    (pixel >> 16) as u8,
                    (pixel >> 8) as u8,
                    pixel as u8,
                    255,
                ]);
            }
            let frame = ConnectorFrame {
                display_id: 0,
                width: width.into(),
                height: height.into(),
                format: ConnectorPixelFormat::Rgba8,
                stride_bytes: u32::from(width) * 4,
                captured_at_micros: 0,
                keyframe: true,
                bytes: rgba.into(),
            };
            // Full decoded frames are independent; replace an obsolete frame rather than queue
            // unbounded framebuffer copies. This is not encoded P-frame dropping.
            output.lock().map_err(|_| invalid())?.latest_frame = Some(frame);
        }
        RdpEvent::Closed(_) => return Err(Terminal::Disconnected),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_error::{RdpFailure, RdpFailureKind};
    use std::{
        sync::atomic::{AtomicBool, Ordering},
        time::{Duration, Instant},
    };

    struct FakeBackend<F>(F);

    impl<F> SessionBackend for FakeBackend<F>
    where
        F: Fn(RdpConfig, mpsc::Receiver<RdpInput>, mpsc::Sender<RdpEvent>) -> SessionFuture
            + Send
            + Sync,
    {
        fn run(
            &self,
            config: RdpConfig,
            _: CertificateValidationCallback,
            inputs: mpsc::Receiver<RdpInput>,
            events: mpsc::Sender<RdpEvent>,
        ) -> SessionFuture {
            (self.0)(config, inputs, events)
        }
    }

    struct Dropped(Arc<AtomicBool>);
    impl Drop for Dropped {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    fn target() -> ConnectionTarget {
        ConnectionTarget {
            protocol: ConnectionProtocol::WindowsRdp,
            endpoint: "rdp.example.test".into(),
            port: None,
            display_id: 0,
        }
    }

    fn credentials() -> ProtocolCredentials {
        ProtocolCredentials::new(Some("DOMAIN\\alice".into()), "candidate-test-secret".into())
    }

    fn fake(backend: impl SessionBackend + 'static) -> RdpDesktopConnector {
        let mut adapter = RdpDesktopConnector::candidate(
            RdpAdapterOptions {
                width: 320,
                height: 240,
            },
            NetworkPathPolicy::Auto,
            Arc::new(|_, _, _| false),
        )
        .unwrap();
        adapter.backend = Arc::new(backend);
        adapter
    }

    fn poll_until<T>(mut poll: impl FnMut() -> Option<T>) -> T {
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(value) = poll() {
                return value;
            }
            assert!(
                Instant::now() < until,
                "candidate adapter observation timed out"
            );
            thread::sleep(Duration::from_millis(2));
        }
    }

    fn connected(adapter: &mut RdpDesktopConnector) {
        poll_until(|| match adapter.next_event().unwrap() {
            Some(ConnectorEvent::State(ConnectorState::Connected)) => Some(()),
            _ => None,
        });
    }

    #[test]
    fn maps_real_session_contract_to_rgba_and_only_negotiated_input() {
        let seen_config = Arc::new(AtomicBool::new(false));
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let config_flag = seen_config.clone();
        let record = recorded.clone();
        let mut adapter = fake(FakeBackend(
            move |config: RdpConfig,
                  mut inputs: mpsc::Receiver<RdpInput>,
                  events: mpsc::Sender<RdpEvent>| {
                config_flag.store(
                    config.host == "rdp.example.test"
                        && config.port == 3389
                        && config.username == "alice"
                        && config.domain.as_deref() == Some("DOMAIN")
                        && config.password.as_str() == "candidate-test-secret",
                    Ordering::SeqCst,
                );
                let record = record.clone();
                Box::pin(async move {
                    events
                        .send(RdpEvent::Connected {
                            width: 320,
                            height: 240,
                            input_supported: true,
                        })
                        .await
                        .unwrap();
                    events
                        .send(RdpEvent::Frame {
                            width: 320,
                            height: 240,
                            pixels: vec![0x00123456; 320 * 240],
                        })
                        .await
                        .unwrap();
                    while let Some(input) = inputs.recv().await {
                        record.lock().unwrap().push(input);
                    }
                    Ok(())
                }) as SessionFuture
            },
        ));
        assert!(!adapter.capabilities().keyboard_input);
        adapter.connect(&target(), &credentials()).unwrap();
        connected(&mut adapter);
        let frame = poll_until(|| match adapter.next_event().unwrap() {
            Some(ConnectorEvent::Frame(frame)) => Some(frame),
            _ => None,
        });
        assert!(seen_config.load(Ordering::SeqCst));
        assert_eq!(frame.format, ConnectorPixelFormat::Rgba8);
        assert_eq!(frame.stride_bytes, 1280);
        assert_eq!(frame.captured_at_micros, 0);
        assert_eq!(&frame.bytes[..4], &[0x12, 0x34, 0x56, 255]);
        assert!(frame.keyframe);
        assert!(adapter.capabilities().keyboard_input);
        assert!(
            !adapter.capabilities().audio
                && !adapter.capabilities().files
                && !adapter.capabilities().clipboard
        );
        assert!(!adapter.capabilities().multiple_displays && !adapter.capabilities().reconnect);
        adapter
            .send_input(ConnectorInput::PointerMove { x: 5, y: 9 })
            .unwrap();
        adapter
            .send_input(ConnectorInput::PointerButton {
                button: 1,
                pressed: true,
            })
            .unwrap();
        adapter
            .send_input(ConnectorInput::Key {
                code: 0xe01d,
                pressed: false,
            })
            .unwrap();
        poll_until(|| (recorded.lock().unwrap().len() == 3).then_some(()));
        let inputs = recorded.lock().unwrap();
        assert!(matches!(&inputs[0], RdpInput::MouseMove { x: 5, y: 9 }));
        assert!(matches!(
            &inputs[1],
            RdpInput::MouseButton {
                button: 1,
                down: true,
                x: 5,
                y: 9
            }
        ));
        assert!(matches!(
            &inputs[2],
            RdpInput::Key {
                set1_scancode: 0xe01d,
                down: false
            }
        ));
        drop(inputs);
        assert!(adapter
            .send_input(ConnectorInput::PointerMove { x: 320, y: 0 })
            .is_err());
        assert!(adapter
            .send_input(ConnectorInput::Key {
                code: 0x1001,
                pressed: true
            })
            .is_err());
        assert!(adapter.reconnect().is_err());
        assert!(adapter.require_product_acceptance().is_err());
        assert!(adapter.ensure_product_acceptance().is_err());
        adapter.disconnect();
        assert_eq!(adapter.status().state(), &ConnectorState::Disconnected);
    }

    #[test]
    fn pending_and_active_sessions_cancel_without_retaining_worker_or_input() {
        for authenticated in [false, true] {
            let dropped = Arc::new(AtomicBool::new(false));
            let marker = dropped.clone();
            let started = Arc::new(AtomicBool::new(false));
            let began = started.clone();
            let mut adapter = fake(FakeBackend(
                move |_: RdpConfig, _: mpsc::Receiver<RdpInput>, events: mpsc::Sender<RdpEvent>| {
                    let guard = Dropped(marker.clone());
                    began.store(true, Ordering::SeqCst);
                    Box::pin(async move {
                        let _guard = guard;
                        if authenticated {
                            events
                                .send(RdpEvent::Connected {
                                    width: 320,
                                    height: 240,
                                    input_supported: false,
                                })
                                .await
                                .unwrap();
                        }
                        std::future::pending::<()>().await;
                        Ok(())
                    }) as SessionFuture
                },
            ));
            adapter.connect(&target(), &credentials()).unwrap();
            poll_until(|| started.load(Ordering::SeqCst).then_some(()));
            if authenticated {
                connected(&mut adapter);
            }
            assert!(adapter
                .send_input(ConnectorInput::Key {
                    code: 0x1e,
                    pressed: true
                })
                .is_err());
            adapter.disconnect();
            assert!(dropped.load(Ordering::SeqCst));
            assert!(adapter.worker.is_none());
            assert!(adapter.displays().is_empty());
        }
    }

    #[test]
    fn full_input_queue_stops_connection_instead_of_dropping_key_release() {
        let dropped = Arc::new(AtomicBool::new(false));
        let marker = dropped.clone();
        let mut adapter = fake(FakeBackend(
            move |_: RdpConfig,
                  inputs: mpsc::Receiver<RdpInput>,
                  events: mpsc::Sender<RdpEvent>| {
                let guard = Dropped(marker.clone());
                Box::pin(async move {
                    let _guard = guard;
                    let _inputs = inputs;
                    events
                        .send(RdpEvent::Connected {
                            width: 320,
                            height: 240,
                            input_supported: true,
                        })
                        .await
                        .unwrap();
                    std::future::pending::<()>().await;
                    Ok(())
                }) as SessionFuture
            },
        ));
        adapter.connect(&target(), &credentials()).unwrap();
        connected(&mut adapter);
        for _ in 0..INPUT_CAPACITY {
            adapter
                .send_input(ConnectorInput::Key {
                    code: 0x1e,
                    pressed: true,
                })
                .unwrap();
        }
        assert!(adapter
            .send_input(ConnectorInput::Key {
                code: 0x1e,
                pressed: false
            })
            .is_err());
        assert!(matches!(
            adapter.status().state(),
            ConnectorState::Failed { .. }
        ));
        assert!(dropped.load(Ordering::SeqCst));
        assert!(adapter.worker.is_none());
    }

    #[test]
    fn frame_slot_is_latest_only_and_rejects_bad_shapes_before_allocating() {
        let output = Arc::new(Mutex::new(SharedOutput::default()));
        let (statuses, _status_rx) = sync_mpsc::sync_channel(STATUS_CAPACITY);
        let mut dimensions = None;
        assert!(forward_event(
            RdpEvent::Frame {
                width: 1,
                height: 1,
                pixels: vec![0]
            },
            &statuses,
            &output,
            &mut dimensions
        )
        .is_err());
        assert!(forward_event(
            RdpEvent::Connected {
                width: 2,
                height: 1,
                input_supported: false
            },
            &statuses,
            &output,
            &mut dimensions
        )
        .is_ok());
        for color in 1..=100 {
            assert!(forward_event(
                RdpEvent::Frame {
                    width: 2,
                    height: 1,
                    pixels: vec![color; 2]
                },
                &statuses,
                &output,
                &mut dimensions
            )
            .is_ok());
        }
        let frame = output.lock().unwrap().latest_frame.take().unwrap();
        assert_eq!(&frame.bytes[..4], &[0, 0, 100, 255]);
        assert!(output.lock().unwrap().latest_frame.is_none());
        assert!(forward_event(
            RdpEvent::Frame {
                width: 2,
                height: 1,
                pixels: vec![0]
            },
            &statuses,
            &output,
            &mut dimensions
        )
        .is_err());
    }

    #[test]
    fn typed_backend_failure_is_redacted_and_stays_in_the_original_protocol() {
        let mut adapter = fake(FakeBackend(
            |_: RdpConfig, _: mpsc::Receiver<RdpInput>, _: mpsc::Sender<RdpEvent>| {
                Box::pin(async {
                    Err(anyhow::anyhow!("private-account/endpoint/secret")
                        .context(RdpFailure::new(RdpFailureKind::CredentialsRejected)))
                }) as SessionFuture
            },
        ));
        adapter.connect(&target(), &credentials()).unwrap();
        let error = poll_until(|| adapter.next_event().err());
        assert_eq!(error.protocol, ConnectionProtocol::WindowsRdp);
        assert!(error.message.contains("凭据被拒绝"));
        assert!(!error.message.contains("private-"));
        assert!(matches!(
            adapter.status().state(),
            ConnectorState::Failed { .. }
        ));
        assert_eq!(adapter.protocol(), ConnectionProtocol::WindowsRdp);
    }

    #[test]
    fn relay_invalid_target_and_missing_username_never_start_backend() {
        let called = Arc::new(AtomicBool::new(false));
        let record = called.clone();
        let mut adapter = fake(FakeBackend(
            move |_: RdpConfig, _: mpsc::Receiver<RdpInput>, _: mpsc::Sender<RdpEvent>| {
                record.store(true, Ordering::SeqCst);
                Box::pin(async { Ok(()) }) as SessionFuture
            },
        ));
        adapter.policy = NetworkPathPolicy::PreferRelay;
        assert!(adapter.connect(&target(), &credentials()).is_err());
        adapter.policy = NetworkPathPolicy::Auto;
        let mut invalid = target();
        invalid.endpoint = "rdp://alice:secret@host".into();
        assert!(adapter.connect(&invalid, &credentials()).is_err());
        assert!(adapter
            .connect(&target(), &ProtocolCredentials::new(None, "secret".into()))
            .is_err());
        assert!(!called.load(Ordering::SeqCst));
    }
}
