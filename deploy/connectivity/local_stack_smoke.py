"""Run isolated local readiness probes against disposable signaling/Caddy/coturn containers.

The script creates a private temporary env file, TURN test certificate, and Caddy internal-CA
certificate. It captures Compose output, never prints generated credentials or raw container logs,
uses only 127.0.0.1 ephemeral host ports, and removes its uniquely named project and volumes on exit.
The local STUN/WSS results are readiness evidence only, never public DNS or ICE-session evidence.
"""

from __future__ import annotations

import argparse
import json
import os
import secrets
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import uuid
from pathlib import Path
from typing import Any

from probes import probe_caddy_wss, probe_signaling_health
from recovery_checks import check_recovery


ROOT = Path(__file__).resolve().parents[2]
CONNECTIVITY = ROOT / "deploy/connectivity"
BASE_COMPOSE = CONNECTIVITY / "compose.yml"
TIMEOUT_SECONDS = 3.0


def _free_loopback_port(sock_type: int, excluded: set[int]) -> int:
    for _ in range(32):
        with socket.socket(socket.AF_INET, sock_type) as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        if port not in excluded:
            excluded.add(port)
            return port
    raise RuntimeError("port_selection_failed")


def _write_private(path: Path, contents: str) -> None:
    descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(descriptor, "w", encoding="utf-8") as output:
        output.write(contents)


def _compose(
    project: str,
    env_file: Path,
    overlay: Path,
    docker_env: dict[str, str],
    *args: str,
    timeout: int = 600,
) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(
        [
            "docker",
            "compose",
            "--env-file",
            str(env_file),
            "-f",
            str(BASE_COMPOSE),
            "-f",
            str(overlay),
            *args,
        ],
        cwd=ROOT,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=docker_env,
        timeout=timeout,
    )


def _emit_failure(reason: str, message: str) -> int:
    print(
        json.dumps(
            {
                "ready": False,
                "scope": "local_service_readiness_only",
                "internet_dns_and_end_to_end_ice_turn_session": "not_checked",
                "checks": [{"status": "fail", "reason": reason, "message": message}],
            },
            ensure_ascii=False,
            indent=2,
        )
    )
    return 1


def _signal_identity(
    project: str, env_file: Path, overlay: Path, docker_env: dict[str, str]
) -> tuple[str, str] | None:
    selected = _compose(project, env_file, overlay, docker_env, "ps", "--quiet", "signaling", timeout=15)
    container_id = selected.stdout.decode("ascii", errors="ignore").strip()
    if selected.returncode != 0 or not container_id:
        return None
    inspected = subprocess.run(
        ["docker", "inspect", "--format", "{{.State.Running}}|{{.State.StartedAt}}", container_id],
        env=docker_env, check=False, capture_output=True, text=True, timeout=15,
    )
    running, _, started = inspected.stdout.strip().partition("|")
    if inspected.returncode != 0 or running != "true" or not started:
        return None
    return container_id, started


def _restart_signaling(
    project: str, env_file: Path, overlay: Path, docker_env: dict[str, str], recreate: bool
) -> bool:
    before = _signal_identity(project, env_file, overlay, docker_env)
    if before is None:
        return False
    arguments = (
        ("up", "--detach", "--no-deps", "--force-recreate", "signaling")
        if recreate else ("restart", "--timeout", "3", "signaling")
    )
    restarted = _compose(project, env_file, overlay, docker_env, *arguments, timeout=60)
    if restarted.returncode != 0:
        return False
    for _ in range(20):
        after = _signal_identity(project, env_file, overlay, docker_env)
        if after and before[1] != after[1] and (not recreate or before[0] != after[0]):
            return True
        time.sleep(0.25)
    return False


def _safe_debug_detail(raw: bytes, env_file: Path, temp: Path, project: str) -> str:
    detail = raw.decode("utf-8", errors="replace")
    try:
        for line in env_file.read_text(encoding="utf-8").splitlines():
            key, separator, value = line.partition("=")
            if separator and value and key in {
                "SCREENBRIDGE_SIGNAL_DOMAIN",
                "SCREENBRIDGE_SIGNAL_URL",
                "TURN_REALM",
                "TURN_EXTERNAL_IP",
                "TURN_SHARED_SECRET",
                "SCREENBRIDGE_TURN_URLS",
                "SB_TURN_CERT_DIR",
                "SB_SIGNAL_BINARY",
            }:
                detail = detail.replace(value, "<redacted>")
    except OSError:
        pass
    detail = detail.replace(str(temp), "<temporary-directory>")
    if project:
        detail = detail.replace(project, "<temporary-project>")
    detail = detail.split("-----BEGIN CERTIFICATE-----", 1)[0]
    return " ".join(detail.split())[:500]


def _build_signaling_binary(temp: Path, docker_env: dict[str, str]) -> Path | None:
    target = ROOT / "target/connectivity-smoke"
    target.mkdir(mode=0o700, exist_ok=True)
    cargo_home = Path(os.environ.get("CARGO_HOME", str(Path.home() / ".cargo"))).resolve()
    try:
        result = subprocess.run(
            [
                "docker",
                "run",
                "--rm",
                "--volume",
                f"{ROOT}:/src",
                "--volume",
                f"{cargo_home / 'registry'}:/tmp/screenbridge-cargo/registry",
                "--volume",
                f"{cargo_home / 'git'}:/tmp/screenbridge-cargo/git",
                "--volume",
                f"{target}:/tmp/screenbridge-target",
                "--workdir",
                "/src",
                "--env",
                "CARGO_TARGET_DIR=/tmp/screenbridge-target",
                "--env",
                "CARGO_HOME=/tmp/screenbridge-cargo",
                "rust:1.91-bookworm",
                "cargo",
                "build",
                "--locked",
                "--release",
                "-p",
                "screenbridge-signaling",
            ],
            env=docker_env,
            check=False,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=900,
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    binary = target / "release/screenbridge-signal"
    if result.returncode != 0 or not binary.is_file():
        if os.environ.get("SCREENBRIDGE_LOCAL_SMOKE_DEBUG") == "1":
            print(_safe_debug_detail(result.stdout + b" " + result.stderr, env_file=Path("/dev/null"), temp=temp, project=""), file=sys.stderr)
        return None
    return binary


def _probe_coturn_from_compose_network(
    project: str, env_file: Path, overlay: Path, docker_env: dict[str, str]
) -> dict[str, str]:
    containers = _compose(
        project,
        env_file,
        overlay,
        docker_env,
        "ps",
        "--all",
        "--quiet",
        "coturn",
        timeout=10,
    )
    container_id = containers.stdout.decode("ascii", errors="ignore").split()
    if containers.returncode != 0 or not container_id:
        return {
            "component": "coturn",
            "probe": "stun_binding_readiness",
            "status": "fail",
            "reason": "coturn_container_missing",
            "message": "disposable Compose 栈没有运行 coturn 容器；检查服务启动状态。",
        }
    inspected = subprocess.run(
        [
            shutil.which("docker") or "docker",
            "inspect",
            "--format",
            "{{.State.Status}}|{{.State.ExitCode}}|{{.HostConfig.NetworkMode}}|{{json .NetworkSettings.Networks}}",
            container_id[0],
        ],
        env=docker_env,
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        timeout=10,
    )
    try:
        _state, _exit, _network_mode, networks_json = inspected.stdout.decode("utf-8").strip().split("|", 3)
        addresses = json.loads(networks_json)
        if _state != "running":
            if os.environ.get("SCREENBRIDGE_LOCAL_SMOKE_DEBUG") == "1":
                logs = _compose(project, env_file, overlay, docker_env, "logs", "--no-color", "coturn", timeout=10)
                if logs.stdout or logs.stderr:
                    print(_safe_debug_detail(logs.stdout + b" " + logs.stderr, env_file, Path("/tmp"), ""), file=sys.stderr)
            return {
                "component": "coturn",
                "probe": "stun_binding_readiness",
                "status": "fail",
                "reason": "coturn_process_exited",
                "message": "coturn readiness 未通过：本地 disposable 容器已退出；检查 coturn 启动参数、证书读取和平台网络模式。",
            }
        coturn_ip = next(
            item.get("IPAddress", "")
            for name, item in addresses.items()
            if name.endswith("_screenbridge") and item.get("IPAddress")
        )
    except (json.JSONDecodeError, StopIteration, AttributeError, ValueError):
        coturn_ip = ""
    if inspected.returncode != 0 or not coturn_ip:
        if os.environ.get("SCREENBRIDGE_LOCAL_SMOKE_DEBUG") == "1":
            print(_safe_debug_detail(inspected.stdout + b" " + inspected.stderr, env_file, Path("/tmp"), ""), file=sys.stderr)
        return {
            "component": "coturn",
            "probe": "stun_binding_readiness",
            "status": "fail",
            "reason": "coturn_address_unavailable",
            "message": "无法读取 disposable coturn 的隔离容器地址；本地 STUN readiness 未验证。",
        }
    python = (
        "import secrets,socket,struct,sys\ntry:"
        "\n t=secrets.token_bytes(12);"
        "\n q=struct.pack('!HHI12s',1,0,0x2112A442,t);"
        "\n s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM);s.settimeout(2);"
        f"\n s.sendto(q,('{coturn_ip}',3478));"
        "\n r,_=s.recvfrom(2048);"
        "\n ok=(len(r)>=20 and struct.unpack('!HHI12s',r[:20])==(0x0101,len(r)-20,0x2112A442,t));"
        "\n print('stun_binding_ok' if ok else 'stun_response_invalid');sys.exit(0 if ok else 1)"
        "\nexcept socket.gaierror: print('coturn_dns_failure');sys.exit(2)"
        "\nexcept TimeoutError: print('stun_timeout');sys.exit(3)"
        "\nexcept OSError: print('stun_network_failure');sys.exit(4)"
    )
    network = f"{project}_screenbridge"
    try:
        result = subprocess.run(
            [
                "docker",
                "run",
                "--rm",
                "--network",
                f"{project}_screenbridge",
                "python:3.12-slim-bookworm",
                "python",
                "-c",
                python,
            ],
            env=docker_env,
            check=False,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=8,
        )
    except (OSError, subprocess.TimeoutExpired):
        return {
            "component": "coturn",
            "probe": "stun_binding_readiness",
            "status": "fail",
            "reason": "stun_probe_container_failed",
            "message": "coturn 独立网络 STUN 探测未完成；检查本地探测容器和 Compose 网络。",
        }
    if result.returncode != 0:
        outcome = result.stdout.strip().decode("ascii", errors="ignore")
        if outcome == "coturn_dns_failure":
            reason = "coturn_service_name_unresolved"
            message = "隔离 Compose 网络中无法解析 coturn 服务名；检查网络 alias 和服务连接。"
        elif outcome == "stun_network_failure":
            reason = "stun_socket_error"
            message = "coturn STUN 探测 socket 无法发送或读取数据；检查容器网络与 UDP 3478 监听。"
        else:
            reason = "stun_no_response"
            message = "coturn UDP STUN readiness 探测未收到有效响应；检查 coturn 进程、UDP 3478 监听和容器网络。"
        return {
            "component": "coturn",
            "probe": "stun_binding_readiness",
            "status": "fail",
            "reason": reason,
            "message": message,
        }
    if result.stdout.strip() != b"stun_binding_ok":
        return {
            "component": "coturn",
            "probe": "stun_binding_readiness",
            "status": "fail",
            "reason": "stun_response_invalid",
            "message": "coturn 返回了无效 STUN Binding 响应；检查端口与服务配置。",
        }
    return {
        "component": "coturn",
        "probe": "stun_binding_readiness",
        "status": "pass",
        "reason": "stun_binding_ok",
        "message": "coturn STUN Binding readiness 响应正常；未执行 TURN allocation 或 ICE relay 会话。",
    }


def run(restart_checks: bool = False) -> int:
    docker = shutil.which("docker")
    if not docker:
        return _emit_failure("docker_unavailable", "本地 disposable Compose 栈未启动；当前环境找不到 Docker CLI。")

    project = "screenbridge-smoke-" + uuid.uuid4().hex[:12]
    try:
        context_name = subprocess.run(
            [docker, "context", "show"], check=False, capture_output=True, text=True, timeout=10
        ).stdout.strip()
        context_host = subprocess.run(
            [docker, "context", "inspect", "--format", "{{.Endpoints.docker.Host}}", context_name],
            check=False,
            capture_output=True,
            text=True,
            timeout=10,
        ).stdout.strip()
    except (OSError, subprocess.TimeoutExpired):
        return _emit_failure("local_docker_context_unavailable", "无法解析本机 Docker context；未启动 Compose 栈。")
    if not context_name or not context_host.startswith("unix://"):
        return _emit_failure("local_docker_context_not_local", "当前 Docker context 不是本地 Unix socket；为避免远端部署副作用，未启动 Compose 栈。")

    reserved: set[int] = set()
    try:
        signal_port = _free_loopback_port(socket.SOCK_STREAM, reserved)
        wss_port = _free_loopback_port(socket.SOCK_STREAM, reserved)
        stun_port = _free_loopback_port(socket.SOCK_DGRAM, reserved)
    except OSError:
        return _emit_failure("loopback_port_unavailable", "无法为隔离 Compose 栈分配本机 loopback 测试端口。")

    checks: list[dict[str, str]] = []
    cleanup_ok = True
    with tempfile.TemporaryDirectory(prefix="screenbridge-connectivity-smoke-") as temp_name:
        temp = Path(temp_name)
        docker_config = temp / "docker-config"
        docker_config.mkdir(mode=0o700)
        docker_config_file = docker_config / "config.json"
        cli_plugin_dirs: list[str] = []
        original_config = Path(os.environ.get("DOCKER_CONFIG", str(Path.home() / ".docker"))) / "config.json"
        try:
            original_settings = json.loads(original_config.read_text(encoding="utf-8"))
            configured_plugin_dirs = original_settings.get("cliPluginsExtraDirs", [])
            if isinstance(configured_plugin_dirs, list):
                cli_plugin_dirs = [item for item in configured_plugin_dirs if isinstance(item, str)]
        except (OSError, json.JSONDecodeError):
            pass
        # Keep only plugin discovery paths. The operator's credential store and auth entries are
        # intentionally excluded so pulling test images cannot invoke a missing credential helper.
        _write_private(
            docker_config_file,
            json.dumps({"auths": {}, "cliPluginsExtraDirs": cli_plugin_dirs}),
        )
        docker_env = os.environ.copy()
        docker_env["DOCKER_CONFIG"] = str(docker_config)
        docker_env["DOCKER_HOST"] = context_host
        docker_env["COMPOSE_PROJECT_NAME"] = project
        docker_env.pop("DOCKER_CONTEXT", None)
        docker_env.pop("DOCKER_TLS_VERIFY", None)
        docker_env.pop("DOCKER_CERT_PATH", None)
        for name in tuple(docker_env):
            if name.startswith(("SCREENBRIDGE_", "TURN_", "SB_")):
                docker_env.pop(name)
        cert_dir = temp / "turn-certs"
        cert_dir.mkdir(mode=0o700)
        env_file = temp / "compose.env"
        overlay = temp / "compose.override.yml"
        ca_file = temp / "caddy-root.pem"
        signaling_binary = _build_signaling_binary(temp, docker_env)
        if signaling_binary is None:
            return _emit_failure(
                "signaling_build_failed",
                "未能用 Dockerfile 锁定的 rust:1.91-bookworm 构建信令服务；disposable 栈未启动。",
            )
        turn_secret = "screenbridge-local-test-" + uuid.uuid4().hex
        _write_private(
            env_file,
            "\n".join(
                (
                    "SCREENBRIDGE_SIGNAL_DOMAIN=localhost",
                    "SCREENBRIDGE_SIGNAL_URL=wss://localhost",
                    "TURN_REALM=localhost",
                    "TURN_EXTERNAL_IP=127.0.0.1",
                    f"TURN_SHARED_SECRET={turn_secret}",
                    "SCREENBRIDGE_TURN_URLS=stun:localhost:3478,turn:localhost:3478?transport=udp,turns:localhost:5349?transport=tcp",
                    f"SB_SIGNAL_LOCAL_PORT={signal_port}",
                    f"SB_WSS_LOCAL_PORT={wss_port}",
                    "SB_HTTP_LOCAL_PORT=0",
                    f"SB_STUN_LOCAL_PORT={stun_port}",
                    f"SB_TURN_CERT_DIR={cert_dir}",
                    f"SB_SIGNAL_BINARY={signaling_binary}",
                    "",
                )
            ),
        )
        _write_private(
            overlay,
            """services:
  signaling:
    build: !reset null
    image: debian:bookworm-slim
    user: "10001:10001"
    entrypoint: !override ["/usr/local/bin/screenbridge-signal"]
    volumes: !override
      - ${SB_SIGNAL_BINARY}:/usr/local/bin/screenbridge-signal:ro
    ports:
      - "127.0.0.1:${SB_SIGNAL_LOCAL_PORT}:8787/tcp"
  caddy:
    ports: !override
      - "127.0.0.1:${SB_HTTP_LOCAL_PORT}:80/tcp"
      - "127.0.0.1:${SB_WSS_LOCAL_PORT}:443/tcp"
  coturn:
    image: !override coturn/coturn:4.6.3
    network_mode: !reset null
    command: !override
      - -n
      - --log-file=stdout
      - --realm=${TURN_REALM:?set the TURN DNS name}
      - --use-auth-secret
      - --static-auth-secret=${TURN_SHARED_SECRET:?set a random TURN shared secret}
      - --external-ip=${TURN_EXTERNAL_IP:?set this server's public IPv4 address}
      - --listening-ip=0.0.0.0
      - --listening-port=3478
      - --tls-listening-port=5349
      - --min-port=49160
      - --max-port=49200
      - --cert=/etc/coturn/fullchain.pem
      - --pkey=/etc/coturn/privkey.pem
      - --no-cli
      - --no-multicast-peers
      - --fingerprint
    ports: !override
      - "127.0.0.1:${SB_STUN_LOCAL_PORT}:3478/udp"
      - "127.0.0.1:0:3478/tcp"
      - "127.0.0.1:0:5349/tcp"
    volumes: !override
      - ${SB_TURN_CERT_DIR}:/etc/coturn:ro
    networks:
      - screenbridge
""",
        )

        cert_command = [
            "openssl",
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            str(cert_dir / "privkey.pem"),
            "-out",
            str(cert_dir / "fullchain.pem"),
            "-days",
            "2",
            "-subj",
            "/CN=localhost",
            "-addext",
            "subjectAltName=DNS:localhost,IP:127.0.0.1",
        ]
        try:
            cert_result = subprocess.run(cert_command, check=False, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30)
        except (OSError, subprocess.TimeoutExpired):
            return _emit_failure("test_certificate_generation_failed", "本地测试证书生成失败；临时栈未启动。")
        if cert_result.returncode != 0:
            return _emit_failure("test_certificate_generation_failed", "本地测试证书生成失败；临时栈未启动。")
        # The coturn image drops privileges. The directory is a private temporary mount and the
        # throwaway test key must be readable by the service account to exercise TLS readiness.
        (cert_dir / "privkey.pem").chmod(0o644)
        (cert_dir / "fullchain.pem").chmod(0o644)

        try:
            configured = _compose(project, env_file, overlay, docker_env, "config", "--quiet", timeout=30)
            if configured.returncode != 0:
                if os.environ.get("SCREENBRIDGE_LOCAL_SMOKE_DEBUG") == "1":
                    print(_safe_debug_detail(configured.stderr, env_file, temp, project), file=sys.stderr)
                return _emit_failure("compose_configuration_invalid", "临时 Compose 配置校验失败；检查 Compose merge 与本机版本。")

            started = _compose(project, env_file, overlay, docker_env, "up", "--detach", "--build", timeout=900)
            if started.returncode != 0:
                if os.environ.get("SCREENBRIDGE_LOCAL_SMOKE_DEBUG") == "1":
                    print(_safe_debug_detail(started.stdout + b" " + started.stderr, env_file, temp, project), file=sys.stderr)
                return _emit_failure("disposable_stack_start_failed", "本地 disposable Compose 栈未能启动；详细容器输出已抑制以避免泄露配置。")

            if os.environ.get("SCREENBRIDGE_LOCAL_SMOKE_DEBUG") == "1":
                coturn_logs = _compose(project, env_file, overlay, docker_env, "logs", "--no-color", "coturn", timeout=30)
                if coturn_logs.stdout or coturn_logs.stderr:
                    print(_safe_debug_detail(coturn_logs.stdout + b" " + coturn_logs.stderr, env_file, temp, project), file=sys.stderr)
                coturn_ids = _compose(project, env_file, overlay, docker_env, "ps", "--all", "--quiet", "coturn", timeout=30)
                for container_id in coturn_ids.stdout.decode("ascii", errors="ignore").split():
                    inspected = subprocess.run(
                        [docker, "inspect", "--format", "{{.State.Status}} {{.State.ExitCode}} {{.State.Error}}", container_id],
                        env=docker_env,
                        check=False,
                        capture_output=True,
                        text=True,
                        timeout=10,
                    )
                    if inspected.returncode == 0:
                        print(inspected.stdout.strip(), file=sys.stderr)

            ca_result: subprocess.CompletedProcess[bytes] | None = None
            for _ in range(10):
                ca_path = _compose(
                    project,
                    env_file,
                    overlay,
                    docker_env,
                    "exec",
                    "-T",
                    "caddy",
                    "sh",
                    "-c",
                    "find /data -type f -path '*/authorities/local/root.crt' -print -quit",
                    timeout=30,
                )
                candidate = ca_path.stdout.decode("utf-8", errors="replace").strip()
                if ca_path.returncode == 0 and candidate.startswith("/data/"):
                    ca_result = _compose(
                        project,
                        env_file,
                        overlay,
                        docker_env,
                        "exec",
                        "-T",
                        "caddy",
                        "cat",
                        candidate,
                        timeout=30,
                    )
                    if ca_result.returncode == 0 and ca_result.stdout.startswith(b"-----BEGIN CERTIFICATE-----"):
                        break
                time.sleep(1.0)
            if ca_result is None or ca_result.returncode != 0 or not ca_result.stdout.startswith(b"-----BEGIN CERTIFICATE-----"):
                if os.environ.get("SCREENBRIDGE_LOCAL_SMOKE_DEBUG") == "1" and ca_result is not None:
                    print(_safe_debug_detail(ca_result.stderr, env_file, temp, project), file=sys.stderr)
                return _emit_failure("local_caddy_ca_unavailable", "无法取得临时 Caddy 内部 CA；未执行证书验证型 WSS 探测。")
            ca_file.write_bytes(ca_result.stdout)
            ca_file.chmod(0o600)

            signal_url = f"http://127.0.0.1:{signal_port}/healthz"
            wss_origin = f"wss://localhost:{wss_port}"
            for _ in range(6):
                health = probe_signaling_health(signal_url, TIMEOUT_SECONDS)
                stun = _probe_coturn_from_compose_network(project, env_file, overlay, docker_env)
                if health["status"] == "pass" and stun["status"] == "pass":
                    break
                if stun["reason"] != "stun_no_response":
                    break
                time.sleep(1.5)
            checks.extend([health, stun])

            wss: dict[str, str] | None = None
            for _ in range(5):
                wss = probe_caddy_wss(wss_origin, ca_file, TIMEOUT_SECONDS)
                if wss["status"] == "pass":
                    break
                time.sleep(1.0)
            assert wss is not None
            checks.insert(1, wss)

            missing_secret_env = temp / "missing-secret.env"
            _write_private(
                missing_secret_env,
                "\n".join(
                    line for line in env_file.read_text(encoding="utf-8").splitlines()
                    if not line.startswith("TURN_SHARED_SECRET=")
                ) + "\n",
            )
            bad_config = _compose(
                project,
                missing_secret_env,
                overlay,
                docker_env,
                "config",
                "--quiet",
                timeout=30,
            )
            checks.append(
                {
                    "component": "compose",
                    "probe": "missing_required_secret_rejected",
                    "status": "pass" if bad_config.returncode != 0 else "fail",
                    "reason": "missing_secret_rejected" if bad_config.returncode != 0 else "missing_secret_accepted",
                    "message": (
                        "Compose 正确拒绝缺少 TURN_SHARED_SECRET 的错误配置。"
                        if bad_config.returncode != 0
                        else "Compose 接受了缺少 TURN_SHARED_SECRET 的错误配置。"
                    ),
                }
            )
            if restart_checks and all(item["status"] == "pass" for item in checks):
                for recreate, action in ((False, "container_restart"), (True, "container_force_recreate")):
                    checks.append(check_recovery(
                        signal_url,
                        wss_origin,
                        ca_file,
                        action,
                        lambda recreate=recreate: _restart_signaling(
                            project, env_file, overlay, docker_env, recreate
                        ),
                    ))
        except (OSError, subprocess.TimeoutExpired):
            checks.append(
                {
                    "component": "compose",
                    "probe": "disposable_stack",
                    "status": "fail",
                    "reason": "compose_command_failed",
                    "message": "本地 Compose 探测执行失败；外部网络路径与 ICE/TURN 会话未检查。",
                }
            )
        finally:
            try:
                stopped = _compose(project, env_file, overlay, docker_env, "down", "--volumes", "--remove-orphans", timeout=60)
                cleanup_ok = stopped.returncode == 0
            except (OSError, subprocess.TimeoutExpired):
                cleanup_ok = False

    if not cleanup_ok:
        checks.append(
            {
                "component": "compose",
                "probe": "cleanup",
                "status": "fail",
                "reason": "temporary_stack_cleanup_failed",
                "message": "临时 Compose 栈清理未确认完成；请检查唯一命名的 screenbridge-smoke 项目。",
            }
        )
    result: dict[str, Any] = {
        "ready": bool(checks) and all(item["status"] == "pass" for item in checks) and cleanup_ok,
        "scope": "local_service_readiness_only",
        "internet_dns_and_end_to_end_ice_turn_session": "not_checked",
        "cleanup": "completed" if cleanup_ok else "needs_operator_check",
        "checks": checks,
    }
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 0 if result["ready"] else 1


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="在可丢弃本地 Compose 项目检查服务 readiness 与恢复")
    parser.add_argument("--restart-checks", action="store_true", help="额外验证 signaling restart/recreate 后丢弃邀请与房间")
    args = parser.parse_args()
    sys.exit(run(restart_checks=args.restart_checks))
