"""Separated signaling, reverse-proxy WSS, and coturn readiness probes.

Results intentionally contain no endpoint values, invite codes, credentials, raw response bodies,
or exception text. A successful probe does not imply public reachability or an ICE/TURN session.
"""

from __future__ import annotations

import base64
import hashlib
import http.client
import json
import secrets
import socket
import ssl
import struct
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any


_WEBSOCKET_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
_STUN_MAGIC_COOKIE = 0x2112A442


def _result(component: str, probe: str, okay: bool, reason: str, message: str) -> dict[str, str]:
    return {
        "component": component,
        "probe": probe,
        "status": "pass" if okay else "fail",
        "reason": reason,
        "message": message,
    }


def probe_signaling_health(url: str, timeout: float = 3.0) -> dict[str, str]:
    request = urllib.request.Request(url, method="GET", headers={"Accept": "application/json"})
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            status = response.status
            body = response.read(4096)
    except urllib.error.HTTPError as error:
        return _result(
            "signaling",
            "healthz",
            False,
            "health_http_status",
            f"信令 /healthz 返回 HTTP {error.code}；检查服务状态和反向代理上游。",
        )
    except (urllib.error.URLError, TimeoutError, OSError, ValueError):
        return _result(
            "signaling",
            "healthz",
            False,
            "health_unreachable",
            "信令 /healthz 未响应；检查服务进程、监听地址和容器网络。",
        )

    if status != 200:
        return _result(
            "signaling",
            "healthz",
            False,
            "health_http_status",
            f"信令 /healthz 返回 HTTP {status}；检查服务状态和反向代理上游。",
        )
    try:
        payload = json.loads(body)
    except (json.JSONDecodeError, UnicodeDecodeError):
        payload = None
    if not isinstance(payload, dict) or payload.get("status") != "ok":
        return _result(
            "signaling",
            "healthz",
            False,
            "health_body_invalid",
            "信令 /healthz 返回内容不是预期的健康响应。",
        )
    return _result("signaling", "healthz", True, "health_ok", "信令 /healthz 健康响应正常。")


def _new_local_invite(https_origin: str, tls_context: ssl.SSLContext, timeout: float) -> str:
    request = urllib.request.Request(
        urllib.parse.urljoin(https_origin.rstrip("/") + "/", "v1/invites"),
        data=b"",
        headers={"Accept": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(request, context=tls_context, timeout=timeout) as response:
        if response.status != 201:
            raise ValueError("invite_http_status")
        payload = json.loads(response.read(4096))
    code = payload.get("code") if isinstance(payload, dict) else None
    if not isinstance(code, str) or len(code) < 16:
        raise ValueError("invite_response_invalid")
    return code


def _websocket_upgrade(
    wss_origin: str,
    invite_code: str,
    tls_context: ssl.SSLContext,
    timeout: float,
) -> bool:
    parsed = urllib.parse.urlsplit(wss_origin)
    if parsed.scheme.lower() != "wss" or not parsed.hostname:
        raise ValueError("wss_origin_invalid")
    host = parsed.hostname
    port = parsed.port or 443
    path = "/v1/ice/ws?role=host"
    key = base64.b64encode(secrets.token_bytes(16)).decode("ascii")
    expected_accept = base64.b64encode(hashlib.sha1((key + _WEBSOCKET_GUID).encode("ascii")).digest()).decode("ascii")
    raw = socket.create_connection((host, port), timeout=timeout)
    with tls_context.wrap_socket(raw, server_hostname=host) as connection:
        request = (
            f"GET {path} HTTP/1.1\r\n"
            f"Host: {host}:{port}\r\n"
            "Upgrade: websocket\r\n"
            "Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            "Sec-WebSocket-Version: 13\r\n"
            f"Authorization: Bearer {invite_code}\r\n"
            "Origin: https://localhost\r\n\r\n"
        )
        connection.sendall(request.encode("ascii"))
        response = bytearray()
        while b"\r\n\r\n" not in response and len(response) < 16_384:
            chunk = connection.recv(2048)
            if not chunk:
                break
            response.extend(chunk)
        if b"\r\n\r\n" not in response:
            return False
        header_block = bytes(response).split(b"\r\n\r\n", 1)[0].decode("latin-1")
        lines = header_block.split("\r\n")
        if not lines or " 101 " not in f" {lines[0]} ":
            return False
        headers: dict[str, str] = {}
        for line in lines[1:]:
            name, separator, value = line.partition(":")
            if separator:
                headers[name.strip().lower()] = value.strip()
        connection_header = {token.strip().lower() for token in headers.get("connection", "").split(",")}
        return (
            headers.get("upgrade", "").lower() == "websocket"
            and "upgrade" in connection_header
            and headers.get("sec-websocket-accept") == expected_accept
        )


def probe_caddy_wss(
    wss_origin: str,
    ca_file: Path | None = None,
    timeout: float = 3.0,
) -> dict[str, str]:
    parsed = urllib.parse.urlsplit(wss_origin)
    if parsed.scheme.lower() != "wss" or not parsed.hostname:
        return _result(
            "caddy",
            "wss_handshake",
            False,
            "wss_origin_invalid",
            "Caddy WSS 地址格式无效；应使用 wss:// 主机名和端口。",
        )
    https_origin = urllib.parse.urlunsplit(("https", parsed.netloc, "", "", ""))
    try:
        tls_context = ssl.create_default_context(cafile=str(ca_file) if ca_file else None)
        invite_code = _new_local_invite(https_origin, tls_context, timeout)
        upgraded = _websocket_upgrade(wss_origin, invite_code, tls_context, timeout)
    except urllib.error.HTTPError as error:
        return _result(
            "caddy",
            "wss_handshake",
            False,
            "invite_http_status",
            f"经 Caddy 创建本地探测邀请失败（HTTP {error.code}）；检查 /v1/invites 反向代理路由。",
        )
    except (urllib.error.URLError, TimeoutError, OSError, ssl.SSLError, ValueError, json.JSONDecodeError):
        return _result(
            "caddy",
            "wss_handshake",
            False,
            "wss_tls_or_upgrade_failed",
            "Caddy WSS TLS 或 WebSocket 握手失败；检查证书信任、/v1 路由和 signaling 上游。",
        )
    if not upgraded:
        return _result(
            "caddy",
            "wss_handshake",
            False,
            "wss_upgrade_rejected",
            "Caddy 未完成 WebSocket 101 握手；检查 Upgrade 转发和 signaling 服务状态。",
        )
    return _result(
        "caddy",
        "wss_handshake",
        True,
        "wss_upgrade_ok",
        "Caddy TLS 验证和 signaling WebSocket 101 握手正常；该结果不代表公网或 ICE 会话通过。",
    )


def probe_coturn_stun(host: str, port: int, timeout: float = 2.0) -> dict[str, str]:
    transaction = secrets.token_bytes(12)
    request = struct.pack("!HHI12s", 0x0001, 0, _STUN_MAGIC_COOKIE, transaction)
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as client:
            client.settimeout(timeout)
            client.sendto(request, (host, port))
            response, _ = client.recvfrom(2048)
    except (TimeoutError, OSError, ValueError):
        return _result(
            "coturn",
            "stun_binding_readiness",
            False,
            "stun_no_response",
            "coturn UDP STUN readiness 探测未收到响应；检查 coturn 进程、UDP 3478 监听和本地防火墙。",
        )

    if len(response) < 20:
        valid = False
    else:
        message_type, message_length, cookie, response_transaction = struct.unpack("!HHI12s", response[:20])
        valid = (
            message_type == 0x0101
            and cookie == _STUN_MAGIC_COOKIE
            and response_transaction == transaction
            and message_length <= len(response) - 20
        )
    if not valid:
        return _result(
            "coturn",
            "stun_binding_readiness",
            False,
            "stun_response_invalid",
            "coturn 返回了无效 STUN Binding 响应；检查端口转发和服务监听配置。",
        )
    return _result(
        "coturn",
        "stun_binding_readiness",
        True,
        "stun_binding_ok",
        "coturn STUN Binding readiness 响应正常；未执行 TURN allocation 或 ICE relay 会话。",
    )


def run_probes(
    signal_health_url: str,
    wss_origin: str,
    stun_host: str,
    stun_port: int,
    ca_file: Path | None = None,
    timeout: float = 3.0,
) -> dict[str, Any]:
    checks = [
        probe_signaling_health(signal_health_url, timeout),
        probe_caddy_wss(wss_origin, ca_file, timeout),
        probe_coturn_stun(stun_host, stun_port, timeout),
    ]
    return {
        "ready": all(item["status"] == "pass" for item in checks),
        "scope": "local_service_readiness_only",
        "internet_dns_and_end_to_end_ice_turn_session": "not_checked",
        "checks": checks,
    }
