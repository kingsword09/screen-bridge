//! Candidate connector viewer pump. Product entry points remain gated elsewhere.
//!
//! The worker exclusively owns the connector. Its connect/next_event/send_input/disconnect
//! methods must return promptly; next_event is polled nonblocking. In particular, synchronous
//! certificate callbacks must use an existing endpoint decision rather than wait for a UI.
//! The trait cannot cancel an arbitrary blocking implementation from another thread.

use screenbridge_core::{
    config::{ConnectionProtocol, ConnectionTarget, ProtocolCredentials},
    connector::{
        ConnectorCapabilities, ConnectorDisplay, ConnectorEvent, ConnectorFailure, ConnectorFrame,
        ConnectorInput, ConnectorPixelFormat, ConnectorState, ConnectorStatus, DesktopConnector,
    },
};
use std::{
    collections::BTreeSet,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
        Arc, Mutex, MutexGuard,
    },
    thread::{self, JoinHandle, Thread},
    time::Duration,
};

pub const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;
const INPUT_CAPACITY: usize = 64;
const MAX_TRACKED_KEYS: usize = 512;
const MAX_TRACKED_BUTTONS: usize = 32;
const MAX_DISPLAYS: usize = 64;
const EVENTS_PER_TURN: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectorViewerSnapshot {
    pub protocol: ConnectionProtocol,
    pub state: ConnectorState,
    pub capabilities: ConnectorCapabilities,
    pub displays: Vec<ConnectorDisplay>,
    /// The first terminal failure survives connector teardown and never shares the frame slot.
    pub terminal_reason: Option<ConnectorFailure>,
}

struct Shared {
    snapshot: Mutex<ConnectorViewerSnapshot>,
    latest_frame: Mutex<Option<ConnectorFrame>>,
    canceled: AtomicBool,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn failure(protocol: ConnectionProtocol, message: &str) -> ConnectorFailure {
    ConnectorFailure {
        protocol,
        message: message.to_owned(),
        retryable: false,
    }
}

impl Shared {
    fn fail(&self, mut error: ConnectorFailure) {
        let mut snapshot = lock(&self.snapshot);
        if error.protocol != snapshot.protocol {
            error = failure(
                snapshot.protocol,
                "兼容协议错误身份不一致，已停止原协议连接。",
            );
        }
        if snapshot.terminal_reason.is_none() {
            snapshot.state = ConnectorState::Failed {
                reason: error.message.clone(),
            };
            snapshot.terminal_reason = Some(error);
        }
        self.canceled.store(true, Ordering::Release);
        drop(snapshot);
        lock(&self.latest_frame).take();
    }

    fn unavailable(&self) -> ConnectorFailure {
        let snapshot = lock(&self.snapshot);
        snapshot.terminal_reason.clone().unwrap_or_else(|| {
            failure(
                snapshot.protocol,
                "兼容协议候选会话已停止；请重新提供凭据建立连接。",
            )
        })
    }
}

#[derive(Debug)]
enum Command {
    Input(ConnectorInput),
    FocusLost,
}

/// A lightweight nonblocking handle for native callbacks. It never owns the connector,
/// credentials, a session mutex or an unbounded command queue.
#[derive(Clone)]
pub struct ConnectorViewerInput {
    sender: SyncSender<Command>,
    shared: Arc<Shared>,
    worker: Thread,
}

impl ConnectorViewerInput {
    pub fn send_input(&self, input: ConnectorInput) -> Result<(), ConnectorFailure> {
        if self.shared.canceled.load(Ordering::Acquire) {
            return Err(self.shared.unavailable());
        }
        {
            let snapshot = lock(&self.shared.snapshot);
            if snapshot.state != ConnectorState::Connected {
                return Err(failure(
                    snapshot.protocol,
                    "兼容协议桌面尚未连接；未发送输入。",
                ));
            }
            snapshot
                .capabilities
                .require(snapshot.protocol, input.required_feature())?;
        }
        self.enqueue(Command::Input(input))
    }

    pub fn focus_lost(&self) -> Result<(), ConnectorFailure> {
        // A closed remote connection cannot have keys released. Keep its existing failure
        // visible and let teardown clear the worker's tracking instead of manufacturing one.
        if self.shared.canceled.load(Ordering::Acquire)
            || lock(&self.shared.snapshot).state != ConnectorState::Connected
        {
            return Ok(());
        }
        self.enqueue(Command::FocusLost)
    }

    /// Native close callbacks request cancellation only; the owning session joins off the UI.
    pub fn request_disconnect(&self) {
        self.shared.canceled.store(true, Ordering::Release);
        lock(&self.shared.latest_frame).take();
        self.worker.unpark();
    }

    fn enqueue(&self, command: Command) -> Result<(), ConnectorFailure> {
        if self.shared.canceled.load(Ordering::Acquire) {
            return Err(self.shared.unavailable());
        }
        match self.sender.try_send(command) {
            Ok(()) => {
                self.worker.unpark();
                Ok(())
            }
            Err(error) => {
                let protocol = lock(&self.shared.snapshot).protocol;
                let message = match error {
                    TrySendError::Full(_) => "兼容协议输入队列已满，已关闭会话以避免遗失按键释放。",
                    TrySendError::Disconnected(_) => "兼容协议执行线程已停止；未发送输入。",
                };
                let error = failure(protocol, message);
                self.shared.fail(error.clone());
                self.worker.unpark();
                Err(error)
            }
        }
    }
}

pub struct ConnectorViewerSession {
    input: ConnectorViewerInput,
    worker: Option<JoinHandle<()>>,
}

impl ConnectorViewerSession {
    pub fn candidate(
        mut connector: Box<dyn DesktopConnector>,
        target: ConnectionTarget,
        credentials: ProtocolCredentials,
    ) -> Result<Self, ConnectorFailure> {
        connector.validate_target(&target)?;
        let protocol = connector.protocol();
        if connector.status().protocol() != protocol {
            return Err(failure(protocol, "兼容协议状态身份不一致；未启动连接。"));
        }
        connector.ensure_product_acceptance()?;
        let shared = Arc::new(Shared {
            snapshot: Mutex::new(ConnectorViewerSnapshot {
                protocol,
                state: ConnectorState::Connecting,
                capabilities: connector.capabilities(),
                displays: Vec::new(),
                terminal_reason: None,
            }),
            latest_frame: Mutex::new(None),
            canceled: AtomicBool::new(false),
        });
        let (sender, receiver) = mpsc::sync_channel(INPUT_CAPACITY);
        let worker_shared = shared.clone();
        let worker = thread::Builder::new()
            .name("screenbridge-connector-viewer".into())
            .spawn(move || {
                // This is the only credential owner outside the connector's protocol handshake.
                // No retry closure, input handle or snapshot can retain it after connect returns.
                let mut held = HeldInputs::default();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let connected = connector.connect(&target, &credentials);
                    drop(credentials);
                    connected
                        .and_then(|()| pump(&mut *connector, &receiver, &worker_shared, &mut held))
                }));
                match result {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => worker_shared.fail(error),
                    Err(_) => worker_shared.fail(failure(protocol, "兼容协议执行线程异常结束。")),
                }
                let released = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    held.release(&mut *connector)
                }));
                match released {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => worker_shared.fail(error),
                    Err(_) => worker_shared
                        .fail(failure(protocol, "兼容协议无法完成输入释放，已停止连接。")),
                }
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| connector.disconnect()))
                    .is_err()
                {
                    worker_shared.fail(failure(protocol, "兼容协议清理失败，执行线程已结束。"));
                }
                let capabilities = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    connector.capabilities()
                }));
                if capabilities.is_err() {
                    worker_shared.fail(failure(protocol, "兼容协议清理后的能力状态不可用。"));
                }
                lock(&worker_shared.latest_frame).take();
                let mut snapshot = lock(&worker_shared.snapshot);
                if snapshot.terminal_reason.is_none() {
                    snapshot.state = ConnectorState::Disconnected;
                }
                snapshot.capabilities = capabilities.unwrap_or_default();
                snapshot.displays.clear();
                worker_shared.canceled.store(true, Ordering::Release);
            })
            .map_err(|_| failure(protocol, "无法启动兼容协议候选执行线程。"))?;
        let input = ConnectorViewerInput {
            sender,
            shared,
            worker: worker.thread().clone(),
        };
        Ok(Self {
            input,
            worker: Some(worker),
        })
    }

    pub fn handle(&self) -> ConnectorViewerInput {
        self.input.clone()
    }

    pub fn snapshot(&self) -> ConnectorViewerSnapshot {
        lock(&self.input.shared.snapshot).clone()
    }

    pub fn take_frame(&self) -> Option<ConnectorFrame> {
        let snapshot = lock(&self.input.shared.snapshot);
        if snapshot.state != ConnectorState::Connected || !snapshot.capabilities.video_frames {
            lock(&self.input.shared.latest_frame).take();
            return None;
        }
        lock(&self.input.shared.latest_frame).take()
    }

    pub fn send_input(&self, input: ConnectorInput) -> Result<(), ConnectorFailure> {
        self.input.send_input(input)
    }

    pub fn focus_lost(&self) -> Result<(), ConnectorFailure> {
        self.input.focus_lost()
    }

    pub fn disconnect(&mut self) {
        self.input.request_disconnect();
        if let Some(worker) = self.worker.take() {
            if worker.join().is_err() {
                let protocol = lock(&self.input.shared.snapshot).protocol;
                self.input
                    .shared
                    .fail(failure(protocol, "兼容协议执行线程异常结束。"));
            }
        }
        lock(&self.input.shared.latest_frame).take();
    }
}

impl Drop for ConnectorViewerSession {
    fn drop(&mut self) {
        self.disconnect();
    }
}

fn validate_frame(
    protocol: ConnectionProtocol,
    frame: &ConnectorFrame,
) -> Result<(), ConnectorFailure> {
    let invalid = || {
        failure(
            protocol,
            "兼容协议返回无效或超过64MiB上限的RGBA画面，已停止连接。",
        )
    };
    if frame.format != ConnectorPixelFormat::Rgba8 || frame.width == 0 || frame.height == 0 {
        return Err(invalid());
    }
    let minimum_stride = frame.width.checked_mul(4).ok_or_else(invalid)?;
    if frame.stride_bytes < minimum_stride {
        return Err(invalid());
    }
    let stride = usize::try_from(frame.stride_bytes).map_err(|_| invalid())?;
    let height = usize::try_from(frame.height).map_err(|_| invalid())?;
    let length = stride.checked_mul(height).ok_or_else(invalid)?;
    if length > MAX_FRAME_BYTES || length != frame.bytes.len() {
        return Err(invalid());
    }
    Ok(())
}

#[derive(Default)]
struct HeldInputs {
    keys: BTreeSet<u32>,
    buttons: BTreeSet<u8>,
}

impl HeldInputs {
    fn record(
        &mut self,
        input: &ConnectorInput,
        protocol: ConnectionProtocol,
    ) -> Result<(), ConnectorFailure> {
        match *input {
            ConnectorInput::Key { code, pressed } => {
                if pressed {
                    self.keys.insert(code);
                } else {
                    self.keys.remove(&code);
                }
            }
            ConnectorInput::PointerButton { button, pressed } => {
                if pressed {
                    self.buttons.insert(button);
                } else {
                    self.buttons.remove(&button);
                }
            }
            _ => {}
        }
        if self.keys.len() > MAX_TRACKED_KEYS || self.buttons.len() > MAX_TRACKED_BUTTONS {
            return Err(failure(protocol, "兼容协议输入状态超过上限，已停止连接。"));
        }
        Ok(())
    }

    fn release(&mut self, connector: &mut dyn DesktopConnector) -> Result<(), ConnectorFailure> {
        if self.keys.is_empty() && self.buttons.is_empty() {
            return Ok(());
        }
        let protocol = connector.protocol();
        if connector.status().state() != &ConnectorState::Connected {
            self.keys.clear();
            self.buttons.clear();
            return Ok(());
        }
        for code in self.keys.clone() {
            let input = ConnectorInput::Key {
                code,
                pressed: false,
            };
            connector
                .capabilities()
                .require(protocol, input.required_feature())?;
            connector.send_input(input)?;
            self.keys.remove(&code);
        }
        for button in self.buttons.clone() {
            let input = ConnectorInput::PointerButton {
                button,
                pressed: false,
            };
            connector
                .capabilities()
                .require(protocol, input.required_feature())?;
            connector.send_input(input)?;
            self.buttons.remove(&button);
        }
        Ok(())
    }

    fn ensure_capabilities(
        &self,
        caps: &ConnectorCapabilities,
        protocol: ConnectionProtocol,
    ) -> Result<(), ConnectorFailure> {
        if (!self.keys.is_empty() && !caps.keyboard_input)
            || (!self.buttons.is_empty() && !caps.mouse_input)
        {
            Err(failure(
                protocol,
                "兼容协议撤销了活动输入能力，无法确认按键释放，已断开会话。",
            ))
        } else {
            Ok(())
        }
    }
}

fn refresh(
    connector: &dyn DesktopConnector,
    shared: &Shared,
    held: &HeldInputs,
) -> Result<bool, ConnectorFailure> {
    let protocol = connector.protocol();
    if connector.status().protocol() != protocol || lock(&shared.snapshot).protocol != protocol {
        return Err(failure(
            protocol,
            "兼容协议执行期间身份发生变化，已停止连接。",
        ));
    }
    let capabilities = connector.capabilities();
    let state = connector.status().state().clone();
    if state == ConnectorState::Connected {
        held.ensure_capabilities(&capabilities, protocol)?;
    }
    let mut snapshot = lock(&shared.snapshot);
    if shared.canceled.load(Ordering::Acquire) {
        return Ok(false);
    }
    snapshot.capabilities = capabilities;
    snapshot.state = state.clone();
    if !matches!(state, ConnectorState::Connected) || !snapshot.capabilities.video_frames {
        lock(&shared.latest_frame).take();
    }
    match state {
        ConnectorState::Failed { reason } => {
            drop(snapshot);
            shared.fail(failure(protocol, &reason));
            Ok(false)
        }
        ConnectorState::Disconnected => Ok(false),
        _ => Ok(true),
    }
}

fn pump(
    connector: &mut dyn DesktopConnector,
    receiver: &Receiver<Command>,
    shared: &Shared,
    held: &mut HeldInputs,
) -> Result<(), ConnectorFailure> {
    let protocol = connector.protocol();
    let mut status = ConnectorStatus::new(protocol);
    status.transition(ConnectorState::Connecting)?;
    if !refresh(connector, shared, held)? {
        return Ok(());
    }
    status.transition(connector.status().state().clone())?;
    while !shared.canceled.load(Ordering::Acquire) {
        let mut worked = false;
        for _ in 0..INPUT_CAPACITY {
            if shared.canceled.load(Ordering::Acquire) {
                break;
            }
            match receiver.try_recv() {
                Ok(Command::FocusLost) => {
                    worked = true;
                    held.release(connector)?;
                }
                Ok(Command::Input(input)) => {
                    worked = true;
                    if !refresh(connector, shared, held)? {
                        return Ok(());
                    }
                    if connector.status().state() != &ConnectorState::Connected {
                        return Err(failure(protocol, "兼容协议桌面未连接，已停止待发送输入。"));
                    }
                    connector
                        .capabilities()
                        .require(protocol, input.required_feature())?;
                    connector.send_input(input.clone())?;
                    held.record(&input, protocol)?;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        for _ in 0..EVENTS_PER_TURN {
            if shared.canceled.load(Ordering::Acquire) {
                break;
            }
            let event = connector.next_event()?;
            if !refresh(connector, shared, held)? {
                return Ok(());
            }
            status.transition(connector.status().state().clone())?;
            let Some(event) = event else {
                break;
            };
            worked = true;
            match event {
                ConnectorEvent::State(next) => {
                    status.transition(next.clone())?;
                    if next != *connector.status().state() {
                        return Err(failure(
                            protocol,
                            "兼容协议事件与连接状态不一致，已停止连接。",
                        ));
                    }
                }
                ConnectorEvent::Frame(frame) => {
                    let snapshot = lock(&shared.snapshot);
                    if snapshot.state != ConnectorState::Connected
                        || !snapshot.capabilities.video_frames
                    {
                        return Err(failure(
                            protocol,
                            "兼容协议在未连接或未支持视频时返回画面，已停止连接。",
                        ));
                    }
                    validate_frame(protocol, &frame)?;
                    if !shared.canceled.load(Ordering::Acquire) {
                        *lock(&shared.latest_frame) = Some(frame);
                    }
                }
                ConnectorEvent::Displays(displays) => {
                    if displays.len() > MAX_DISPLAYS
                        || displays.iter().any(|display| {
                            display.name.len() > 256 || display.width == 0 || display.height == 0
                        })
                    {
                        return Err(failure(protocol, "兼容协议显示器元数据无效或超过上限。"));
                    }
                    lock(&shared.snapshot).displays = displays;
                }
            }
        }
        if !worked {
            thread::park_timeout(Duration::from_millis(2));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::VecDeque, sync::mpsc::Sender, time::Instant};

    struct Fake {
        status: ConnectorStatus,
        caps: ConnectorCapabilities,
        events: VecDeque<ConnectorEvent>,
        inputs: Arc<Mutex<Vec<ConnectorInput>>>,
        disconnected: Arc<AtomicBool>,
        dropped: Option<Sender<()>>,
        poll_started: Option<Sender<()>>,
        fail_release: bool,
        lose_keyboard: bool,
        product_accepted: bool,
    }

    fn caps() -> ConnectorCapabilities {
        ConnectorCapabilities {
            video_frames: true,
            mouse_input: true,
            keyboard_input: true,
            ..ConnectorCapabilities::default()
        }
    }

    fn fake() -> Fake {
        Fake {
            status: ConnectorStatus::new(ConnectionProtocol::WindowsRdp),
            caps: caps(),
            events: VecDeque::new(),
            inputs: Arc::new(Mutex::new(Vec::new())),
            disconnected: Arc::new(AtomicBool::new(false)),
            dropped: None,
            poll_started: None,
            fail_release: false,
            lose_keyboard: false,
            product_accepted: true,
        }
    }

    impl DesktopConnector for Fake {
        fn protocol(&self) -> ConnectionProtocol {
            self.status.protocol()
        }
        fn capabilities(&self) -> ConnectorCapabilities {
            self.caps.clone()
        }
        fn status(&self) -> &ConnectorStatus {
            &self.status
        }
        fn ensure_product_acceptance(&self) -> Result<(), ConnectorFailure> {
            if self.product_accepted {
                // Explicitly test-only: this fake never creates a real product session.
                Ok(())
            } else {
                Err(failure(self.protocol(), "fake product gate closed"))
            }
        }
        fn connect(
            &mut self,
            target: &ConnectionTarget,
            credentials: &ProtocolCredentials,
        ) -> Result<(), ConnectorFailure> {
            self.validate_target(target)?;
            assert_eq!(credentials.username(), Some("candidate-user"));
            self.status.transition(ConnectorState::Connecting)?;
            self.status.transition(ConnectorState::Connected)
        }
        fn next_event(&mut self) -> Result<Option<ConnectorEvent>, ConnectorFailure> {
            if let Some(started) = self.poll_started.take() {
                let _ = started.send(());
            }
            if self.lose_keyboard {
                self.caps.keyboard_input = false;
            }
            let event = self.events.pop_front();
            if let Some(ConnectorEvent::State(ref next)) = event {
                self.status.transition(next.clone())?;
            }
            Ok(event)
        }
        fn send_input(&mut self, input: ConnectorInput) -> Result<(), ConnectorFailure> {
            self.validate_input(&input)?;
            if self.fail_release
                && matches!(
                    input,
                    ConnectorInput::Key { pressed: false, .. }
                        | ConnectorInput::PointerButton { pressed: false, .. }
                )
            {
                return Err(failure(self.protocol(), "test release rejected"));
            }
            lock(&self.inputs).push(input);
            Ok(())
        }
        fn displays(&self) -> &[ConnectorDisplay] {
            &[]
        }
        fn reconnect(&mut self) -> Result<(), ConnectorFailure> {
            panic!("viewer must not retry")
        }
        fn disconnect(&mut self) {
            self.disconnected.store(true, Ordering::Release);
            let _ = self.status.transition(ConnectorState::Disconnected);
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            if let Some(dropped) = self.dropped.take() {
                let _ = dropped.send(());
            }
        }
    }

    fn target() -> ConnectionTarget {
        ConnectionTarget {
            protocol: ConnectionProtocol::WindowsRdp,
            endpoint: "candidate.example.test".into(),
            port: None,
            display_id: 0,
        }
    }

    fn credentials() -> ProtocolCredentials {
        ProtocolCredentials::new(Some("candidate-user".into()), "candidate-secret".into())
    }

    fn frame(color: u8) -> ConnectorFrame {
        ConnectorFrame {
            display_id: 0,
            width: 2,
            height: 1,
            format: ConnectorPixelFormat::Rgba8,
            stride_bytes: 8,
            captured_at_micros: 0,
            keyframe: true,
            bytes: vec![color; 8].into(),
        }
    }

    #[test]
    fn candidate_respects_default_fail_closed_product_gate_before_spawning_worker() {
        let mut connector = fake();
        connector.product_accepted = false;
        let dropped = Arc::new(AtomicBool::new(false));
        connector.disconnected = dropped.clone();
        let result =
            ConnectorViewerSession::candidate(Box::new(connector), target(), credentials());
        assert!(matches!(result, Err(error) if error.message == "fake product gate closed"));
        // Rejected adapters are dropped without starting/connect/disconnect or retaining secrets.
        assert!(!dropped.load(Ordering::Acquire));
    }

    fn shared(state: ConnectorState) -> Arc<Shared> {
        Arc::new(Shared {
            snapshot: Mutex::new(ConnectorViewerSnapshot {
                protocol: ConnectionProtocol::WindowsRdp,
                state,
                capabilities: caps(),
                displays: Vec::new(),
                terminal_reason: None,
            }),
            latest_frame: Mutex::new(None),
            canceled: AtomicBool::new(false),
        })
    }

    fn until<T>(mut condition: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(value) = condition() {
                return value;
            }
            assert!(
                Instant::now() < deadline,
                "candidate viewer observation timed out"
            );
            thread::yield_now();
        }
    }

    #[test]
    fn rgba_shapes_are_checked_without_allocating_untrusted_dimensions() {
        let protocol = ConnectionProtocol::WindowsRdp;
        assert!(validate_frame(protocol, &frame(1)).is_ok());
        for (width, height, stride, length) in [
            (0, 1, 8, 8),
            (2, 0, 8, 8),
            (2, 1, 7, 7),
            (2, 1, 8, 7),
            (u32::MAX, 1, u32::MAX, 0),
            (1, u32::MAX, u32::MAX, 0),
            (1, 1, (MAX_FRAME_BYTES as u32) + 1, 0),
        ] {
            let mut invalid = frame(0);
            invalid.width = width;
            invalid.height = height;
            invalid.stride_bytes = stride;
            invalid.bytes = vec![0; length].into();
            assert!(validate_frame(protocol, &invalid).is_err());
        }
        let mut padded = frame(0);
        padded.stride_bytes = 12;
        padded.bytes = vec![0; 12].into();
        assert!(validate_frame(protocol, &padded).is_ok());
    }

    #[test]
    fn worker_keeps_only_latest_frame_and_terminal_state_clears_it() {
        let mut connector = fake();
        connector
            .events
            .extend((0..100).map(|color| ConnectorEvent::Frame(frame(color))));
        let (polled, poll_rx) = mpsc::channel();
        connector.poll_started = Some(polled);
        let mut session =
            ConnectorViewerSession::candidate(Box::new(connector), target(), credentials())
                .unwrap();
        poll_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let last = until(|| session.take_frame().filter(|frame| frame.bytes[0] == 99));
        assert_eq!(last.bytes.len(), 8);
        assert!(session.take_frame().is_none());
        session.disconnect();
        assert_eq!(session.snapshot().state, ConnectorState::Disconnected);
        assert!(session.take_frame().is_none());
        assert!(session
            .handle()
            .send_input(ConnectorInput::Key {
                code: 0x1e,
                pressed: false
            })
            .is_err());
    }

    #[test]
    fn frames_without_connected_video_fail_closed() {
        for connected in [false, true] {
            let mut connector = fake();
            if !connected {
                connector
                    .events
                    .push_back(ConnectorEvent::State(ConnectorState::Connecting));
            } else {
                connector.caps.video_frames = false;
            }
            connector.events.push_back(ConnectorEvent::Frame(frame(1)));
            let session =
                ConnectorViewerSession::candidate(Box::new(connector), target(), credentials())
                    .unwrap();
            until(|| session.snapshot().terminal_reason);
            assert!(matches!(
                session.snapshot().state,
                ConnectorState::Failed { .. }
            ));
            assert!(session.take_frame().is_none());
        }
    }

    #[test]
    fn safe_rdp_failure_survives_shared_viewer_teardown() {
        let message = "RDP 登录凭据被拒绝：CredSSP 返回明确的凭据拒绝或凭据缺失状态。";
        let mut connector = fake();
        connector
            .events
            .push_back(ConnectorEvent::State(ConnectorState::Failed {
                reason: message.to_owned(),
            }));
        let (dropped, dropped_rx) = mpsc::channel();
        connector.dropped = Some(dropped);

        let mut session =
            ConnectorViewerSession::candidate(Box::new(connector), target(), credentials())
                .unwrap();
        let (state, terminal_reason) = until(|| {
            let snapshot = session.snapshot();
            snapshot
                .terminal_reason
                .map(|reason| (snapshot.state.clone(), reason))
        });

        assert_eq!(
            state,
            ConnectorState::Failed {
                reason: message.to_owned()
            }
        );
        assert_eq!(terminal_reason.protocol, ConnectionProtocol::WindowsRdp);
        assert_eq!(terminal_reason.message, message);
        assert!(!terminal_reason.message.contains("private-marker"));
        dropped_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(
            session.snapshot().terminal_reason,
            Some(terminal_reason.clone())
        );
        session.disconnect();
        assert_eq!(session.snapshot().terminal_reason, Some(terminal_reason));
    }

    #[test]
    fn focus_loss_releases_only_pressed_keys_and_buttons() {
        let mut connector = fake();
        connector.connect(&target(), &credentials()).unwrap();
        let mut held = HeldInputs::default();
        for input in [
            ConnectorInput::Key {
                code: 0x1e,
                pressed: true,
            },
            ConnectorInput::Key {
                code: 0x1e,
                pressed: true,
            },
            ConnectorInput::Key {
                code: 0x20,
                pressed: true,
            },
            ConnectorInput::Key {
                code: 0x20,
                pressed: false,
            },
            ConnectorInput::PointerButton {
                button: 1,
                pressed: true,
            },
        ] {
            held.record(&input, connector.protocol()).unwrap();
        }
        held.release(&mut connector).unwrap();
        assert_eq!(
            *lock(&connector.inputs),
            vec![
                ConnectorInput::Key {
                    code: 0x1e,
                    pressed: false
                },
                ConnectorInput::PointerButton {
                    button: 1,
                    pressed: false
                }
            ]
        );
        assert!(held.keys.is_empty() && held.buttons.is_empty());
        held.release(&mut connector).unwrap();
        assert_eq!(lock(&connector.inputs).len(), 2);
    }

    #[test]
    fn focus_release_failure_and_capability_loss_are_terminal() {
        for revoke_capability in [false, true] {
            let mut connector = fake();
            connector.connect(&target(), &credentials()).unwrap();
            let mut held = HeldInputs::default();
            held.record(
                &ConnectorInput::Key {
                    code: 0x1e,
                    pressed: true,
                },
                connector.protocol(),
            )
            .unwrap();
            let output = shared(ConnectorState::Connected);
            let (sender, receiver) = mpsc::sync_channel(INPUT_CAPACITY);
            if revoke_capability {
                connector.lose_keyboard = true;
            } else {
                connector.fail_release = true;
                sender.try_send(Command::FocusLost).unwrap();
            }
            assert!(pump(&mut connector, &receiver, &output, &mut held).is_err());
        }
    }

    #[test]
    fn callback_queue_overflow_fails_instead_of_losing_key_up() {
        let output = shared(ConnectorState::Connected);
        let (sender, receiver) = mpsc::sync_channel(INPUT_CAPACITY);
        let handle = ConnectorViewerInput {
            sender,
            shared: output.clone(),
            worker: thread::current(),
        };
        for _ in 0..INPUT_CAPACITY {
            handle
                .send_input(ConnectorInput::Key {
                    code: 0x1e,
                    pressed: true,
                })
                .unwrap();
        }
        let error = handle
            .send_input(ConnectorInput::Key {
                code: 0x1e,
                pressed: false,
            })
            .unwrap_err();
        assert!(error.message.contains("队列已满"));
        assert!(output.canceled.load(Ordering::Acquire));
        assert_eq!(lock(&output.snapshot).terminal_reason, Some(error.clone()));
        assert!(handle.focus_lost().is_ok());
        assert_eq!(receiver.try_iter().count(), INPUT_CAPACITY);
    }

    #[test]
    fn callback_checks_connection_and_current_capabilities() {
        let output = shared(ConnectorState::Connecting);
        let (sender, receiver) = mpsc::sync_channel(INPUT_CAPACITY);
        let handle = ConnectorViewerInput {
            sender,
            shared: output.clone(),
            worker: thread::current(),
        };
        assert!(handle
            .send_input(ConnectorInput::Key {
                code: 1,
                pressed: true
            })
            .is_err());
        lock(&output.snapshot).state = ConnectorState::Connected;
        lock(&output.snapshot).capabilities.keyboard_input = false;
        assert!(handle
            .send_input(ConnectorInput::Key {
                code: 1,
                pressed: true
            })
            .is_err());
        assert!(receiver.try_recv().is_err());
        handle
            .send_input(ConnectorInput::PointerMove { x: 0, y: 0 })
            .unwrap();
        assert!(matches!(
            receiver.try_recv(),
            Ok(Command::Input(ConnectorInput::PointerMove { .. }))
        ));
    }

    #[test]
    fn drop_joins_disconnects_and_destroys_owned_connector() {
        let mut connector = fake();
        let disconnected = connector.disconnected.clone();
        let (dropped, drop_rx) = mpsc::channel();
        connector.dropped = Some(dropped);
        let (polled, poll_rx) = mpsc::channel();
        connector.poll_started = Some(polled);
        let session =
            ConnectorViewerSession::candidate(Box::new(connector), target(), credentials())
                .unwrap();
        let callback = session.handle();
        poll_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        drop(session);
        drop_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(disconnected.load(Ordering::Acquire));
        assert!(callback.focus_lost().is_ok());
    }
}
