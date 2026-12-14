# ScreenBridge Cloudflare TURN credentials

This Worker is a credential broker for Cloudflare Realtime TURN. It keeps the long-lived TURN key in Worker Secrets and returns short-lived `iceServers` credentials to an authenticated ScreenBridge client or future ICE/WebRTC adapter.

The Worker does not relay ScreenBridge packets by itself. A client transport still needs to implement ICE/TURN allocation and carry the existing ScreenBridge session protocol over the selected path. Existing PAKE and packet encryption remain the application security boundary.

## Deploy

Create a Cloudflare Realtime TURN key and keep the returned `uid` and `secret` private. Cloudflare documents the required permissions and `generate-ice-servers` endpoint in [Generate Credentials](https://developers.cloudflare.com/realtime/turn/generate-credentials/).

```sh
cd cloudflare/turn-worker
cp wrangler.toml.example wrangler.toml
npx wrangler secret put TURN_KEY_ID
npx wrangler secret put TURN_KEY_API_TOKEN
npx wrangler secret put ACCESS_TOKEN
npx wrangler deploy
```

Set `ALLOWED_ORIGIN` in `wrangler.toml` when a browser client should be restricted to one origin. Native clients use the bearer token and do not need CORS.

## Endpoint

`GET` and `POST` `/turn-credentials` require `Authorization: Bearer <ACCESS_TOKEN>`. The optional `ttl` is in seconds and must be between 1 and 172800. The optional `customIdentifier` is limited to 32 printable ASCII characters.

```sh
curl "https://<worker-domain>/turn-credentials?ttl=86400" \
  -H "Authorization: Bearer <ACCESS_TOKEN>"
```

The Worker also exposes `/healthz`. Credentials are returned with `Cache-Control: no-store` and are never stored by the Worker.

## Test locally

```sh
node --test
npx wrangler dev
```

Cloudflare returns UDP, TCP, and TLS TURN URLs, including port 443 alternatives. Actual reachability depends on the user's network.

## Integration boundary

This PR supplies the Cloudflare-side credential service and deployment contract. ScreenBridge currently uses direct TCP and UDP sockets and does not yet contain an ICE/TURN client. A later transport PR can fetch this endpoint, negotiate direct versus relay candidates, and keep existing encrypted session records over the selected transport.
