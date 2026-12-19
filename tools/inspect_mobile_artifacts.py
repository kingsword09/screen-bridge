#!/usr/bin/env python3
"""Read-only mobile artifact identity checks; no installation, signing, or extraction.

The report distinguishes a verified APK signature from an established release signer, and
an IPA without embedded code signatures from provisioned device/Keychain capabilities.
Only allowlisted public metadata is reported. Tool output and paths never enter the report.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import plistlib
import re
import shutil
import stat
import struct
import subprocess
import sys
import zipfile
from pathlib import Path, PurePosixPath
from typing import Any, Callable
from xml.parsers.expat import ExpatError


MAX_ARCHIVE_FILES = 8192
MAX_ARCHIVE_BYTES = 512 * 1024 * 1024
MAX_MEMBER_BYTES = 128 * 1024 * 1024
MAX_PLIST_BYTES = 1024 * 1024
MAX_TOOL_OUTPUT = 8 * 1024 * 1024
RunTool = Callable[[list[str]], str]


class InspectionError(Exception):
    """Only a static code is exposed, never an untrusted exception/source string."""

    def __init__(self, code: str):
        self.code = code
        super().__init__(code)


def _fail(code: str) -> None:
    raise InspectionError(code)


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for data in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(data)
    return digest.hexdigest()


def _capture(pattern: str, text: str) -> str:
    match = re.search(pattern, text, re.MULTILINE)
    if not match:
        _fail("source_contract_unavailable")
    return match.group(1)


def _version(value: str) -> tuple[str, int]:
    if not re.fullmatch(r"[0-9]{1,4}\.[0-9]{1,2}\.[0-9]{1,2}", value):
        _fail("source_version_invalid")
    major, minor, patch = map(int, value.split("."))
    return value, major * 10000 + minor * 100 + patch


def source_contract(root: Path) -> dict[str, Any]:
    gradle = (root / "mobile/android/app/build.gradle.kts").read_text()
    version_properties = (root / "mobile/android/version.properties").read_text()
    android_package = (root / "tools/package-android.sh").read_text()
    ids = re.findall(r'^\s*applicationId\s*=\s*"([^"\n]+)"', gradle, re.MULTILINE)
    if len(ids) != 2 or ids[0] != ids[1]:
        _fail("source_contract_unavailable")
    suffix = _capture(r'^\s*applicationIdSuffix\s*=\s*"([^"\n]+)"', gradle)
    version_suffix = _capture(r'^\s*versionNameSuffix\s*=\s*"([^"\n]+)"', gradle)
    android_version, android_code = _version(_capture(r"^versionName=([^\s#]+)", version_properties))
    release_signer = _capture(r"^RELEASE_CERT_SHA256=([0-9a-f]{64})$", android_package)
    project = (root / "mobile/ios/project.yml").read_text()
    ios_ids = re.findall(r"^        PRODUCT_BUNDLE_IDENTIFIER:\s*([^\s#]+)", project, re.MULTILINE)
    versions = re.findall(r'^        MARKETING_VERSION:\s*"([^"\n]+)"', project, re.MULTILINE)
    if len(ios_ids) != 2 or len(versions) != 2 or versions[0] != versions[1]:
        _fail("source_contract_unavailable")
    ios_version, ios_code = _version(versions[0])
    # Public identities are deliberately narrow; arbitrary source text must not leak through.
    identities = [*ids, ids[0] + suffix, *ios_ids]
    if not all(re.fullmatch(r"[A-Za-z][A-Za-z0-9_]*(?:\.[A-Za-z0-9_]+)+", value) for value in identities):
        _fail("source_identity_invalid")
    if not re.fullmatch(r"-[A-Za-z0-9_-]{1,32}", version_suffix):
        _fail("source_version_invalid")
    return {
        "android": {
            "release_signer_sha256": release_signer,
            "controller": {"identifier": ids[0], "version": android_version, "build": android_code},
            "agent": {"identifier": ids[0] + suffix, "version": android_version + version_suffix, "build": android_code},
        },
        "ios": {"identifier": ios_ids[0], "extension_identifier": ios_ids[1],
                "version": ios_version, "build": str(ios_code)},
    }


def run_tool(command: list[str]) -> str:
    try:
        result = subprocess.run(command, capture_output=True, timeout=60, check=False)
    except (OSError, subprocess.TimeoutExpired):
        _fail("inspection_tool_unavailable_or_timed_out")
    if result.returncode != 0:
        _fail("inspection_tool_failed")
    if len(result.stdout) > MAX_TOOL_OUTPUT or len(result.stderr) > MAX_TOOL_OUTPUT:
        _fail("inspection_tool_output_too_large")
    try:
        return result.stdout.decode("utf-8", errors="strict")
    except UnicodeDecodeError:
        _fail("inspection_tool_output_invalid")


def parse_apksigner_verification(returncode: int, stdout: bytes, stderr: bytes) -> str:
    """Return sanitized signer output, distinguishing unsigned APKs from invalid signatures."""
    if len(stdout) > MAX_TOOL_OUTPUT or len(stderr) > MAX_TOOL_OUTPUT:
        _fail("inspection_tool_output_too_large")
    try:
        out = stdout.decode("utf-8", errors="strict")
        err = stderr.decode("utf-8", errors="strict")
    except UnicodeDecodeError:
        _fail("inspection_tool_output_invalid")
    if returncode == 0:
        return out
    # apksigner's stable unsigned-artifact diagnostic is distinct from signature corruption.
    # Do not copy tool output into reports; it may include paths or certificate information.
    if (re.search(r"^DOES NOT VERIFY$", err, re.MULTILINE)
            and re.search(r"^ERROR: Missing META-INF/MANIFEST\.MF$", err, re.MULTILINE)):
        _fail("apk_signature_missing")
    _fail("apk_signature_invalid")


def verify_apk_signature(path: Path, apksigner: str) -> str:
    try:
        result = subprocess.run([apksigner, "verify", "--print-certs", str(path)],
                                capture_output=True, timeout=60, check=False)
    except (OSError, subprocess.TimeoutExpired):
        _fail("inspection_tool_unavailable_or_timed_out")
    return parse_apksigner_verification(result.returncode, result.stdout, result.stderr)


def find_android_tool(name: str, explicit: Path | None = None) -> str:
    if explicit is not None:
        if not explicit.is_file() or not os.access(explicit, os.X_OK):
            _fail("android_tool_missing")
        return str(explicit)
    for sdk in [os.environ.get("ANDROID_HOME"), os.environ.get("ANDROID_SDK_ROOT"),
                str(Path.home() / "Library/Android/sdk")]:
        if sdk:
            candidates = [p for p in (Path(sdk) / "build-tools").glob("*/" + name)
                          if re.fullmatch(r"[0-9]+(?:\.[0-9]+){1,3}", p.parent.name)]
            candidates.sort(key=lambda p: tuple(map(int, p.parent.name.split("."))), reverse=True)
            for candidate in candidates:
                if candidate.is_file() and os.access(candidate, os.X_OK):
                    return str(candidate)
    found = shutil.which(name)
    if found:
        return found
    _fail("android_tool_missing")


def inspect_apk(path: Path, role: str, contract: dict[str, Any], aapt2: str,
                apksigner: str, runner: RunTool = run_tool) -> dict[str, Any]:
    if role not in ("controller", "agent"):
        _fail("apk_role_invalid")
    before = _sha256(path)
    badging = runner([aapt2, "dump", "badging", str(path)])
    matches = re.findall(r"^package: name='([^']+)' versionCode='([0-9]+)' versionName='([^']+)'", badging, re.MULTILINE)
    if len(matches) != 1:
        _fail("apk_metadata_invalid")
    identifier, build, version = matches[0]
    expected = contract["android"][role]
    debuggable = bool(re.search(r"^application-debuggable\s*$", badging, re.MULTILINE))
    if identifier != expected["identifier"]:
        _fail("apk_identity_mismatch")
    if version != expected["version"] or int(build) != expected["build"]:
        _fail("apk_version_mismatch")
    # A successful verify command establishes signature integrity. For release APKs,
    # also bind the actual signer to the public certificate fingerprint pinned by packaging.
    certificates = (runner([apksigner, "verify", "--print-certs", str(path)])
                    if runner is not run_tool else verify_apk_signature(path, apksigner))
    fingerprints = re.findall(r"^Signer #([1-9][0-9]*) certificate SHA-256 digest: ([0-9A-Fa-f:]+)\s*$", certificates, re.MULTILINE)
    if not fingerprints or len({number for number, _ in fingerprints}) != len(fingerprints):
        _fail("apk_signer_fingerprint_invalid")
    parsed = []
    for _, fingerprint in fingerprints:
        value = fingerprint.replace(":", "").lower()
        if not re.fullmatch(r"[0-9a-f]{64}", value):
            _fail("apk_signer_fingerprint_invalid")
        parsed.append(value)
    subject_numbers = re.findall(r"^Signer #([1-9][0-9]*) certificate DN:", certificates, re.MULTILINE)
    if set(subject_numbers) != {number for number, _ in fingerprints}:
        _fail("apk_signer_fingerprint_invalid")
    expected_release_signer = contract["android"].get("release_signer_sha256")
    release_signer_status = "not_checked" if debuggable else "match"
    if not debuggable and (not isinstance(expected_release_signer, str)
                           or sorted(parsed) != [expected_release_signer]):
        _fail("apk_release_signer_mismatch")
    if _sha256(path) != before:
        _fail("artifact_changed_during_inspection")
    return {
        "platform": "android", "variant": role, "sha256": before,
        "identifier": identifier, "version": version, "build": int(build),
        "metadata_status": "matches_source", "debuggable": debuggable,
        "signature_status": "verified", "signer_certificate_sha256": sorted(parsed),
        "signer_scope": "debug_artifact_only" if debuggable else "artifact_only",
        "established_release_signer": release_signer_status, "installed_upgrade_behavior": "not_checked",
    }


def _macho_signature(data: bytes, depth: int = 0) -> bool:
    """Return embedded signature presence, rejecting malformed or unsupported executables."""
    if len(data) < 4 or depth > 1:
        _fail("ipa_executable_invalid")
    magic = data[:4]
    thin = {b"\xce\xfa\xed\xfe": ("<", 28), b"\xcf\xfa\xed\xfe": ("<", 32),
            b"\xfe\xed\xfa\xce": (">", 28), b"\xfe\xed\xfa\xcf": (">", 32)}
    fat = {b"\xca\xfe\xba\xbe": (">", False), b"\xbe\xba\xfe\xca": ("<", False),
           b"\xca\xfe\xba\xbf": (">", True), b"\xbf\xba\xfe\xca": ("<", True)}
    if magic in thin:
        endian, header = thin[magic]
        if len(data) < header:
            _fail("ipa_executable_invalid")
        ncmds, size = struct.unpack_from(endian + "II", data, 16)
        if ncmds > 4096 or header + size > len(data) or ncmds * 8 > size:
            _fail("ipa_executable_invalid")
        offset, signed = header, False
        for _ in range(ncmds):
            if offset + 8 > header + size:
                _fail("ipa_executable_invalid")
            command, command_size = struct.unpack_from(endian + "II", data, offset)
            if command_size < 8 or command_size % 4 or offset + command_size > header + size:
                _fail("ipa_executable_invalid")
            if command == 0x1D:  # LC_CODE_SIGNATURE
                if command_size != 16:
                    _fail("ipa_executable_invalid")
                signature_offset, signature_size = struct.unpack_from(endian + "II", data, offset + 8)
                if signature_size == 0 or signature_offset < header + size or signature_offset + signature_size > len(data):
                    _fail("ipa_executable_invalid")
                signed = True
            offset += command_size
        if offset != header + size:
            _fail("ipa_executable_invalid")
        return signed
    if magic in fat:
        endian, wide = fat[magic]
        if len(data) < 8:
            _fail("ipa_executable_invalid")
        count = struct.unpack_from(endian + "I", data, 4)[0]
        entry_size = 32 if wide else 20
        table_size = 8 + count * entry_size
        if not 0 < count <= 64 or table_size > len(data):
            _fail("ipa_executable_invalid")
        regions, signed = [], False
        for index in range(count):
            at = 8 + index * entry_size + 8
            offset, size = struct.unpack_from(endian + ("QQ" if wide else "II"), data, at)
            if size < 4 or offset < table_size or offset + size > len(data):
                _fail("ipa_executable_invalid")
            if any(offset < end and start < offset + size for start, end in regions):
                _fail("ipa_executable_invalid")
            regions.append((offset, offset + size))
            signed = _macho_signature(data[offset:offset + size], depth + 1) or signed
        return signed
    _fail("ipa_executable_invalid")


MACHO_MAGICS = {b"\xce\xfa\xed\xfe", b"\xcf\xfa\xed\xfe", b"\xfe\xed\xfa\xce", b"\xfe\xed\xfa\xcf",
                b"\xca\xfe\xba\xbe", b"\xbe\xba\xfe\xca", b"\xca\xfe\xba\xbf", b"\xbf\xba\xfe\xca"}


def _archive_members(archive: zipfile.ZipFile) -> dict[str, zipfile.ZipInfo]:
    entries = archive.infolist()
    if len(entries) > MAX_ARCHIVE_FILES:
        _fail("ipa_archive_limits_exceeded")
    members, total = {}, 0
    for item in entries:
        name = item.filename
        path = PurePosixPath(name)
        if (not name or "\\" in name or any(ord(c) < 32 for c in name) or path.is_absolute()
                or any(part in ("", ".", "..") for part in name.rstrip("/").split("/"))
                or ":" in path.parts[0]):
            _fail("ipa_archive_path_invalid")
        canonical = str(path)
        if canonical in members:
            _fail("ipa_archive_duplicate_member")
        mode = item.external_attr >> 16
        file_type = stat.S_IFMT(mode)
        if stat.S_ISLNK(mode) or file_type not in (0, stat.S_IFREG, stat.S_IFDIR) or item.flag_bits & 1:
            _fail("ipa_archive_member_unsupported")
        if item.file_size < 0 or item.file_size > MAX_MEMBER_BYTES:
            _fail("ipa_archive_limits_exceeded")
        total += item.file_size
        if total > MAX_ARCHIVE_BYTES:
            _fail("ipa_archive_limits_exceeded")
        members[canonical] = item
    return members


def _read_member(archive: zipfile.ZipFile, item: zipfile.ZipInfo, maximum: int) -> bytes:
    if item.file_size > maximum:
        _fail("ipa_archive_limits_exceeded")
    with archive.open(item) as stream:
        result = stream.read(maximum + 1)
    if len(result) != item.file_size or len(result) > maximum:
        _fail("ipa_archive_limits_exceeded")
    return result


def _plist(archive: zipfile.ZipFile, members: dict[str, zipfile.ZipInfo], name: str) -> dict[str, Any]:
    if name not in members:
        _fail("ipa_plist_missing")
    try:
        value = plistlib.loads(_read_member(archive, members[name], MAX_PLIST_BYTES))
    except (plistlib.InvalidFileException, ValueError, OverflowError, ExpatError):
        _fail("ipa_plist_invalid")
    if not isinstance(value, dict):
        _fail("ipa_plist_invalid")
    return value


def inspect_ipa(path: Path, contract: dict[str, Any]) -> dict[str, Any]:
    before = _sha256(path)
    expected = contract["ios"]
    with zipfile.ZipFile(path) as archive:
        members = _archive_members(archive)
        apps = [name for name in members if re.fullmatch(r"Payload/[^/]+\.app/Info.plist", name)]
        if len(apps) != 1:
            _fail("ipa_application_count_invalid")
        app_path = apps[0].removesuffix("Info.plist")
        extensions = [name for name in members if re.fullmatch(re.escape(app_path) + r"PlugIns/[^/]+\.appex/Info.plist", name)]
        if len(extensions) != 1:
            _fail("ipa_extension_count_invalid")
        binaries = []
        for info_path, identifier in [(apps[0], expected["identifier"]), (extensions[0], expected["extension_identifier"])]:
            info = _plist(archive, members, info_path)
            if info.get("CFBundleIdentifier") != identifier:
                _fail("ipa_identity_mismatch")
            if info.get("CFBundleShortVersionString") != expected["version"] or str(info.get("CFBundleVersion")) != expected["build"]:
                _fail("ipa_version_mismatch")
            executable = info.get("CFBundleExecutable")
            if not isinstance(executable, str) or not re.fullmatch(r"[A-Za-z0-9_.-]+", executable) or executable in (".", ".."):
                _fail("ipa_executable_invalid")
            binary = info_path.removesuffix("Info.plist") + executable
            if binary not in members:
                _fail("ipa_executable_missing")
            binary_data = _read_member(archive, members[binary], MAX_MEMBER_BYTES)
            if binary_data[:4] not in MACHO_MAGICS:
                _fail("ipa_executable_invalid")
            binaries.append(binary)
            if info_path == extensions[0]:
                extension = info.get("NSExtension")
                if (not isinstance(extension, dict)
                        or extension.get("NSExtensionPointIdentifier") != "com.apple.broadcast-services-upload"
                        or extension.get("RPBroadcastProcessMode") != "RPBroadcastProcessModeSampleBuffer"
                        or not isinstance(extension.get("NSExtensionPrincipalClass"), str)
                        or not extension["NSExtensionPrincipalClass"].endswith(".BroadcastUploadHandler")):
                    _fail("ipa_extension_configuration_mismatch")
        signature_present = any("_CodeSignature" in PurePosixPath(name).parts for name in members)
        macho_count = 0
        for name, item in members.items():
            if not name.startswith(app_path) or item.is_dir():
                continue
            with archive.open(item) as stream:
                magic = stream.read(4)
            if name in binaries or magic in MACHO_MAGICS:
                data = _read_member(archive, item, MAX_MEMBER_BYTES)
                signature_present = _macho_signature(data) or signature_present
                macho_count += 1
        if signature_present:
            # Source packaging policy is unsigned. Presence alone cannot establish a valid
            # signature; refuse to label a signed/ad-hoc/tampered artifact as unsigned.
            _fail("ipa_signature_present_unsigned_policy_mismatch")
        if _sha256(path) != before:
            _fail("artifact_changed_during_inspection")
        return {
            "platform": "ios", "variant": "iphone_ipad_unsigned", "sha256": before,
            "identifier": expected["identifier"], "extension_identifier": expected["extension_identifier"],
            "version": expected["version"], "build": expected["build"], "metadata_status": "matches_source",
            "signature_status": "unsigned", "signature_evidence": "no_embedded_macho_code_signature_or_signature_resource",
            "macho_binaries_inspected": macho_count,
            "provisioning_profile_present": any(name.endswith("/embedded.mobileprovision") for name in members),
            "provisioned_app_groups_and_keychain": "not_checked", "installed_upgrade_behavior": "not_checked",
        }


class ReportParser(argparse.ArgumentParser):
    def error(self, message: str) -> None:
        _fail("arguments_invalid")


def main(argv: list[str] | None = None) -> int:
    parser = ReportParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--apk", action="append", default=[], metavar="ROLE=PATH")
    parser.add_argument("--ipa", type=Path)
    parser.add_argument("--aapt2", type=Path)
    parser.add_argument("--apksigner", type=Path)
    parser.add_argument("--pretty", action="store_true")
    reports: list[dict[str, Any]] = []
    try:
        args = parser.parse_args(argv)
        if not args.apk and args.ipa is None:
            _fail("artifact_arguments_missing")
        contract = source_contract(args.source_root)
        seen = set()
        for entry in args.apk:
            role, separator, filename = entry.partition("=")
            if not separator or not filename or role not in ("controller", "agent") or role in seen:
                _fail("apk_arguments_invalid")
            seen.add(role)
            try:
                result = inspect_apk(Path(filename), role, contract,
                    find_android_tool("aapt2", args.aapt2), find_android_tool("apksigner", args.apksigner))
                reports.append({"status": "pass", **result})
            except InspectionError as error:
                reports.append({"platform": "android", "variant": role, "status": "fail", "reason": error.code})
        if args.ipa is not None:
            try:
                reports.append({"status": "pass", **inspect_ipa(args.ipa, contract)})
            except InspectionError as error:
                reports.append({"platform": "ios", "status": "fail", "reason": error.code})
        success = bool(reports) and all(report["status"] == "pass" for report in reports)
        report = {"scope": "local_mobile_artifact_identity_only", "artifacts_valid": success, "artifacts": reports,
                  "release_signing_lineage": "not_checked", "device_install_upgrade": "not_checked",
                  "replaykit_or_media_acceptance": "not_checked"}
    except InspectionError as error:
        success = False
        report = {"scope": "local_mobile_artifact_identity_only", "artifacts_valid": False,
                  "reason": error.code, "artifacts": reports}
    except (OSError, zipfile.BadZipFile, RuntimeError, ValueError, struct.error, UnicodeError, ExpatError, EOFError):
        success = False
        report = {"scope": "local_mobile_artifact_identity_only", "artifacts_valid": False,
                  "reason": "artifact_or_source_unreadable", "artifacts": reports}
    print(json.dumps(report, ensure_ascii=False, indent=2 if "args" in locals() and args.pretty else None))
    return 0 if success else 1


if __name__ == "__main__":
    sys.exit(main())
