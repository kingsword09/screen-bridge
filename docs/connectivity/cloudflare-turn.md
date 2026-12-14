# Cloudflare TURN connectivity

The repository includes a deployable credential broker at `cloudflare/turn-worker`. It is the Cloudflare-side piece for a future ScreenBridge ICE/TURN transport.

Cloudflare TURN credentials are short-lived. The Worker stores `TURN_KEY_ID` and `TURN_KEY_API_TOKEN` as secrets, checks an application bearer token, requests `generate-ice-servers`, and returns the resulting `iceServers` array with `Cache-Control: no-store`.

## What this PR provides

- Cloudflare Worker source with bearer-token authentication
- TTL validation from 1 second through Cloudflare's 48-hour limit
- Optional browser CORS restriction
- `/healthz` deployment check
- Node tests for authentication, upstream request construction, response validation, and TTL rejection
- Deployment and endpoint documentation

## What remains a separate transport change

ScreenBridge currently opens a direct TCP control connection, a separate TCP file connection, and a packetized UDP media connection. A TURN credential endpoint alone does not change those sockets. The future transport layer must add signaling, ICE candidate exchange, TURN allocation, and a relay-aware path for both control and media. ScreenBridge's existing PAKE and encrypted records should remain above that path.

The direct-first and relay-fallback model follows the same overall shape as WebRTC applications. Cloudflare TURN provides the relay service, while the application still owns session identity and end-to-end encryption.

## Domestic network testing

Test the deployed endpoint and relay allocation from the actual mobile and broadband networks used by ScreenBridge. Cloudflare returns UDP, TCP, and TLS TURN URLs, including port 443 alternatives, but a successful HTTPS credential request does not prove that every TURN transport is reachable from a given network.
