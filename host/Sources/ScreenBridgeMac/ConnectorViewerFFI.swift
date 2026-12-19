import AppKit
import CoreFoundation
import Darwin

// Separate from the v3 viewer registry. This ABI never accepts endpoint or credentials.
private let connectorRegistryLock = NSLock()
private var connectorViewers: [UInt64: ConnectorViewerSlot] = [:]
private var nextConnectorViewer: UInt64 = 1

private func connectorJSON(_ pointer: UnsafePointer<CChar>?) -> [String: Any]? {
    guard let pointer else { return nil }
    let count = strnlen(pointer, 4097)
    guard count > 0, count <= 4096 else { return nil }
    let data = Data(bytes: pointer, count: count)
    return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
}

private func connectorInteger(_ object: [String: Any], _ key: String) -> Int? {
    guard let number = object[key] as? NSNumber, CFGetTypeID(number) != CFBooleanGetTypeID() else { return nil }
    let value = number.doubleValue
    guard value.isFinite, value > 0, value <= Double(ConnectorRGBAFrame.maximumBytes),
          value.rounded(.towardZero) == value else { return nil }
    return Int(value)
}

private func connectorBool(_ object: [String: Any], _ key: String) -> Bool? {
    guard let number = object[key] as? NSNumber, CFGetTypeID(number) == CFBooleanGetTypeID() else { return nil }
    return number.boolValue
}

private func connectorParameters(_ pointer: UnsafePointer<CChar>?) -> ConnectorViewerParameters? {
    guard let object = connectorJSON(pointer), Set(object.keys) == Set(["protocol", "title", "width", "height"]),
          let name = object["protocol"] as? String, ["windows_rdp", "apple_screen_sharing"].contains(name),
          let title = object["title"] as? String, !title.isEmpty, title.utf8.count <= 256,
          !title.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains),
          let width = connectorInteger(object, "width"), let height = connectorInteger(object, "height") else { return nil }
    let (stride, rowOverflow) = width.multipliedReportingOverflow(by: 4)
    let (count, sizeOverflow) = stride.multipliedReportingOverflow(by: height)
    guard !rowOverflow, !sizeOverflow, ConnectorRGBAFrame.validLayout(width: width, height: height, stride: stride, count: count) else { return nil }
    return ConnectorViewerParameters(protocolName: name, title: title, width: width, height: height)
}

private func connectorState(_ pointer: UnsafePointer<CChar>?) -> ConnectorViewerState? {
    guard let object = connectorJSON(pointer), Set(object.keys) == Set(["state", "reason", "mouse_input", "keyboard_input"]),
          let state = object["state"] as? String, ["connecting", "connected", "failed", "disconnected"].contains(state),
          let reason = object["reason"] as? String, reason.utf8.count <= 2048,
          !reason.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) && $0 != "\n" }),
          let mouse = connectorBool(object, "mouse_input"), let keyboard = connectorBool(object, "keyboard_input") else { return nil }
    return ConnectorViewerState(state: state, reason: reason, mouseInput: mouse, keyboardInput: keyboard)
}

private func connectorSlot(_ id: UInt64) -> ConnectorViewerSlot? {
    connectorRegistryLock.lock(); defer { connectorRegistryLock.unlock() }
    return connectorViewers[id]
}

private final class ConnectorViewerSlot {
    let id: UInt64
    let parameters: ConnectorViewerParameters
    private let callback: LSEventCallback
    private let context: UnsafeMutableRawPointer?
    private let lock = NSLock()
    private var latestFrame: ConnectorRGBAFrame?
    private var latestState: ConnectorViewerState? = .initial
    private var mainScheduled = false
    private var closing = false
    private var finished = false
    private var acceptsFrames = true
    private var liveState = ConnectorViewerState.initial
    private var controller: ConnectorViewerController? // main thread only

    init(id: UInt64, parameters: ConnectorViewerParameters, callback: @escaping LSEventCallback, context: UnsafeMutableRawPointer?) {
        self.id = id
        self.parameters = parameters
        self.callback = callback
        self.context = context
    }

    func start() {
        lock.lock()
        scheduleLocked()
        lock.unlock()
    }

    // Caller holds lock. A refresh is either scheduled or executing, never one per frame.
    private func scheduleLocked() {
        guard !mainScheduled, !finished else { return }
        mainScheduled = true
        DispatchQueue.main.async { self.refreshOnMain() }
    }

    func push(_ pointer: UnsafePointer<UInt8>, count: Int, width: Int, height: Int, stride: Int) -> Bool {
        guard ConnectorRGBAFrame.validLayout(width: width, height: height, stride: stride, count: count) else { return false }
        lock.lock(); defer { lock.unlock() }
        guard !closing, !finished, acceptsFrames else { return false }
        // Serialize copies too: concurrent callers cannot create an unbounded set of in-flight
        // 64 MiB copies. The caller may immediately release/reuse its source after this returns.
        latestFrame = ConnectorRGBAFrame(width: width, height: height, stride: stride, bytes: Data(bytes: pointer, count: count))
        scheduleLocked()
        return true
    }

    func setState(_ state: ConnectorViewerState) {
        lock.lock(); defer { lock.unlock() }
        guard !closing, !finished, acceptsFrames else { return }
        latestState = state
        liveState = state
        // This handle is one connection. A later stale update cannot revive a terminal frame
        // stream; an explicit future reconnect must construct a fresh native handle.
        if state.state == "failed" || state.state == "disconnected" { acceptsFrames = false }
        if !state.connected { latestFrame = nil }
        scheduleLocked()
    }

    func close() {
        lock.lock(); defer { lock.unlock() }
        guard !closing, !finished else { return }
        closing = true
        latestFrame = nil
        latestState = nil
        scheduleLocked()
    }

    private func emit(_ object: [String: Any]) {
        // Only the main thread emits, with no native callback queue. The caller must copy JSON
        // and try-send to its bounded input queue before returning; never wait on a worker/UI.
        guard let data = try? JSONSerialization.data(withJSONObject: object), data.count <= 512 else { return }
        String(decoding: data, as: UTF8.self).withCString { callback(context, $0) }
    }

    private func emitLive(_ object: [String: Any]) {
        lock.lock()
        defer { lock.unlock() }
        var allowed = !closing && !finished
        if let input = object["input"] as? [String: Any] {
            let keyboard = input["type"] as? String == "key"
            allowed = allowed && liveState.connected && acceptsFrames
                && (keyboard ? liveState.keyboardInput : liveState.mouseInput)
        }
        // Keep the close/state gate locked until the synchronous callback returns. Otherwise an
        // off-main close could set `closing` after this check and return while stale input was
        // still being delivered to the session pump.
        if allowed { emit(object) }
    }

    private func refreshOnMain() {
        lock.lock()
        if finished { mainScheduled = false; lock.unlock(); return }
        let shouldClose = closing
        let state = latestState
        let frame = latestFrame
        latestState = nil
        latestFrame = nil
        lock.unlock()
        if shouldClose { finishOnMain(); return }
        if controller == nil {
            let next = ConnectorViewerController(parameters: parameters)
            next.onEvent = { [weak self] event in self?.emitLive(event) }
            // Even a close reentered from the input callback only schedules final teardown.
            // `closed` must not free the caller's context while an earlier callback is active.
            next.onClosed = { [weak self] in self?.close() }
            controller = next
            next.show()
        }
        if let state { controller?.apply(state) }
        if let frame {
            // Presentation itself emits no input callbacks. Holding this lock makes close()
            // synchronous with the last possible frame submission, including an in-flight one.
            lock.lock()
            let presented = !closing && !finished && acceptsFrames ? controller?.present(frame) : true
            lock.unlock()
            if presented == false { close() }
        }
        lock.lock()
        if !finished && (closing || latestState != nil || latestFrame != nil) {
            DispatchQueue.main.async { self.refreshOnMain() }
        } else {
            mainScheduled = false
        }
        lock.unlock()
    }

    private func finishOnMain() {
        lock.lock()
        guard !finished else { lock.unlock(); return }
        finished = true
        closing = true
        mainScheduled = false
        latestFrame = nil
        latestState = nil
        lock.unlock()
        controller?.shutdown()
        controller = nil
        connectorRegistryLock.lock()
        connectorViewers.removeValue(forKey: id)
        connectorRegistryLock.unlock()
        emit(["event": "focus_lost"])
        // Last callback for this handle. The Rust owner may free context after it returns.
        emit(["event": "closed"])
    }
}

/// Any thread. Returns 0 for invalid parameters; otherwise `closed` is emitted exactly once.
@_cdecl("ls_connector_viewer_open")
public func ls_connector_viewer_open(_ json: UnsafePointer<CChar>?, _ callback: LSEventCallback?, _ context: UnsafeMutableRawPointer?) -> UInt64 {
    guard let parameters = connectorParameters(json), let callback else { return 0 }
    connectorRegistryLock.lock()
    guard nextConnectorViewer != UInt64.max else { connectorRegistryLock.unlock(); return 0 }
    let id = nextConnectorViewer
    nextConnectorViewer += 1
    let slot = ConnectorViewerSlot(id: id, parameters: parameters, callback: callback, context: context)
    connectorViewers[id] = slot
    connectorRegistryLock.unlock()
    slot.start()
    return id
}

/// Copies valid RGBA bytes before returning. False also covers a closing/unknown handle.
@_cdecl("ls_connector_viewer_push_rgba")
public func ls_connector_viewer_push_rgba(_ id: UInt64, _ bytes: UnsafePointer<UInt8>?, _ count: Int, _ width: UInt32, _ height: UInt32, _ stride: UInt32) -> Bool {
    guard let bytes, let slot = connectorSlot(id) else { return false }
    return slot.push(bytes, count: count, width: Int(width), height: Int(height), stride: Int(stride))
}

/// Invalid state input fails closed; it cannot leave a stale active capability declaration.
@_cdecl("ls_connector_viewer_set_state")
public func ls_connector_viewer_set_state(_ id: UInt64, _ json: UnsafePointer<CChar>?) {
    guard let slot = connectorSlot(id) else { return }
    guard let state = connectorState(json) else { slot.close(); return }
    slot.setState(state)
}

/// Marks the handle closed synchronously; actual AppKit teardown and final callback use main.
@_cdecl("ls_connector_viewer_close")
public func ls_connector_viewer_close(_ id: UInt64) { connectorSlot(id)?.close() }
