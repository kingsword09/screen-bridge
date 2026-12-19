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

## Static production preflight

Run the preflight after the operator has provisioned the signaling and TURN certificates. Caddy's certificate is stored in the `caddy_data` Docker volume; copy its signaling full-chain certificate to a private temporary path outside the repository, then pass that path to the checker. The TURN certificate/key are the mounted files under `certs/`.

```sh
python3 preflight.py \
  --env-file .env \
  --https-cert /private/tmp/screenbridge-signal-fullchain.pem \
  --turn-cert certs/fullchain.pem \
  --turn-key certs/privkey.pem
```

The command parses `.env` as data (it does not source or print it), checks DNS/URL consistency, public IPv4 syntax, secret presence/length, certificate validity dates and SAN names, TURN certificate/private-key match, Compose interpolation, and the TCP/UDP listeners declared by Compose plus coturn's host-network settings. It runs `docker compose config --quiet` so Compose validates interpolation without printing its expanded configuration. The JSON result contains check IDs and generic reasons only; it omits configuration values, certificate contents, key data, and raw Compose errors. A successful result is only a **static configuration preflight**: DNS resolution, public HTTPS/WSS reachability, firewall behavior, TURN allocation and ScreenBridge ICE/PAKE sessions remain separate external acceptance steps.

When Caddy has not yet issued its certificate, the HTTPS certificate check remains pending/failing until the certificate can be inspected. The checker intentionally does not treat Caddy's automatic-HTTPS configuration as proof that a valid certificate has already been issued.

The certificate readiness window defaults to 14 days and can be set with `--cert-min-valid-days` (1–3650). HTTPS and TURN certificates expiring within that window each emit a fixed warning and keep readiness false. See [the certificate renewal and rollback runbook](CERTIFICATES.md) for deployment steps and the separate `certificate_rotation.py` exercise against real, disposable Caddy/signaling/coturn services. That internal-only exercise verifies manual test-certificate replacement, WSS and TURNS Allocate; public DNS, ACME automation and external alert delivery remain untested.

Run its secret-redaction and missing/invalid/passing fixture tests with:

```sh
python3 -m unittest discover -s deploy/connectivity -p 'test_*.py' -v
```

## Local service readiness probes

`python3 local_stack_smoke.py` starts a uniquely named, disposable Compose project with a temporary `.env`, temporary TURN key/certificate, and Caddy's internal test CA. It selects free loopback host ports and an isolated bridge network, captures Compose output, probes `/healthz`, validates the local TLS certificate and Caddy WebSocket `101` upgrade using a one-time local invite, and sends a STUN Binding request to coturn. It also confirms Compose rejects a config with the required TURN secret removed. The script always runs `docker compose down --volumes --remove-orphans` for its unique project; generated files and volumes are discarded.

On a local Docker host, the script builds the signaling executable in a disposable container using the Dockerfile's pinned Rust builder image, then mounts that executable into the same Debian runtime image and UID for the temporary Compose run. It does not exercise BuildKit's two-stage Dockerfile/package path. To avoid changing the production topology on non-Linux developer machines, the temporary Compose overlay maps Caddy and signaling to loopback high ports and runs coturn on the disposable bridge network instead of host networking. coturn receives its production command options, with an explicit container listening address; the smoke test checks STUN Binding response only, not TURN allocation.

The three readiness results remain separate:

| Probe | Passing result | Common failure message |
|---|---|---|
| Signaling `/healthz` | HTTP 200 and `{"status":"ok"}` | `信令 /healthz 未响应；检查服务进程、监听地址和容器网络。` |
| Caddy WSS | TLS certificate validates and `/v1/ice/ws` upgrades with HTTP 101 | `Caddy WSS TLS 或 WebSocket 握手失败；检查证书信任、/v1 路由和 signaling 上游。` |
| coturn readiness | UDP STUN Binding response has the expected transaction ID | `coturn UDP STUN readiness 探测未收到响应；检查 coturn 进程、UDP 3478 监听和本地防火墙。` |

The coturn probe checks listener response only; it does not allocate a TURN relay. These checks use a local Docker context with an internal CA and do not validate public DNS, external firewall behavior, public WSS trust, ICE direct, TURN allocation, relay-only connectivity, or a ScreenBridge PAKE session. Their result must be recorded as local readiness only, with those external paths left `not_checked`.

Run `python3 local_stack_smoke.py --restart-checks` to additionally exercise signaling container restart and force-recreate, discard old invitations/rooms and unread synthetic negotiation messages, and establish a fresh invitation afterward. The checker confirms the process start time changes and the recreated container gets a new identity; no invite, SDP or TURN credential is printed. See [the Chinese recovery runbook](RECOVERY.md) for the exact checks and their local-only limits.

## Internal real-coturn relay and PAKE probe

`python3 deploy/connectivity/coturn_relay_probe.py` (from the repository root) runs real coturn with two production Rust `join_host`/`join_viewer` peers and the real signaling executable. Prepare Linux release ELF files at `target/connectivity-smoke/release/screenbridge-signal` and `target/connectivity-smoke/release/examples/coturn_relay_probe`; the latter is built with `cargo build --locked --release -p screenbridge-internet-transport --example coturn_relay_probe` on Linux. Both paths can be overridden using `--signal-binary` and `--probe-binary`. The required `coturn/coturn:4.6.3` and `debian:bookworm-slim` images must already exist locally.

This probe creates one unique Docker internal network with no published host ports. Signaling binds only to loopback inside the probe container; the peers use local-development WS, and real signaling pairing supplies temporary TURN credentials. It checks the actual nominated pair and candidate-type counts from both actual SDP descriptions, requires relay-only candidates, confirms PAKE, verifies control in both directions including a 40 KiB fragmented record, and verifies synthetic media packets in both directions. A new invite/session must reject a wrong PAKE secret with a typed controller confirmation failure; generic transport errors cannot satisfy that check.

The runner emits only allowlisted counts, status codes and hashes, and always removes and checks all resources carrying its random run label. It does not output SDP, candidate addresses, credentials, invitations, packet contents or raw errors. See [the measured internal integration record](../../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-coturn-relay-pake-2026-12-13.md) for the real-coturn result and the relay-only mDNS initialization fix. Public DNS/WSS trust, external NAT/firewalls, physical-device video, UI path labels and performance remain separate acceptance work.

For deployments behind a NAT, set `TURN_EXTERNAL_IP` to the routable address and forward the entire relay port range. If the host has multiple public addresses, configure coturn's external/internal address mapping for the host's network rather than advertising a private address.
