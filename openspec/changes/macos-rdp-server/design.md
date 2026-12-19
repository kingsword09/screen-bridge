# Design

## Context

See proposal.md - Why. ScreenBridge's macOS host is already a signed/packaged ScreenBridge process with ScreenCaptureKit capture, Quartz input injection, and a host settings page. The IronRDP reference branch at `e4915573277beffe30c89926b3426d9596de40ae` uses `ironrdp-server` 0.14.0; that crate is published as MIT OR Apache-2.0 and requires Rust 1.94. The current ScreenBridge RDP connector remains an RDP client on IronRDP 0.13 and must not be confused with the new server role.

## Goals / Non-Goals

**Goals:**

- Add a macOS-only RDP server service to the existing ScreenBridge host process so TCC permissions apply to the signed ScreenBridge app identity.
- Share the main desktop as bounded bitmap updates and map negotiated mouse/keyboard input through existing macOS capture and input primitives.
- Keep the server opt-in, separately authenticated, loopback-only by default, NLA/TLS-only, and independent from ScreenBridge PAKE, invitation, and ICE/TURN flows.
- Add local protocol and lifecycle tests and a reproducible real Windows RDP acceptance procedure.

**Non-Goals:**

- RemoteApp/RAIL, EGFX, clipboard, audio, drive redirection, multi-monitor topology, RDP Gateway, and WAN relay.
- Persisting the RDP username/password or reusing the ScreenBridge host password.
- Claiming Windows interoperability from macOS compilation, fixtures, or a synthetic RDP client.

## Decisions

### Use the published IronRDP server crate behind a macOS-only service

Add a focused `screenbridge-macos-rdp-server` library or equivalent macOS-only module using `ironrdp-server` 0.14.0 with default features disabled and only the ring TLS provider/helper features required by desktop mode. Pin the compatible IronRDP 0.14 API set in Cargo.lock. Keep the existing IronRDP 0.13 client and its connector dependency graph unchanged. The server implementation owns the RDP listener, NLA credential validation, bitmap display updates, and input dispatch; it does not reuse the RDP client adapter.

The reference server branch is architectural evidence, not a source subtree to copy. It includes RemoteApp, clipboard, launcher, tray, and other behavior outside this change. The first ScreenBridge implementation will use the simpler desktop display path and negotiate no RemoteApp, audio, clipboard, or drive channels.

### Use the existing ScreenBridge Mac process for native capture and input

Expose a narrow C-compatible adapter from the existing `ScreenBridgeMac` static library. The adapter will capture only the main display using ScreenCaptureKit after an authenticated RDP session begins, keep at most the latest complete BGRA frame, and forward input to a dedicated wrapper around the existing Quartz injector. This preserves the app's code-signing/TCC identity and avoids a separately signed helper with independent privacy grants. A bounded frame slot prevents a slow RDP client from accumulating screenshots; the initial server profile is capped at 3840×2160 and 30 FPS.

Capture starts only after NLA succeeds and the display session opens. Stop, disconnect, permission loss, or host shutdown stops the capture stream and releases all held mouse buttons and keys. The server will not create a second capture path for ScreenBridge v3.

### Separate RDP settings and credentials from ScreenBridge v3 hosting

Add a distinct RDP host status/control surface to the macOS host page. The user supplies an RDP username and password for the current run; the app keeps them only in memory and does not place them in ScreenBridge settings, the v3 host password, clipboard, diagnostics, or logs. A separate stable TLS identity is stored under a user-private Application Support directory with restrictive directory/file permissions. The UI shows its SHA-256 certificate fingerprint so the Windows client can verify the expected identity when Windows reports a self-signed certificate.

Loopback is the initial bind address. LAN access requires a separate visible choice and confirmation, and the service binds only the selected local interface. RDP status and its endpoint remain separate from ScreenBridge signaling and connection path status.

### Build the TLS acceptor without ambient key logging

The reference `TlsIdentityCtx::make_acceptor` installs rustls `KeyLogFile`, which honors `SSLKEYLOGFILE`. The ScreenBridge server will instead construct the rustls `ServerConfig` from the validated certificate/key with the selected ring provider and an explicit `NoKeyLog`, then create the TLS acceptor used for Hybrid/CredSSP. Tests will assert that setting an ambient key-log path creates no file. No Standard RDP security, legacy TLS-only negotiation, or security fallback will be enabled.

### Reject parallel client sessions

Configure IronRDP's `ConnectionPolicy::Reject` and allow one authenticated viewer at a time. A second client cannot preempt, replace, or inherit the first session. This keeps one set of capture/input ownership and makes stop/disconnect cleanup auditable.

## Risks / Trade-offs

- [IronRDP 0.14 and the existing 0.13 client add overlapping dependency versions] → keep the server feature macOS-only, disable unnecessary default features, inspect `cargo tree` and lockfile advisories, and preserve the existing client path.
- [Bitmap updates use more bandwidth and CPU than RemoteApp EGFX] → begin with a bounded 3840×2160/30 FPS profile and latest-frame backpressure; measure actual Windows-client behavior before raising caps.
- [Self-signed server identity prompts Windows trust warnings] → keep the fingerprint visible, document out-of-band comparison, and never disable client certificate verification to suppress a warning.
- [LAN RDP exposes the logged-in Mac desktop and input to the configured RDP account] → loopback default, explicit LAN consent, separate credentials, no clipboard/audio/drive channels, and a one-client session policy.
- [macOS screen locking or TCC revocation can interrupt capture/input] → detect capture/input failure, close the RDP session, stop native resources, and show a local diagnostic; do not advertise unattended or lock-screen hosting.
- [Local tests cannot prove interoperability with Windows MSTSC] → keep a real Windows client test as a separate acceptance task, binding the Windows version, Mac build, negotiated security mode, first frame, input, and disconnect result.

## Migration Plan

1. Build the macOS server service behind the current host process and leave it stopped after every app start.
2. Add separate RDP credentials, bind-scope choice, certificate fingerprint display, permission checks, and explicit start/stop controls.
3. Run unit tests, macOS product build, RDP protocol loopback tests, TLS key-log denial checks, dependency/license inventory, and OpenSpec strict validation.
4. On the operator's Windows device, connect with `mstsc.exe` to the Mac over the LAN, verify the certificate fingerprint and dedicated credentials, then record actual desktop display/input/stop behavior. Until this passes, keep the feature labeled experimental and do not claim Windows interoperability.
5. Rollback by stopping and disabling the RDP service; retain the existing ScreenBridge v3 host and RDP client behavior unchanged. The RDP TLS identity may be deleted through the RDP host settings without removing saved ScreenBridge devices or credentials.
