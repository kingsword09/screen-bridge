#!/usr/bin/env python3
"""Static production-config checks for the self-hosted connectivity stack.

The command emits check identifiers and fixed, sanitized explanations. It never prints .env
values, certificate contents, private-key data, Compose's expanded configuration, or raw subprocess
errors. It does not test DNS/network reachability or an ICE/TURN session.
"""

from __future__ import annotations

import argparse
import datetime as dt
import ipaddress
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any


ROOT = Path(__file__).resolve().parent
DEFAULT_CERT_MIN_VALID_DAYS = 14
REQUIRED_ENV = (
    "SCREENBRIDGE_SIGNAL_DOMAIN",
    "SCREENBRIDGE_SIGNAL_URL",
    "TURN_REALM",
    "TURN_EXTERNAL_IP",
    "TURN_SHARED_SECRET",
    "SCREENBRIDGE_TURN_URLS",
)
DNS_RE = re.compile(
    r"^(?=.{1,253}$)(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?\.)+"
    r"[A-Za-z]{2,63}\.?$"
)
TURN_URL_RE = re.compile(
    r"^(?P<scheme>stun|stuns|turn|turns):(?://)?(?P<host>[^:/?#,]+)"
    r"(?::(?P<port>[0-9]+))?(?:[?#].*)?$",
    re.IGNORECASE,
)
COMPOSE_VAR_RE = re.compile(r"\$\{([A-Za-z_][A-Za-z0-9_]*)(?::[-?][^}]*)?\}")
PLACEHOLDER_DOMAINS = ("example.com", "example.net", "example.org", "invalid", "test")


def parse_env_file(path: Path) -> tuple[dict[str, str], list[str]]:
    values: dict[str, str] = {}
    errors: list[str] = []
    try:
        lines = path.read_text(encoding="utf-8").splitlines()
    except OSError:
        return {}, ["env_file_unreadable"]

    for line in lines:
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        if "=" not in stripped:
            errors.append("env_line_invalid")
            continue
        key, value = stripped.split("=", 1)
        key = key.strip()
        if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", key):
            errors.append("env_key_invalid")
            continue
        if key in values:
            errors.append("env_key_duplicated")
            continue
        value = value.strip()
        if len(value) >= 2 and value[0] == value[-1] and value[0] in ("'", '"'):
            value = value[1:-1]
        elif " #" in value:
            value = value.split(" #", 1)[0].rstrip()
        values[key] = value
    return values, errors


def _is_dns_name(value: str) -> bool:
    if not DNS_RE.fullmatch(value):
        return False
    normalized = value.rstrip(".").lower()
    return not any(
        normalized == suffix or normalized.endswith("." + suffix)
        for suffix in PLACEHOLDER_DOMAINS
    )


def _host_matches(pattern: str, hostname: str) -> bool:
    pattern = pattern.rstrip(".").lower()
    hostname = hostname.rstrip(".").lower()
    if pattern.startswith("*."):
        suffix = pattern[2:]
        return hostname.endswith("." + suffix) and hostname.count(".") == suffix.count(".") + 1
    return pattern == hostname


def _check_certificate(
    cert_path: Path, expected_dns: str, min_valid_days: int = DEFAULT_CERT_MIN_VALID_DAYS
) -> tuple[bool, str]:
    if not cert_path.is_file():
        return False, "certificate_missing"
    try:
        result = subprocess.run(
            ["openssl", "x509", "-in", str(cert_path), "-noout", "-dates", "-ext", "subjectAltName"],
            check=False,
            capture_output=True,
            text=True,
        )
    except OSError:
        return False, "openssl_unavailable"
    if result.returncode != 0:
        return False, "certificate_unreadable"

    dates: dict[str, dt.datetime] = {}
    for key, value in re.findall(r"^(notBefore|notAfter)=(.+)$", result.stdout, re.MULTILINE):
        try:
            dates[key] = dt.datetime.strptime(value, "%b %d %H:%M:%S %Y %Z").replace(
                tzinfo=dt.timezone.utc
            )
        except ValueError:
            return False, "certificate_dates_invalid"
    if "notBefore" not in dates or "notAfter" not in dates:
        return False, "certificate_dates_missing"

    now = dt.datetime.now(dt.timezone.utc)
    if dates["notBefore"] > now:
        return False, "certificate_not_yet_valid"
    if dates["notAfter"] <= now:
        return False, "certificate_expired"

    sans: list[str] = []
    in_san = False
    for line in result.stdout.splitlines():
        if line.startswith("X509v3 Subject Alternative Name:"):
            in_san = True
            continue
        if in_san:
            sans.extend(re.findall(r"DNS:([^,\s]+)", line))
    if not any(_host_matches(san, expected_dns) for san in sans):
        return False, "certificate_dns_name_mismatch"
    if dates["notAfter"] <= now + dt.timedelta(days=min_valid_days):
        return False, "certificate_expires_soon"
    return True, "certificate_valid"


def _certificate_message(component: str, reason: str, min_valid_days: int) -> str:
    prefix = "HTTPS/signaling 证书" if component == "https_certificate" else "TURN TLS 证书"
    explanations = {
        "certificate_valid": f"有效，且剩余有效期超过 {min_valid_days} 天。",
        "certificate_expires_soon": f"将在 {min_valid_days} 天检查窗口内到期；请续期并重新验证，readiness 保持失败。",
        "certificate_expired": "已过期；请续期或回滚到仍有效的证书，readiness 保持失败。",
        "certificate_not_yet_valid": "尚未生效；检查部署时钟和证书生效时间。",
        "certificate_missing": "文件缺失；请检查证书挂载。",
        "certificate_unreadable": "无法解析；检查 PEM 格式和文件访问权限。",
        "certificate_dns_name_mismatch": "SAN 与该服务配置不匹配；请部署对应服务的证书。",
        "certificate_dates_invalid": "有效期格式无法解析。",
        "certificate_dates_missing": "缺少可验证的有效期。",
        "openssl_unavailable": "无法检查；当前环境找不到 OpenSSL。",
        "https_certificate_path_not_supplied": "路径未提供；自动 HTTPS 配置不能替代实际证书检查。",
        "signal_dns_name_invalid": "无法检查；signaling DNS 配置无效。",
        "turn_dns_name_invalid": "无法检查；TURN DNS 配置无效。",
        "certificate_window_invalid": "检查窗口无效；应为 1 至 3650 的整数天数。",
    }
    return prefix + explanations.get(reason, "检查失败；请检查证书配置。")


def _turn_key_matches(cert_path: Path, key_path: Path) -> tuple[bool, str]:
    if not key_path.is_file():
        return False, "turn_private_key_missing"
    try:
        cert_pub = subprocess.run(
            ["openssl", "x509", "-in", str(cert_path), "-pubkey", "-noout"],
            check=False,
            capture_output=True,
        )
        if cert_pub.returncode != 0:
            return False, "turn_certificate_unreadable"
        cert_der = subprocess.run(
            ["openssl", "pkey", "-pubin", "-outform", "DER"],
            input=cert_pub.stdout,
            check=False,
            capture_output=True,
        )
        key_der = subprocess.run(
            ["openssl", "pkey", "-in", str(key_path), "-pubout", "-outform", "DER"],
            check=False,
            capture_output=True,
        )
    except OSError:
        return False, "openssl_unavailable"
    if cert_der.returncode != 0 or key_der.returncode != 0:
        return False, "turn_private_key_unreadable"
    if cert_der.stdout != key_der.stdout:
        return False, "turn_private_key_mismatch"
    return True, "turn_private_key_matches"


def _ports_are_declared(compose_text: str) -> bool:
    caddy_ports = all(
        re.search(rf"['\"]?{port}:{port}/{proto}['\"]?", compose_text)
        for port, proto in ((80, "tcp"), (443, "tcp"))
    )
    coturn_section = compose_text.split("  coturn:", 1)
    if len(coturn_section) != 2:
        return False
    coturn = coturn_section[1]
    coturn_host_network = re.search(r"(?m)^\s+network_mode:\s*host\s*$", coturn) is not None
    listeners = all(
        flag in coturn
        for flag in (
            "--listening-port=3478",
            "--tls-listening-port=5349",
            "--min-port=49160",
            "--max-port=49200",
        )
    )
    transports = "--no-udp" not in coturn and "--no-tcp" not in coturn
    return caddy_ports and coturn_host_network and listeners and transports


def _compose_interpolates(
    compose_path: Path,
    env_path: Path,
    compose_text: str,
    values: dict[str, str],
    docker_bin: str | None,
) -> tuple[bool, str]:
    referenced = set(COMPOSE_VAR_RE.findall(compose_text))
    missing = referenced - {key for key, value in values.items() if value}
    if missing:
        return False, "compose_variable_missing"
    if not docker_bin:
        return False, "docker_compose_unavailable"
    process_env = os.environ.copy()
    process_env.update(values)
    try:
        result = subprocess.run(
            [docker_bin, "compose", "--env-file", str(env_path), "-f", str(compose_path), "config", "--quiet"],
            check=False,
            capture_output=True,
            text=True,
            env=process_env,
        )
    except OSError:
        return False, "docker_compose_unavailable"
    if result.returncode != 0:
        return False, "compose_interpolation_invalid"
    return True, "compose_interpolation_valid"


def run_preflight(
    env_path: Path,
    compose_path: Path,
    https_cert: Path | None,
    turn_cert: Path,
    turn_key: Path,
    docker_bin: str | None = None,
    cert_min_valid_days: int = DEFAULT_CERT_MIN_VALID_DAYS,
) -> dict[str, Any]:
    checks: list[dict[str, str]] = []

    def add(name: str, okay: bool, reason: str) -> None:
        checks.append({"check": name, "status": "pass" if okay else "fail", "reason": reason})

    def add_certificate(name: str, okay: bool, reason: str) -> None:
        add(name, okay, reason)
        checks[-1]["severity"] = "info" if okay else ("warning" if reason == "certificate_expires_soon" else "error")
        checks[-1]["message"] = _certificate_message(name, reason, cert_min_valid_days)

    window_valid = type(cert_min_valid_days) is int and 1 <= cert_min_valid_days <= 3650
    add("certificate_validity_window", window_valid, "certificate_window_valid" if window_valid else "certificate_window_invalid")
    checks[-1]["scope"] = "minimum_remaining_days_parameter_only"
    checks[-1]["message"] = (
        "仅校验最低剩余有效期天数参数是否为 1–3650 的整数；不表示任何实际证书文件已检查或通过。"
        if window_valid
        else "最低剩余有效期天数参数无效；本次未检查证书文件。"
    )

    values, env_errors = parse_env_file(env_path)
    add("env_file", not env_errors, env_errors[0] if env_errors else "env_file_readable")

    missing = [key for key in REQUIRED_ENV if not values.get(key, "").strip()]
    add("required_values", not missing and not env_errors, "required_values_present" if not missing and not env_errors else "required_value_missing")

    signal_domain = values.get("SCREENBRIDGE_SIGNAL_DOMAIN", "").strip()
    turn_realm = values.get("TURN_REALM", "").strip()
    signal_dns_ok = _is_dns_name(signal_domain)
    turn_dns_ok = _is_dns_name(turn_realm)
    add("signal_dns_name", signal_dns_ok, "dns_name_valid" if signal_dns_ok else "dns_name_invalid_or_placeholder")
    add("turn_dns_name", turn_dns_ok, "dns_name_valid" if turn_dns_ok else "dns_name_invalid_or_placeholder")

    signal_url = values.get("SCREENBRIDGE_SIGNAL_URL", "").strip()
    signal_url_match = re.fullmatch(r"wss://([^/:?#]+)(?::443)?(?:/[^?#]*)?", signal_url, re.IGNORECASE)
    signal_url_ok = bool(
        signal_url_match
        and signal_dns_ok
        and signal_url_match.group(1).rstrip(".").lower() == signal_domain.rstrip(".").lower()
    )
    add("signal_url", signal_url_ok, "wss_origin_matches_signal_domain" if signal_url_ok else "wss_origin_invalid_or_mismatched")

    turn_urls = [item.strip() for item in values.get("SCREENBRIDGE_TURN_URLS", "").split(",") if item.strip()]
    parsed_turn_urls = [TURN_URL_RE.fullmatch(item) for item in turn_urls]
    turn_urls_ok = bool(turn_urls) and all(parsed_turn_urls)
    if turn_urls_ok and turn_dns_ok:
        for parsed in parsed_turn_urls:
            assert parsed is not None
            port = parsed.group("port")
            expected_port = "5349" if parsed.group("scheme").lower() == "turns" else "3478"
            if parsed.group("host").rstrip(".").lower() != turn_realm.rstrip(".").lower() or port != expected_port:
                turn_urls_ok = False
                break
    add("turn_urls", turn_urls_ok, "turn_urls_match_realm" if turn_urls_ok else "turn_urls_invalid_or_mismatched")

    external_ip = values.get("TURN_EXTERNAL_IP", "").strip()
    try:
        ip = ipaddress.ip_address(external_ip)
        public_ip_ok = isinstance(ip, ipaddress.IPv4Address) and ip.is_global
    except ValueError:
        public_ip_ok = False
    add("turn_public_ipv4", public_ip_ok, "public_ipv4_valid" if public_ip_ok else "public_ipv4_invalid_or_non_global")

    secret = values.get("TURN_SHARED_SECRET", "")
    secret_ok = len(secret.encode("utf-8")) >= 32 and not any(
        marker in secret.lower() for marker in ("replace", "changeme", "example", "placeholder")
    )
    add("turn_shared_secret", secret_ok, "secret_present" if secret_ok else "secret_missing_or_too_short")

    if not window_valid:
        https_cert_ok, https_reason = False, "certificate_window_invalid"
    elif https_cert is None:
        https_cert_ok, https_reason = False, "https_certificate_path_not_supplied"
    elif signal_dns_ok:
        https_cert_ok, https_reason = _check_certificate(https_cert, signal_domain, cert_min_valid_days)
    else:
        https_cert_ok, https_reason = False, "signal_dns_name_invalid"
    add_certificate("https_certificate", https_cert_ok, https_reason)

    if not window_valid:
        turn_cert_ok, turn_cert_reason = False, "certificate_window_invalid"
    elif turn_dns_ok:
        turn_cert_ok, turn_cert_reason = _check_certificate(turn_cert, turn_realm, cert_min_valid_days)
    else:
        turn_cert_ok, turn_cert_reason = False, "turn_dns_name_invalid"
    add_certificate("turn_certificate", turn_cert_ok, turn_cert_reason)

    if turn_cert_ok:
        key_ok, key_reason = _turn_key_matches(turn_cert, turn_key)
    else:
        key_ok, key_reason = False, "turn_certificate_invalid"
    add("turn_private_key", key_ok, key_reason)

    try:
        compose_text = compose_path.read_text(encoding="utf-8")
        compose_readable = True
    except OSError:
        compose_text = ""
        compose_readable = False
    add("compose_file", compose_readable, "compose_file_readable" if compose_readable else "compose_file_unreadable")

    ports_ok = compose_readable and _ports_are_declared(compose_text)
    add("required_ports", ports_ok, "required_tcp_udp_ports_declared" if ports_ok else "required_tcp_udp_ports_missing")

    if compose_readable and not env_errors:
        compose_ok, compose_reason = _compose_interpolates(
            compose_path, env_path, compose_text, values, docker_bin or shutil.which("docker")
        )
    else:
        compose_ok, compose_reason = False, "compose_or_env_unreadable"
    add("compose_interpolation", compose_ok, compose_reason)

    ready = all(item["status"] == "pass" for item in checks)
    return {
        "ready": ready,
        "scope": "static_configuration_only",
        "external_dns_https_wss_turn_ice_session": "not_checked",
        "checks": checks,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="脱敏检查 ScreenBridge 自托管公网服务配置")
    parser.add_argument("--env-file", type=Path, default=ROOT / ".env")
    parser.add_argument("--compose-file", type=Path, default=ROOT / "compose.yml")
    parser.add_argument("--https-cert", type=Path, help="Caddy 已签发的 signaling TLS fullchain PEM；不会读取或输出私钥")
    parser.add_argument("--turn-cert", type=Path, default=ROOT / "certs/fullchain.pem")
    parser.add_argument("--turn-key", type=Path, default=ROOT / "certs/privkey.pem")
    parser.add_argument(
        "--cert-min-valid-days", type=int, default=DEFAULT_CERT_MIN_VALID_DAYS,
        help="HTTPS/TURN 证书必须剩余超过此天数才 ready（1–3650，默认 14）；窗口内到期会告警并失败",
    )
    args = parser.parse_args(argv)

    result = run_preflight(
        args.env_file,
        args.compose_file,
        args.https_cert,
        args.turn_cert,
        args.turn_key,
        cert_min_valid_days=args.cert_min_valid_days,
    )
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 0 if result["ready"] else 1


if __name__ == "__main__":
    sys.exit(main())
