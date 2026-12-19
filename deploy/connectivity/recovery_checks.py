"""Black-box recovery checks for the disposable signaling service.

Only synthetic negotiation messages and throwaway invitations are used. Reports contain booleans,
reason identifiers and timing; invitations, TURN credentials and message bodies stay in memory.
"""

from __future__ import annotations

import base64
import hashlib
import json
import secrets
import socket
import ssl
import struct
import time
import urllib.parse
from collections.abc import Callable
from contextlib import ExitStack
from pathlib import Path
from typing import Any

from probes import _new_local_invite, probe_signaling_health


class ProbeWebSocket:
    """Small bounded WSS client for the local recovery experiment, not a production adapter."""

    def __init__(self, connection: socket.socket, buffered: bytes = b""):
        self.connection = connection
        self.buffered = bytearray(buffered)

    @classmethod
    def open(
        cls, origin: str, code: str, role: str, tls: ssl.SSLContext, timeout: float = 3.0
    ) -> ProbeWebSocket:
        parsed = urllib.parse.urlsplit(origin)
        if parsed.scheme != "wss" or not parsed.hostname or role not in ("host", "viewer"):
            raise ValueError("invalid_recovery_probe_target")
        host, port = parsed.hostname, parsed.port or 443
        key = base64.b64encode(secrets.token_bytes(16)).decode("ascii")
        expected = base64.b64encode(
            hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode("ascii")).digest()
        ).decode("ascii")
        raw = socket.create_connection((host, port), timeout=timeout)
        try:
            connection = tls.wrap_socket(raw, server_hostname=host)
        except BaseException:
            raw.close()
            raise
        try:
            request = (
                f"GET /v1/ice/ws?role={role} HTTP/1.1\r\n"
                f"Host: {host}:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n"
                f"Authorization: Bearer {code}\r\n\r\n"
            )
            connection.sendall(request.encode("ascii"))
            response = bytearray()
            while b"\r\n\r\n" not in response:
                if len(response) > 16_384:
                    raise ValueError("upgrade_headers_too_large")
                chunk = connection.recv(2048)
                if not chunk:
                    raise EOFError("upgrade_closed")
                response.extend(chunk)
            header, remainder = bytes(response).split(b"\r\n\r\n", 1)
            lines = header.decode("latin-1").split("\r\n")
            headers = {
                name.strip().lower(): value.strip()
                for line in lines[1:]
                for name, separator, value in [line.partition(":")]
                if separator
            }
            if (
                len(lines[0].split()) < 2
                or lines[0].split()[1] != "101"
                or headers.get("sec-websocket-accept") != expected
                or headers.get("upgrade", "").lower() != "websocket"
                or "upgrade" not in headers.get("connection", "").lower().split(", ")
            ):
                raise ValueError("upgrade_not_validated")
            return cls(connection, remainder)
        except BaseException:
            connection.close()
            raise

    def close(self) -> None:
        self.connection.close()

    def __enter__(self) -> ProbeWebSocket:
        return self

    def __exit__(self, *_args: Any) -> None:
        self.close()

    def _read_exact(self, count: int) -> bytes:
        while len(self.buffered) < count:
            chunk = self.connection.recv(min(65_536, count - len(self.buffered)))
            if not chunk:
                raise EOFError("websocket_closed")
            self.buffered.extend(chunk)
        result = bytes(self.buffered[:count])
        del self.buffered[:count]
        return result

    def receive(self) -> tuple[int, bytes]:
        first, second = self._read_exact(2)
        if not first & 0x80 or first & 0x70 or second & 0x80:
            raise ValueError("unexpected_websocket_frame")
        opcode, size = first & 0x0F, second & 0x7F
        if size == 126:
            size = struct.unpack("!H", self._read_exact(2))[0]
        elif size == 127:
            size = struct.unpack("!Q", self._read_exact(8))[0]
        if size > 65_536 or (opcode >= 8 and size > 125):
            raise ValueError("websocket_frame_too_large")
        if opcode not in (1, 8, 9, 10):
            raise ValueError("unexpected_websocket_opcode")
        return opcode, self._read_exact(size)

    def send(self, opcode: int, payload: bytes) -> None:
        if len(payload) > 65_536 or (opcode >= 8 and len(payload) > 125):
            raise ValueError("websocket_payload_too_large")
        mask = secrets.token_bytes(4)
        if len(payload) < 126:
            header = bytes([0x80 | opcode, 0x80 | len(payload)])
        elif len(payload) <= 65_535:
            header = bytes([0x80 | opcode, 0xFE]) + struct.pack("!H", len(payload))
        else:
            header = bytes([0x80 | opcode, 0xFF]) + struct.pack("!Q", len(payload))
        self.connection.sendall(header + mask + bytes(value ^ mask[index % 4] for index, value in enumerate(payload)))

    def send_json(self, message: dict[str, Any]) -> None:
        self.send(1, json.dumps(message).encode("utf-8"))

    def receive_json(self) -> dict[str, Any]:
        for _ in range(8):
            opcode, payload = self.receive()
            if opcode == 9:
                self.send(10, payload)
            elif opcode == 1:
                message = json.loads(payload)
                if not isinstance(message, dict):
                    raise ValueError("unexpected_signal_message")
                return message
            elif opcode == 8:
                raise EOFError("websocket_closed")
        raise ValueError("signal_message_not_received")

    def barrier(self) -> None:
        """Confirm the service processed preceding frames, without reading the peer socket."""
        token = secrets.token_bytes(12)
        self.send(9, token)
        for _ in range(8):
            opcode, payload = self.receive()
            if opcode == 10 and payload == token:
                return
            if opcode == 9:
                self.send(10, payload)
            if opcode == 8:
                raise EOFError("websocket_closed")
        raise ValueError("barrier_pong_not_received")

    def closed_after_restart(self) -> bool:
        """Old socket may drain already-written frames; none is treated as a new session."""
        try:
            for _ in range(8):
                opcode, _ = self.receive()
                if opcode == 8:
                    return True
        except (EOFError, ConnectionError, ssl.SSLError):
            return True
        except (TimeoutError, OSError, ValueError):
            return False
        return False


def check_recovery(
    health_url: str,
    wss_origin: str,
    ca_file: Path,
    action: str,
    restart: Callable[[], bool],
) -> dict[str, Any]:
    """Check discarded invitations/rooms and a new room around a confirmed process restart."""
    result: dict[str, Any] = {
        "component": "signaling",
        "probe": action,
        "status": "fail",
        "reason": "recovery_not_completed",
        "message": "本地信令恢复检查未完成；应重新邀请，不恢复旧房间。",
        "health_recovered": False,
        "process_replaced": False,
        "old_transport_closed": False,
        "unused_invite_rejected": False,
        "old_room_rejected": False,
        "new_room_and_message_passed": False,
        "unread_old_message_not_replayed": False,
    }
    try:
        tls = ssl.create_default_context(cafile=str(ca_file))
        parsed = urllib.parse.urlsplit(wss_origin)
        https_origin = urllib.parse.urlunsplit(("https", parsed.netloc, "", "", ""))
        with ExitStack() as stack:
            unused_invite = _new_local_invite(https_origin, tls, 3)
            room_invite = _new_local_invite(https_origin, tls, 3)
            old_host = stack.enter_context(ProbeWebSocket.open(wss_origin, room_invite, "host", tls))
            old_viewer = stack.enter_context(ProbeWebSocket.open(wss_origin, room_invite, "viewer", tls))
            if old_host.receive_json().get("type") != "peer_ready" or old_viewer.receive_json().get("type") != "peer_ready":
                raise ValueError("old_room_not_paired")
            old_marker = "v=0\r\na=screenbridge-disposable-before-restart\r\n"
            old_host.send_json({"type": "offer", "sdp": old_marker})
            old_host.barrier()
            # Deliberately leave old_viewer's synthetic offer unread before restarting PID 1.
            started = time.monotonic()
            if not restart():
                result["reason"] = "process_restart_unconfirmed"
                return result
            result["process_replaced"] = True
            for _ in range(20):
                if probe_signaling_health(health_url, timeout=1)["status"] == "pass":
                    result["health_recovered"] = True
                    result["health_recovery_ms"] = round((time.monotonic() - started) * 1000)
                    break
                time.sleep(0.25)
            if not result["health_recovered"]:
                result["reason"] = "health_did_not_recover"
                return result
            result["old_transport_closed"] = old_host.closed_after_restart() and old_viewer.closed_after_restart()
            for code, field in ((unused_invite, "unused_invite_rejected"), (room_invite, "old_room_rejected")):
                with ProbeWebSocket.open(wss_origin, code, "host", tls) as rejected:
                    message = rejected.receive_json()
                    result[field] = message.get("type") == "error" and message.get("reason") == "邀请码不存在或已使用"
            new_invite = _new_local_invite(https_origin, tls, 3)
            with (
                ProbeWebSocket.open(wss_origin, new_invite, "host", tls) as host,
                ProbeWebSocket.open(wss_origin, new_invite, "viewer", tls) as viewer,
            ):
                host_ready = host.receive_json()
                viewer_ready = viewer.receive_json()
                fresh_marker = "v=0\r\na=screenbridge-disposable-after-restart\r\n"
                host.send_json({"type": "offer", "sdp": fresh_marker})
                forwarded = viewer.receive_json()
                result["new_room_and_message_passed"] = (
                    host_ready.get("type") == "peer_ready"
                    and viewer_ready.get("type") == "peer_ready"
                    and forwarded == {"type": "offer", "sdp": fresh_marker}
                )
                result["unread_old_message_not_replayed"] = (
                    result["old_room_rejected"]
                    and host_ready.get("type") == "peer_ready"
                    and viewer_ready.get("type") == "peer_ready"
                    and forwarded.get("sdp") != old_marker
                    and result["new_room_and_message_passed"]
                )
        passed = all(value for key, value in result.items() if isinstance(value, bool))
        result.update(
            status="pass" if passed else "fail",
            reason="ephemeral_state_discarded" if passed else "recovery_invariant_failed",
            message=(
                "本地信令进程重启后 health 恢复；旧邀请、房间和未读取协商消息未恢复，新邀请与协商可用。"
                if passed
                else "本地信令恢复检查有失败项；不得恢复旧房间，应检查服务并重新邀请。"
            ),
        )
    except (OSError, EOFError, ValueError, TimeoutError):
        result["reason"] = "recovery_probe_failed"
        result["message"] = "本地信令恢复探测失败；详细邀请和协商内容未输出，应检查服务并重新邀请。"
    return result
