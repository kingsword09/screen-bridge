# Design

## Context

See proposal.md - Why. `deploy/connectivity/` already provides Compose services for signaling, Caddy and coturn, TLS/configuration examples, and operator instructions. The signaling service keeps invites and SDP queues in process memory and exposes `/healthz`; Compose uses `restart: unless-stopped`. Platform release workflows are separate: desktop release packages, signed Android controller/agent APKs, and an unsigned iOS IPA. Existing automated checks validate builds, tests, version tags and some signing identities, while this machine lacks production DNS/TURN credentials and several real test endpoints/devices.

## Goals / Non-Goals

**Goals:**

- Separate static configuration checks, externally reachable service checks and authenticated end-to-end path tests so each reports only what it proved.
- Define controlled restart and rotation exercises around short-lived invites/TURN credentials, preserving the existing ephemeral signaling and encrypted-payload boundaries.
- Produce a per-platform release evidence record covering artifact/version/integrity, identity and upgrade tests, device/network tests, and open security findings.

**Non-Goals:**

- Do not add a hosted ScreenBridge service, account system, persistent rendezvous database or remote payload proxy.
- Do not store operator secrets, private keys, test account passwords, user desktop captures or live TURN credentials in the repository or acceptance logs.
- Do not treat local loopback, CI success, a health endpoint or port scan as proof of Internet reachability, mobile capture, RDP/Apple authentication or release upgrade behavior.
- Do not change existing crypto, ICE/TURN protocol behavior or platform signing policy as part of the acceptance design.

## Decisions

### Record evidence in layers and include test topology

The acceptance record uses four distinct layers: static deployment preflight; external DNS/TLS/WSS/TURN service checks; real ScreenBridge direct-ICE and relay-only sessions; and platform artifact/device/upgrade checks. Each result includes date, build/tag, operator environment identifier, network topology, path selected and evidence location with secrets and screen contents omitted. A successful lower layer does not imply a higher one passed. An operator may keep private evidence locally and commit only a sanitized result summary.

Alternative: one green deployment health badge. It is simpler but conflates process liveness with public reachability and end-to-end session security, so it is rejected.

### Preserve ephemeral state and rotate paired secrets in a maintenance window

Signaling restart is expected to discard in-memory invitations and queued negotiation messages. Recovery checks therefore create a new invitation and establish a new PAKE session rather than attempting to restore an old room. TURN shared-secret rotation updates coturn and signaling together; after restart, the operator verifies new allocation and verifies previously issued credentials expire within their configured lifetime (currently ten minutes). No secret value is echoed in test evidence.

Alternative: persist invites or keep both long-lived secrets indefinitely to avoid interruption. This broadens the attack surface and changes the current ephemeral design, so it is not selected.

### Treat release identity according to each platform's supported distribution

Evidence records the artifact's platform, variant, version/tag match, checksum, actual signing state and identity check. Android controller and agent must retain their established application IDs and release signer. macOS checks bundle identity and the configured Developer ID/signature state for a tagged package. Windows records installer/executable identity and signature status as actually shipped. iOS is intentionally an unsigned IPA and must disclose that users need an accepted sideload signing/install route. Upgrade tests use prior supported installs on controlled devices; where automatic in-place upgrade is not supported, the documented reinstall/config migration path is tested instead.

### Keep a release matrix with explicit external gates

The matrix is organized by desktop/mobile platform, device/OS, LAN/direct ICE/relay path and relevant compatibility endpoint. CI/build rows may be automated, but real device capture, RDP/Apple security modes, production service reachability and independent security review require separately recorded evidence. A missing external environment leaves its row pending and prevents a full-matrix claim; it does not invalidate unrelated passing rows.

## Risks / Trade-offs

- [Operators may paste secrets into logs or commit a real `.env`] → scripts report variable names and redacted status only; evidence guidance prohibits secrets, private keys, invitation codes and session content.
- [TURN rotation can interrupt existing clients] → document a maintenance window and bounded credential lifetime; recovery creates fresh credentials and sessions.
- [External tests vary with NAT, DNS and firewall topology] → record topology and selected ICE path with each test; do not generalize one network's result to all deployments.
- [iOS and ad-hoc platform signing differ from conventional signed-store releases] → report actual artifact/signing model and the supported install/update procedure per platform.
- [An independent security audit requires a qualified external reviewer] → track it as an explicit release gate with review scope and findings status; do not mark it passed based on internal unit tests.

## Migration Plan

1. Add static preflight and sanitized evidence templates without changing existing deployment defaults.
2. Validate preflight against deliberately missing/malformed config and a disposable local stack; keep those checks clearly separate from public service claims.
3. Run external WSS, TURN allocation, direct ICE and relay-only sessions on an operator-controlled deployment, then exercise restart and key rotation.
4. Generate release evidence from existing platform workflows and run install/upgrade checks on supported devices; attach remaining device, endpoint and security review gates to the release record.
5. Rollback consists of reverting acceptance tooling/docs; it does not alter deployed secrets or migrate signaling state. If a live service rotation fails, restore the previous secret pair through the operator's private secret manager and repeat readiness/path tests.
