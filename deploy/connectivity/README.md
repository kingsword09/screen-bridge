# Self-hosted signaling and TURN

This deployment runs the short-lived rendezvous API, terminates WSS with Caddy, and runs coturn for STUN/TURN. The signaling process stores invitations and SDP/candidate queues in memory only. TURN credentials expire after 10 minutes and are derived from the same secret coturn uses; TURN forwards DTLS-encrypted DataChannel packets and does not terminate the ScreenBridge session.

## Requirements

- A Linux host with Docker Compose and a public IPv4 address.
- DNS records for the signaling name and TURN name pointing at that host.
- Public TCP 80/443 for automatic Caddy certificates; UDP 443 is optional HTTP/3.
- TURN TCP/UDP 3478, TCP 5349, and UDP relay ports 49160–49200 open in the host/cloud firewall.
- A certificate pair for the TURN DNS name at `certs/fullchain.pem` and `certs/privkey.pem`. Caddy obtains its own certificate for signaling; provision the TURN pair with your certificate automation and mount it read-only.

## Start

```sh
cp .env.example .env
openssl rand -hex 32
# Put the generated value in TURN_SHARED_SECRET, and replace both example domain/IP values.
mkdir -p certs
# Install/renew the TURN certificate pair in certs/fullchain.pem and certs/privkey.pem.
docker compose --env-file .env -f compose.yml up -d --build
set -a && . ./.env && set +a
curl -fsS "https://$SCREENBRIDGE_SIGNAL_DOMAIN/healthz"
```

Clients use `SCREENBRIDGE_SIGNAL_URL` as their configured `wss://` origin. `SCREENBRIDGE_TURN_URLS` must name only this operator's coturn instance; do not configure public STUN/TURN defaults. Keep `.env` and the TURN shared secret out of source control. Rotate the secret by updating coturn and signaling together; already-issued credentials naturally expire within ten minutes.

For deployments behind a NAT, set `TURN_EXTERNAL_IP` to the routable address and forward the entire relay port range. If the host has multiple public addresses, configure coturn's external/internal address mapping for the host's network rather than advertising a private address.
