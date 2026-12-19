#!/usr/bin/env python3
"""Inspect desktop package identity metadata without installing or changing the artifacts."""

from __future__ import annotations

import argparse
import hashlib
import json
import plistlib
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Any


EXPECTED_BUNDLE_ID = "io.github.kingsword09.screenbridge"
WINDOWS_SCHEMA = "screenbridge.windows-artifact-metadata"
MAX_PACKAGE_FILES = 50_000
MAX_EXPANDED_BYTES = 2 * 1024 * 1024 * 1024


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _safe_command(args: list[str], timeout: int = 30) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(args, capture_output=True, text=True, timeout=timeout, check=False)
    except (OSError, subprocess.SubprocessError) as error:
        raise ValueError("required_platform_metadata_tool_unavailable") from error


def _app_metadata(app: Path, expected_version: str) -> tuple[dict[str, Any], dict[str, Any]]:
    if not app.is_dir() or app.suffix != ".app":
        raise ValueError("macos_app_bundle_missing")
    plist_path = app / "Contents/Info.plist"
    try:
        plist = plistlib.loads(plist_path.read_bytes())
    except (OSError, plistlib.InvalidFileException) as error:
        raise ValueError("macos_app_info_plist_invalid") from error
    if not isinstance(plist, dict):
        raise ValueError("macos_app_info_plist_invalid")

    bundle_id = plist.get("CFBundleIdentifier")
    version = plist.get("CFBundleShortVersionString")
    build = plist.get("CFBundleVersion")
    executable = plist.get("CFBundleExecutable")
    if not all(isinstance(value, str) and value for value in (bundle_id, version, build, executable)):
        raise ValueError("macos_app_identity_metadata_incomplete")
    if not re.fullmatch(r"[A-Za-z0-9._-]{1,100}", executable):
        raise ValueError("macos_app_executable_name_invalid")
    executable_path = (app / "Contents/MacOS" / executable).resolve()
    try:
        executable_path.relative_to((app / "Contents/MacOS").resolve())
    except ValueError as error:
        raise ValueError("macos_app_executable_path_invalid") from error
    if not executable_path.is_file():
        raise ValueError("macos_app_executable_missing")

    detail = _safe_command(["codesign", "-dv", "--verbose=4", str(app)])
    combined = detail.stdout + "\n" + detail.stderr
    verify = _safe_command(["codesign", "--verify", "--strict", "--deep", str(app)])
    if verify.returncode != 0:
        signature_status = "invalid"
    elif re.search(r"(?m)^Signature=adhoc\s*$", combined):
        signature_status = "adhoc"
    elif re.search(r"(?m)^Authority=", combined):
        signature_status = "signed"
    elif "code object is not signed at all" in combined.lower():
        signature_status = "unsigned"
    else:
        signature_status = "unknown"

    lipo = _safe_command(["lipo", "-archs", str(executable_path)])
    architectures = sorted(set(lipo.stdout.strip().split())) if lipo.returncode == 0 else []
    artifact = {
        "platform": "macos",
        "variant": "app_bundle",
        "bundle_id": bundle_id,
        "version": version,
        "build": build,
        "executable": executable,
        "architectures": architectures,
        "signature_status": signature_status,
        "sha256": _sha256(executable_path),
        "bytes": executable_path.stat().st_size,
    }
    checks = {
        "bundle_id_matches_expected": bundle_id == EXPECTED_BUNDLE_ID,
        "version_matches_expected": version == expected_version,
        "arm64_executable_present": "arm64" in architectures,
        "code_signature_is_valid": signature_status in {"adhoc", "signed"},
    }
    return artifact, checks


def _package_signature(pkg: Path) -> str:
    result = _safe_command(["pkgutil", "--check-signature", str(pkg)])
    text = result.stdout + "\n" + result.stderr
    status = re.search(r"(?m)^\s*Status:\s*(.+)$", text)
    if status:
        value = status.group(1).strip().lower()
        if value == "no signature":
            return "unsigned"
        if "not trusted" in value or "untrusted" in value:
            return "signed_untrusted"
        if "trusted" in value:
            return "signed_trusted"
    return "invalid_or_unknown"


def _expand_package(pkg: Path, destination: Path) -> Path:
    result = _safe_command(["pkgutil", "--expand-full", str(pkg), str(destination)], timeout=120)
    if result.returncode != 0 or not destination.is_dir():
        raise ValueError("macos_pkg_expansion_failed")
    files = [path for path in destination.rglob("*") if path.is_file()]
    if len(files) > MAX_PACKAGE_FILES:
        raise ValueError("macos_pkg_file_count_limit_exceeded")
    total = sum(path.stat().st_size for path in files)
    if total > MAX_EXPANDED_BYTES:
        raise ValueError("macos_pkg_expanded_size_limit_exceeded")
    return destination


def _inspect_pkg(pkg: Path, expected_version: str) -> tuple[dict[str, Any], dict[str, Any]]:
    if not pkg.is_file() or pkg.suffix != ".pkg":
        raise ValueError("macos_pkg_missing")
    with tempfile.TemporaryDirectory(prefix="screenbridge-pkg-inspect-") as temporary:
        root = Path(temporary) / "expanded"
        _expand_package(pkg, root)
        package_infos = sorted(root.glob("*.pkg/PackageInfo"))
        if len(package_infos) != 1:
            raise ValueError("macos_pkg_component_count_invalid")
        try:
            package_info = ET.parse(package_infos[0]).getroot()
        except (OSError, ET.ParseError) as error:
            raise ValueError("macos_pkg_package_info_invalid") from error
        identifier = package_info.attrib.get("identifier", "")
        version = package_info.attrib.get("version", "")
        install_location = package_info.attrib.get("install-location", "")
        components = package_info.findall("bundle")
        app_components = [component for component in components
                          if component.attrib.get("id") == EXPECTED_BUNDLE_ID]
        app_relpath = f"{package_infos[0].parent.name}/Payload/ScreenBridge.app"
        packaged_app = root / app_relpath
        app_info_path = packaged_app / "Contents/Info.plist"
        try:
            app_plist = plistlib.loads(app_info_path.read_bytes())
        except (OSError, plistlib.InvalidFileException) as error:
            raise ValueError("macos_pkg_payload_app_missing_or_invalid") from error
        payload_bundle_id = app_plist.get("CFBundleIdentifier") if isinstance(app_plist, dict) else None
        payload_version = app_plist.get("CFBundleShortVersionString") if isinstance(app_plist, dict) else None
        payload_artifact, payload_checks = _app_metadata(packaged_app, expected_version)

    signature_status = _package_signature(pkg)
    artifact = {
        "platform": "macos",
        "variant": "installer_pkg",
        "package_id": identifier,
        "version": version,
        "install_location": install_location,
        "payload_bundle_id": payload_bundle_id,
        "payload_version": payload_version,
        "payload_executable_sha256": payload_artifact["sha256"],
        "payload_signature_status": payload_artifact["signature_status"],
        "payload_architectures": payload_artifact["architectures"],
        "signature_status": signature_status,
        "sha256": _sha256(pkg),
        "bytes": pkg.stat().st_size,
    }
    checks = {
        "package_id_derives_from_bundle_id": identifier == EXPECTED_BUNDLE_ID + ".pkg",
        "package_version_matches_expected": version == expected_version,
        "package_installs_to_applications": install_location == "/Applications",
        "payload_contains_expected_bundle": len(app_components) == 1 and payload_bundle_id == EXPECTED_BUNDLE_ID,
        "payload_version_matches_expected": payload_version == expected_version,
        "payload_executable_and_signature_are_valid": payload_checks["code_signature_is_valid"] and "arm64" in payload_artifact["architectures"],
        "package_signature_status_is_classified": signature_status in {"unsigned", "signed_trusted", "signed_untrusted"},
    }
    return artifact, checks


def inspect_macos(app: Path | None, pkg: Path | None, expected_version: str) -> dict[str, Any]:
    artifacts: list[dict[str, Any]] = []
    checks: dict[str, Any] = {}
    app_artifact = None
    if app:
        app_artifact, app_checks = _app_metadata(app, expected_version)
        artifacts.append(app_artifact)
        checks["macos_app"] = app_checks
    if pkg:
        pkg_artifact, pkg_checks = _inspect_pkg(pkg, expected_version)
        if app_artifact:
            pkg_checks["payload_matches_inspected_app_executable"] = pkg_artifact["payload_executable_sha256"] == app_artifact["sha256"]
        artifacts.append(pkg_artifact)
        checks["macos_pkg"] = pkg_checks
    flat_checks = [status for group in checks.values() for status in group.values()]
    return {
        "schema": "screenbridge.desktop-artifact-inspection",
        "schema_version": 1,
        "scope": "local_desktop_artifact_metadata_only",
        "artifacts_valid": all(flat_checks),
        "release_signing_lineage": "not_checked",
        "installed_upgrade_behavior": "not_checked",
        "artifacts": artifacts,
        "checks": checks,
    }


def validate_windows_metadata(data: Any, expected_version: str) -> dict[str, Any]:
    if not isinstance(data, dict) or data.get("schema") != WINDOWS_SCHEMA or data.get("schema_version") != 1:
        raise ValueError("windows_metadata_schema_invalid")
    app = data.get("application")
    installer = data.get("installer")
    if not isinstance(app, dict) or not isinstance(installer, dict):
        raise ValueError("windows_metadata_artifacts_missing")

    def valid_hash(value: Any) -> bool:
        return isinstance(value, str) and bool(re.fullmatch(r"[a-f0-9]{64}", value))

    def valid_signature(value: Any, fingerprint: Any) -> bool:
        if value == "unsigned":
            return fingerprint is None
        return value == "signed_valid" and valid_hash(fingerprint)

    checks = {
        "application_filename_is_stable": app.get("file_name") == "screenbridge.exe" and app.get("expected_name") == "screenbridge.exe",
        "application_is_x64_pe": app.get("architecture") == "x64" and app.get("expected_architecture") == "x64",
        "application_hash_is_valid": valid_hash(app.get("sha256")),
        "application_signature_is_classified": valid_signature(app.get("signature_status"), app.get("signer_sha256")),
        "installer_filename_is_stable": installer.get("file_name") == "screenbridge-windows-x64-setup.exe" and installer.get("expected_name") == "screenbridge-windows-x64-setup.exe",
        "installer_is_x86_nsis_pe": installer.get("architecture") == "x86" and installer.get("expected_architecture") == "x86",
        "installer_hash_is_valid": valid_hash(installer.get("sha256")),
        "installer_signature_is_classified": valid_signature(installer.get("signature_status"), installer.get("signer_sha256")),
        "installer_product_name_matches": installer.get("product_name") == "ScreenBridge",
        "installer_description_matches": installer.get("file_description") == "ScreenBridge 安装程序",
        "installer_file_version_matches": installer.get("file_version") == expected_version + ".0",
        "installer_product_version_matches": installer.get("product_version") == expected_version,
    }
    return {
        "schema": "screenbridge.desktop-artifact-inspection",
        "schema_version": 1,
        "scope": "windows_pe_and_version_resource_metadata_only",
        "artifacts_valid": all(checks.values()),
        "release_signing_lineage": "not_checked",
        "installed_upgrade_behavior": "not_checked",
        "artifacts": [app, installer],
        "checks": {"windows": checks},
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="只读检查桌面 App/安装包身份元数据；不安装、不读取签名密钥。")
    parser.add_argument("--mac-app", type=Path)
    parser.add_argument("--mac-pkg", type=Path)
    parser.add_argument("--windows-metadata", type=Path)
    parser.add_argument("--expected-version", required=True)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args(argv)
    has_macos_artifact = bool(args.mac_app or args.mac_pkg)
    if has_macos_artifact == bool(args.windows_metadata):
        parser.error("指定 macOS App/PKG 元数据或 --windows-metadata 其中一类")
    try:
        if has_macos_artifact:
            if platform.system() != "Darwin":
                raise ValueError("macos_inspection_requires_macos")
            report = inspect_macos(args.mac_app, args.mac_pkg, args.expected_version)
        else:
            try:
                data = json.loads(args.windows_metadata.read_text(encoding="utf-8-sig"))
            except (OSError, json.JSONDecodeError) as error:
                raise ValueError("windows_metadata_unreadable") from error
            report = validate_windows_metadata(data, args.expected_version)
    except (OSError, ValueError, ET.ParseError):
        report = {
            "schema": "screenbridge.desktop-artifact-inspection",
            "schema_version": 1,
            "scope": "local_desktop_artifact_metadata_only",
            "artifacts_valid": False,
            "error": "required_artifact_metadata_invalid_or_unreadable",
        }
        encoded = json.dumps(report, ensure_ascii=False, indent=2)
        if args.output:
            args.output.write_text(encoded + "\n", encoding="utf-8")
        print(encoded)
        return 2
    encoded = json.dumps(report, ensure_ascii=False, indent=2)
    if args.output:
        args.output.write_text(encoded + "\n", encoding="utf-8")
    print(encoded)
    return 0 if report["artifacts_valid"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
