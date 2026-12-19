# Proposal

## Why

ScreenBridge currently contains an RDP client candidate, but no RDP server on macOS, so Windows users cannot use an RDP client to view and control a ScreenBridge Mac host. IronRDP's macOS server branch demonstrates an NLA-capable server and native desktop adapter; ScreenBridge needs a narrower, consent-based desktop mode that fits its existing host permission and lifecycle model.

## What Changes

- Add an opt-in macOS RDP server mode to the ScreenBridge host, allowing a Windows RDP client to view the logged-in Mac's main display and send keyboard/mouse input.
- Require TLS plus CredSSP/NLA, a dedicated RDP credential distinct from the ScreenBridge host password, explicit user start/stop, and explicit LAN exposure consent; default to loopback binding.
- Reuse macOS Screen Recording and Accessibility/Event Posting permissions, report their state before enabling the server, and release held input and capture resources on disconnect or stop.
- Keep clipboard, audio, drive redirection, RemoteApp, and ScreenBridge ICE/TURN unsupported in this first server mode; show that boundary in capabilities and UI.
- Add macOS build, protocol/security, lifecycle, and local loopback tests; preserve real Windows `mstsc.exe` interoperability as a device acceptance gate.

## Capabilities

### New Capabilities
- `macos-rdp-host`: Consent-based macOS desktop hosting over authenticated, TLS-protected RDP.

### Modified Capabilities
None. RDP server authentication and exposure requirements belong to the new `macos-rdp-host` capability; ScreenBridge PAKE requirements remain unchanged.

## Impact

- Affected code: `crates/rdp-connector` or a dedicated macOS server crate, `client/src/mac`, the shared host/settings UI, `host/Sources/ScreenBridgeMac`, and macOS build/package workflows.
- Dependency: IronRDP server 0.14 API from the reviewed Devolutions branch, pinned to an immutable revision or compatible published release after dependency/security review; the existing RDP client remains a separate connector role.
- Systems: macOS Screen Recording and Accessibility/Event Posting permissions, local RDP credentials and TLS identity, Windows RDP clients.
- Not included in this change: RAIL/RemoteApp, clipboard/audio/drive redirection, Internet Gateway, ScreenBridge ICE/TURN tunneling, or claims of Windows interoperability before a real Windows test.
