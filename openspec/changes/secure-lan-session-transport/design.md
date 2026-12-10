# Design

## Context

The current wire protocol is v2. The shared Rust viewer sends the host password in its first plaintext TCP `Hello`; subsequent TCP records remain plaintext. Video, audio, input, telemetry and retransmission requests use custom UDP packets whose 32-bit session token is only a routing check, not cryptographic protection. The Windows host parses TCP/UDP in Rust; the macOS host parses them in Swift; iOS/Android use the shared Rust viewer through FFI.

## Goals / Non-Goals

**Goals:**

- Authenticate every host/viewer and file-channel connection without sending the shared password or creating a passive offline password verifier.
- Protect all session TCP and UDP payloads for Windows, macOS, iOS and Android using the same versioned wire protocol.
- Reject modified/replayed records and refuse legacy plaintext negotiation.
- Preserve the current packetized low-latency media path, hardware codecs and LAN direct connection.

**Non-Goals:**

- No account/signaling service, public address discovery, NAT traversal, TURN relay or mode selector in this change.
- No hiding network metadata such as peer IP, packet size, timing or the public UDP routing header.
- No migration that silently upgrades an old installed peer. Both ends must run the new protocol.
- No claim of formal cryptographic audit; only standard constructions and crates with test coverage are used.

## Decisions

### Authenticate with RFC 9382 SPAKE2-P256

Use the maintained `pakery-spake2` RFC 9382 P-256/SHA-256 ciphersuite. The controller and host exchange ephemeral PAKE shares and mutual confirmation MACs bound to the ScreenBridge protocol/version and channel purpose. A wrong password makes key confirmation fail; neither side starts screen capture or accepts input. Use the OS CSPRNG for ephemeral values and the automatically generated host password (16 random bytes rendered as 32 hex characters, 128 bits). Custom passwords remain supported; per-source exponential throttling with a bounded delay limits online guesses. Do not use the password itself as an AEAD key.

Alternatives considered: TLS with self-signed certificates would need a first-use trust/fingerprint UX and platform certificate handling across Swift/Rust/Android; Noise with a short PIN would require an additional PAKE or device-key enrollment to resist offline guessing. SPAKE2 lets the existing shared password authenticate both peers and avoids disclosing a verifier to a packet observer.

### One Rust security core, with a narrow C interface for the Swift host

Implement PAKE state, KDF, TCP record framing, UDP AEAD and replay-window logic in `uulan-core`. Rust hosts and viewers call the safe Rust API. The macOS Swift host calls opaque FFI functions for PAKE, secure TCP records and UDP packet seal/open, so it does not reimplement cryptography. iOS and Android continue to use the same Rust viewer code. FFI handles own zeroizing key state and expose only bounded buffers and explicit lengths.

### Derive independent channel and direction keys

Feed the SPAKE2 session secret into HKDF-SHA256 with fixed, versioned context labels. Derive separate keys for control TCP, file TCP, viewer-to-host UDP and host-to-viewer UDP. Each key has its own monotonic 64-bit sequence and XChaCha20-Poly1305 nonce (`zero-prefix || sequence`); the sequence is never reused under that key. TCP requires the exact next sequence. UDP leaves its routing header and sequence visible, authenticates both as associated data, and uses a 4096-packet replay window so valid reordering is tolerated while duplicate/old packets are dropped.

### Encrypt records after a bounded cleartext PAKE prelude; never fall back

The only cleartext session bytes are the bounded PAKE messages and confirmation MACs. Protocol purpose and versioned identities/context bind the exchange to ScreenBridge v3. The existing Hello and all later TCP message type/payload bytes are inside encrypted records. UDP keeps the common routing header and packet sequence visible so the socket can select the session; both are authenticated while the video/audio/input body is encrypted. Discovery remains a separate unauthenticated LAN announcement and contains no password or session key. An unknown purpose, malformed handshake, failed confirmation, invalid tag, sequence violation or old v2 peer closes the connection; there is no retry using v2 plaintext.

### Use an independent PAKE for each file TCP connection

Each file connection performs a fresh PAKE with a distinct `screenbridge-file-v3` context and distinct channel keys, then sends its existing session token inside the authenticated encrypted stream. The host still checks the live-session token and authenticated peer IP before serving files. This avoids reusing a transport nonce/key across separate TCP streams and protects the independent file socket.

### Bound authentication throttling state

Track failed handshakes by source IP with an exponential delay capped at eight seconds. Expire old entries and bound the table size. A failed handshake must not disconnect or delay a different already-authenticated session; throttling is only applied before accepting a new handshake. Success clears the source's failure state.

## Risks / Trade-offs

- [Shared password has low entropy when users choose a short custom value] → PAKE prevents passive offline guessing; raise the generated default to 128 bits, keep custom passwords allowed, and throttle online attempts. Users remain responsible for custom password strength.
- [A new protocol version breaks old peers] → Show a clear update-required error and fail closed; release both desktop builds together. No plaintext compatibility fallback is allowed.
- [Swift/Rust FFI errors or counter/nonce mistakes can break security] → Keep crypto and counter ownership in one Rust module, minimize FFI operations, test exact wire vectors, tampering, replay, wrap boundaries and cross-language calls.
- [UDP metadata remains observable and packetization adds overhead] → Document visible routing/timing/size metadata and benchmark added bytes and CPU; lower the per-fragment payload to remain below path MTU.
- [macOS and Android local SDKs may be unavailable in the development environment] → Add CI builds for each platform and record local tests as blocked rather than passing; do not expose the new protocol as production-ready until those CI jobs pass.

## Migration Plan

Protocol v3 is a coordinated upgrade. The application reports an explicit incompatible-peer error for v2; it never offers v2 plaintext. Update the Mac and Windows desktop hosts and controllers together. Then update mobile controllers, which share the Rust viewer. File transfer follows the same secure protocol. If a v3 handshake fails, the connection ends without opening a legacy session.
