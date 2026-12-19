#!/usr/bin/env python3
"""Run synthetic ScreenBridge relay+PAKE over real coturn on an internal Docker network.

The probe container owns a loopback-only production signaling process and two Rust peers.
No service ports are published. Generated secrets/configs are temporary 0600 files; reports
contain only candidate-type counts, nomination booleans, hashes and fixed result codes.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import secrets
import shutil
import subprocess
import sys
import tempfile
import time
import uuid
from pathlib import Path
from typing import Any

import certificate_rotation as certificates
import turn_rotation as turn


ROOT = Path(__file__).resolve().parent.parent.parent
SCOPE = "internal_real_coturn_selected_relay_pake_synthetic_payload"
RUST_SCOPE = "internal_real_coturn_relay_pake_synthetic_payload"
PROJECT_PREFIX = "screenbridge-ice-relay-"
RUST_FAILURE_REASONS = frozenset({
    "fixture_input_invalid", "ice_negotiation_failed", "selected_pair_not_relay",
    "pake_authentication_failed", "control_channel_failed", "media_channel_failed",
    "wrong_pake_accepted", "wrong_pake_rejection_unconfirmed", "probe_timeout",
    "invite_connection_failed", "invite_request_failed", "invite_response_failed",
    "invite_response_invalid", "invite_http_rejected", "invite_task_failed",
    "host_join_failed", "viewer_join_failed", "ice_candidate_gathering_failed",
    "ice_channel_open_failed", "ice_channel_attachment_failed", "signaling_connect_failed",
    "signaling_send_failed", "signaling_receive_failed", "signaling_json_invalid",
    "signaling_description_invalid", "signaling_websocket_failed", "transport_io_failed",
    "signaling_invitation_rejected", "signaling_negotiation_rejected",
    "signaling_pairing_message_unexpected", "signaling_answer_message_unexpected",
    "signaling_offer_message_unexpected", "webrtc_crypto_failed", "webrtc_io_failed",
    "webrtc_standard_error", "webrtc_ice_failed", "webrtc_turn_failed", "webrtc_stun_failed",
    "webrtc_dtls_failed", "webrtc_sctp_failed", "webrtc_data_channel_failed",
    "webrtc_sdp_failed", "webrtc_peer_connection_failed", "webrtc_driver_stopped",
    "webrtc_other_error", "webrtc_candidate_pairs_missing", "webrtc_turn_credentials_invalid",
    "webrtc_ice_url_invalid", "webrtc_bind_failed", "webrtc_connection_closed",
    "webrtc_timeout", "webrtc_unclassified_error",
    "webrtc_no_bound_socket", "webrtc_init_operation_not_permitted",
    "webrtc_init_permission_denied", "webrtc_driver_channel_closed",
})


class RelayProbeError(Exception):
    """Fixed safe reasons only."""


def _docker(arguments: list[str], env: dict[str, str], *, timeout: float = 30):
    try:
        result = subprocess.run(
            ["docker", *arguments], env=env, capture_output=True, check=False, timeout=timeout
        )
    except (OSError, subprocess.TimeoutExpired):
        raise RelayProbeError("local_container_command_failed") from None
    return result


def _elf_hash(path: Path) -> str:
    try:
        data = path.read_bytes()
    except OSError:
        raise RelayProbeError("linux_integration_binary_missing") from None
    if not data.startswith(b"\x7fELF"):
        raise RelayProbeError("linux_integration_binary_invalid")
    return hashlib.sha256(data).hexdigest()


def validate_report(value: Any) -> dict[str, Any]:
    if not isinstance(value, dict) or set(value) != {
        "ready", "scope", "viewer", "host", "pake_confirmed", "bidirectional_control_verified",
        "large_control_fragmentation_verified", "bidirectional_media_verified",
        "fresh_wrong_pake_rejected_by_both_peers", "public_network_nat_device_media_and_ui",
    }:
        raise RelayProbeError("relay_probe_report_invalid")
    flags = ("ready", "pake_confirmed", "bidirectional_control_verified", "large_control_fragmentation_verified",
             "bidirectional_media_verified", "fresh_wrong_pake_rejected_by_both_peers")
    if any(value[key] is not True for key in flags):
        raise RelayProbeError("relay_probe_report_not_passed")
    if value["scope"] != RUST_SCOPE or value["public_network_nat_device_media_and_ui"] != "not_checked":
        raise RelayProbeError("relay_probe_scope_invalid")
    for role in ("viewer", "host"):
        path = value[role]
        if not isinstance(path, dict) or set(path) != {
            "selected_local_type", "selected_remote_type", "local_candidate_counts", "remote_candidate_counts"
        } or path["selected_local_type"] != "relay" or path["selected_remote_type"] != "relay":
            raise RelayProbeError("nominated_pair_not_both_relay")
        for side in ("local_candidate_counts", "remote_candidate_counts"):
            counts = path[side]
            if not isinstance(counts, dict) or set(counts) != {"host", "srflx", "prflx", "relay", "unknown"}:
                raise RelayProbeError("candidate_count_report_invalid")
            if any(type(number) is not int or number < 0 or number > 64 for number in counts.values()):
                raise RelayProbeError("candidate_count_report_invalid")
            if counts["relay"] < 1 or any(counts[name] for name in ("host", "srflx", "prflx", "unknown")):
                raise RelayProbeError("direct_or_unknown_candidate_exposed")
    return value


def _rust_failure_reason(output: bytes) -> str:
    if not output.strip():
        return "rust_probe_output_empty"
    try:
        value = json.loads(output)
    except (ValueError, UnicodeDecodeError):
        return "rust_probe_output_invalid"
    if not isinstance(value, dict) or set(value) != {"ready", "scope", "reason"}:
        return "rust_failure_schema_invalid"
    if value["scope"] != RUST_SCOPE:
        return "rust_failure_scope_invalid"
    if value["ready"] is not False or not isinstance(value["reason"], str):
        return "rust_failure_fields_invalid"
    if value["reason"] not in RUST_FAILURE_REASONS:
        return "rust_failure_stage_unrecognized"
    return f"rust_{value['reason']}"


def _cleanup(names: list[str], network: str, project: str, env: dict[str, str]) -> bool:
    okay = True
    # Discover all containers by this run's random label before removal. This also catches a
    # probe container left behind if the Docker client timed out before --rm could run.
    try:
        listed = _docker(
            ["ps", "--all", "--quiet", "--filter", f"label=screenbridge.relay_probe={project}"], env
        )
        if listed.returncode:
            okay = False
            containers = names
        else:
            containers = [line for line in listed.stdout.decode("ascii", "ignore").splitlines()
                          if 12 <= len(line) <= 64 and all(character in "0123456789abcdef" for character in line)]
    except RelayProbeError:
        okay = False
        containers = names
    operations = []
    if containers:
        operations.append(["rm", "--force", *containers])
    operations.append(["network", "rm", network])
    for arguments in operations:
        try:
            okay = _docker(arguments, env).returncode == 0 and okay
        except RelayProbeError:
            okay = False
    for arguments in (
        ["ps", "--all", "--quiet", "--filter", f"label=screenbridge.relay_probe={project}"],
        ["network", "ls", "--quiet", "--filter", f"label=screenbridge.relay_probe={project}"],
    ):
        try:
            result = _docker(arguments, env)
            okay = result.returncode == 0 and not result.stdout.strip() and okay
        except RelayProbeError:
            okay = False
    return okay


def run(signal_binary: Path, probe_binary: Path) -> dict[str, Any]:
    signal_hash, probe_hash = _elf_hash(signal_binary), _elf_hash(probe_binary)
    _docker_bin, env = certificates._docker_context()
    docker_config = Path(env["DOCKER_CONFIG"])
    project = PROJECT_PREFIX + uuid.uuid4().hex[:12]
    network, coturn, probe = (project + suffix for suffix in ("-net", "-turn", "-probe"))
    report: dict[str, Any] | None = None
    error: str | None = None
    cleanup_ok = False
    try:
        with tempfile.TemporaryDirectory(prefix="screenbridge-real-ice-relay-") as name:
            private = Path(name)
            private.chmod(0o700)
            shared_secret = secrets.token_bytes(32).hex()
            pake_secret = secrets.token_hex(24)
            config = private / "turnserver.conf"
            certificates._write_private(config, turn._turn_config(shared_secret))
            certificates._write_private(private / "input.json", json.dumps({"pake_secret": pake_secret}))
            start = private / "start.sh"
            certificates._write_private(start,
                "#!/bin/sh\nset -eu\n"
                "export SCREENBRIDGE_SIGNAL_BIND=127.0.0.1:8787\n"
                "export SCREENBRIDGE_TURN_URLS='turn:coturn:3478?transport=udp'\n"
                f"export SCREENBRIDGE_TURN_SHARED_SECRET='{shared_secret}'\n"
                "export RUST_LOG=off\n"
                "/usr/local/bin/screenbridge-signal >/dev/null 2>&1 &\n"
                "signal_pid=$!\n"
                "trap 'kill $signal_pid 2>/dev/null || true; wait $signal_pid 2>/dev/null || true' EXIT INT TERM\n"
                "sleep 1\n"
                "/usr/local/bin/coturn-relay-probe </state/input.json\n")
            try:
                for image in (turn.TURN_IMAGE, "debian:bookworm-slim"):
                    if _docker(["image", "inspect", image], env).returncode:
                        raise RelayProbeError("required_runtime_image_not_local")
                created = _docker(["network", "create", "--internal", "--label", f"screenbridge.relay_probe={project}", network], env)
                if created.returncode:
                    raise RelayProbeError("isolated_network_create_failed")
                common = ["--network", network, "--label", f"screenbridge.relay_probe={project}",
                          "--user", f"{os.getuid()}:{os.getgid()}", "--read-only", "--security-opt", "no-new-privileges",
                          "--log-driver", "none", "--tmpfs", f"/tmp:rw,noexec,nosuid,size=8m,mode=0700,uid={os.getuid()},gid={os.getgid()}"]
                started = _docker([
                    "run", "--detach", "--name", coturn, "--network-alias", "coturn", *common,
                    "--mount", f"type=bind,src={config},dst=/state/turnserver.conf,readonly",
                    "--entrypoint", "/usr/bin/turnserver", turn.TURN_IMAGE, "-c", "/state/turnserver.conf",
                ], env)
                if started.returncode:
                    raise RelayProbeError("real_coturn_start_failed")
                # Kiri Caddy/coturn image executables reject cap-drop=ALL (EPERM); retain defaults
                # only for coturn while still nonroot/read-only/no-new-privileges/internal-only.
                result = _docker([
                    "run", "--rm", "--name", probe, *common, "--cap-drop", "ALL",
                    "--mount", f"type=bind,src={private},dst=/state,readonly",
                    "--mount", f"type=bind,src={signal_binary.resolve()},dst=/usr/local/bin/screenbridge-signal,readonly",
                    "--mount", f"type=bind,src={probe_binary.resolve()},dst=/usr/local/bin/coturn-relay-probe,readonly",
                    "--entrypoint", "/bin/sh", "debian:bookworm-slim", "/state/start.sh",
                ], env, timeout=180)
                if result.returncode:
                    raise RelayProbeError(_rust_failure_reason(result.stdout))
                try:
                    report = validate_report(json.loads(result.stdout))
                except (ValueError, UnicodeDecodeError):
                    raise RelayProbeError("rust_relay_probe_output_invalid") from None
            except RelayProbeError as failure:
                error = str(failure)
            finally:
                cleanup_ok = _cleanup([coturn, probe], network, project, env)
    finally:
        shutil.rmtree(docker_config, ignore_errors=True)
    result = {
        "scope": SCOPE, "ready": report is not None and error is None and cleanup_ok,
        "network": "docker_internal_no_published_ports",
        "signaling": "production_binary_loopback_only_ws_in_probe_container",
        "signaling_binary_sha256": signal_hash, "probe_binary_sha256": probe_hash,
        "runner_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "public_dns_wss_nat_physical_device_and_ui": "not_checked",
        "cleanup": "completed" if cleanup_ok else "not_confirmed",
    }
    if report is not None:
        result["relay_pake"] = report
    if error is not None:
        result["reason"] = error
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description="真实coturn内部ICE relay与PAKE合成负载集成")
    parser.add_argument("--signal-binary", type=Path, default=ROOT / "target/connectivity-smoke/release/screenbridge-signal")
    parser.add_argument("--probe-binary", type=Path, default=ROOT / "target/connectivity-smoke/release/examples/coturn_relay_probe")
    args = parser.parse_args()
    try:
        result = run(args.signal_binary, args.probe_binary)
    except (RelayProbeError, certificates.CertificateRotationError):
        result = {"scope": SCOPE, "ready": False, "reason": "local_relay_probe_unavailable"}
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 0 if result.get("ready") else 1


if __name__ == "__main__":
    sys.exit(main())
