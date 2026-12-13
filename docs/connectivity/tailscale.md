# Tailscale connectivity

ScreenBridge can use a Tailscale network as an additional discovery path while keeping its existing TCP control, TCP file, and UDP media protocol. Tailscale supplies the virtual network address and direct-or-relayed WireGuard path. ScreenBridge still performs its own PAKE authentication and packet encryption.

## Requirements

- Install and sign in to Tailscale on the ScreenBridge host and viewer.
- Keep the host's ScreenBridge port open on the Tailscale interface. The default control port is `47800`; media uses `47801` and LAN discovery uses `47802`.
- On desktop systems, keep the `tailscale` command available on `PATH`.

The desktop discovery worker runs `tailscale status --json` when the optional CLI is installed. Online peers with an IPv4 Tailscale address appear in the device list with a `Tailscale` connection label. A peer's display list is filled after the normal ScreenBridge handshake, so a Tailscale-discovered row can initially omit display dimensions.

Tailscale discovery is optional. If the command is missing, the user is signed out, or the command returns malformed data, normal LAN broadcast and saved-host probing continue unchanged. Mobile builds can connect to a Tailscale address entered as a saved host because they do not depend on the desktop CLI.

## Firewall and connection behavior

Allow the ScreenBridge TCP and UDP ports on the Tailscale network profile. Tailscale usually establishes a direct UDP path and falls back to a relay when direct connectivity is unavailable. A relayed path adds latency and can lower the available video bitrate, while the ScreenBridge payload remains protected by its own session keys.

LAN broadcast discovery does not cross a Tailscale network. The CLI-based peer list and manual Tailscale IP entry cover that case. The host does not need a second ScreenBridge protocol or a separate password for Tailscale.

## Quick check

On each desktop, verify the peer path before opening ScreenBridge:

```sh
tailscale status
tailscale ping <peer-name-or-100.x-address>
```

Then refresh ScreenBridge. The peer should appear with the `Tailscale` label. If it does not, enter the peer's `100.x` IPv4 address and the ScreenBridge control port in the direct-connect form.

## Scope

This integration uses Tailscale as an optional network path and discovery source. It does not bundle the Tailscale client, create a tailnet, or replace ScreenBridge's session authentication. Users remain responsible for their tailnet ACLs and device approvals.

The design follows the same pattern used by TailRemote, which keeps its native remote-desktop data path on top of Tailscale or LAN instead of making the Tailscale relay part of the application protocol. See [TailRemote](https://github.com/LewisOrton/tailremote) for the reference architecture.
