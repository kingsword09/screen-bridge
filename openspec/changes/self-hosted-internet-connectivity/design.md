# Design

## Context

See proposal.md - Why. `screenbridge-core::net` currently owns a blocking TCP control stream and separate UDP media/input sockets; PAKE and v3 records already protect both. Windows and mobile viewers use the Rust core, while the macOS host's TCP/UDP endpoints are implemented in Swift and exposed through the Rust desktop process.

## Goals / Non-Goals

**Goals:**

- Add one cross-platform ICE/DataChannel transport for the existing secure session protocol, with LAN direct remaining unchanged.
- Operate signaling and TURN on infrastructure controlled by the ScreenBridge maintainer; do not silently contact public discovery or relay services.
- Keep network-path selection independent from the remote-control protocol selection.
- Report the actual selected direct or relay path after ICE establishes a data channel.

**Non-Goals:**

- Do not move screen capture, encoding, decoding, input, or media UI into the signaling service.
- Do not introduce permanent accounts, cloud device directories, or a public hosted service in this change; first pairing uses a short-lived invitation.
- Do not change the v3 PAKE/session record format or add an unauthenticated fallback.
- Do not implement RDP or macOS Screen Sharing transports here.

## Decisions

### Use standard WebRTC ICE and data channels for the new WAN path

Use the Rust `webrtc` implementation for SDP, ICE candidate checks, DTLS and SCTP DataChannels. The viewer and host create a reliable ordered channel for the existing control-record stream and an unordered zero-retransmit channel for existing authenticated UDP media/input datagrams. A transport adapter feeds those channels into the existing v3 session handlers. This keeps the current LAN socket path and codec pipeline intact while using standard ICE and TURN semantics for WAN traversal.

Iroh was considered because it combines QUIC hole punching and relaying, but it does not implement the explicitly requested standard ICE behavior. A hand-written candidate/punching protocol was also rejected because it would duplicate ICE's NAT checks, consent freshness and relay fallback.

### Keep signaling ephemeral and self-hosted

The ScreenBridge signaling service uses WSS and a random, single-use invitation that expires quickly. It pairs exactly one host and one viewer and forwards only SDP, ICE candidates, path policy and temporary TURN credentials. It stores no long-lived account/device directory and never proxies session payload. The service URL is configurable; clients use no default third-party signaling or STUN service.

The service issues short-lived TURN REST credentials from an operator-held shared secret. TURN runs as a separately deployable coturn service so operators can scale signaling and relay bandwidth independently. A Docker Compose example and environment-based TLS/hostname configuration make the service self-hostable without embedding deployment secrets in the apps.

### Preserve the v3 security boundary inside DataChannels

WebRTC DTLS encrypts the DataChannel transport, and TURN forwards only DTLS ciphertext. ScreenBridge still runs the existing v3 PAKE and authenticated records inside the channels; successful ICE/DTLS negotiation alone does not authorize a desktop session. A TURN-only policy omits direct candidates, while Auto and Prefer Direct try ICE first and then use the configured TURN service.

### Bridge the macOS Swift host without moving capture code

The Rust desktop process owns WebRTC/ICE on macOS as it does on Windows and mobile. Its transport adapter bridges the reliable channel to the existing Swift host control socket and bridges unordered datagrams to the Swift host UDP endpoint over loopback. This limits the first change to networking and leaves ScreenCaptureKit, VideoToolbox, audio and permissions in the established Swift host.

## Risks / Trade-offs

- [SCTP/DataChannel overhead may change media latency or packet pacing] → Keep LAN direct unchanged; use unordered zero-retransmit media channels, preserve existing fragmentation/NACK logic, and compare direct ICE/relay latency and loss in the loopback and network test matrix.
- [WebRTC ICE can disclose host or reflexive IP candidates] → Explain that direct mode exposes peer addresses; Relay Only suppresses direct candidates, while clearly stating the signaling/TURN operator still sees client network addresses.
- [Signaling or TURN misconfiguration can strand an invite] → Give invites a bounded lifetime, return precise errors, add service health checks and retain manual IP/LAN connection.
- [Multiple async runtimes and mobile targets can increase binary size or deadlock risk] → Isolate WebRTC in a Rust transport module with an owned runtime; run Android/iOS cross-builds and teardown/reconnect tests before enabling the path in the UI.
- [Self-hosted TURN credentials can be abused] → Issue short-lived credentials, enforce allocation quotas/rate limits, and require explicit service configuration.

## Migration Plan

1. Add an independently testable signaling/session-room service and local WebRTC DataChannel proof before wiring it to ScreenBridge sessions.
2. Add the WebRTC transport adapter while keeping the existing LAN/IP transport as the default fallback.
3. Add the self-hosted signal/TURN configuration, temporary invite flow and separate path preferences across desktop and mobile clients.
4. Run the platform build matrix, local direct-ICE tests and a self-hosted TURN test before exposing the WAN path to users. Rollback removes the new path and service configuration; saved LAN hosts and v3 sessions remain usable.
