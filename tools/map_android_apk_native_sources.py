"""Bind packaged Android native libraries to locked Rust outputs or exact AAR members.

This is a partial native-library provenance check. It does not map DEX/resources or prove the
provenance of a Gradle cache baseline; every limitation is carried into the output report.
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import os
import re
import stat
import sys
import zipfile
from pathlib import Path, PurePosixPath
from typing import Any


MAX_JSON_BYTES = 128 * 1024 * 1024
MAX_AAR_BYTES = 512 * 1024 * 1024
MAX_AAR_MEMBERS = 16_384
MAX_AAR_MEMBER_BYTES = 128 * 1024 * 1024
MAX_AAR_CONTENT_BYTES = 1024 * 1024 * 1024
TARGETS = {
    "arm64-v8a": "aarch64-linux-android",
    "x86_64": "x86_64-linux-android",
}


class MappingError(Exception):
    """Stable error codes only; local paths and untrusted archive data are never returned."""

    def __init__(self, code: str):
        self.code = code
        super().__init__(code)


def _fail(code: str) -> None:
    raise MappingError(code)


def _hash(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _hash_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _read_json(path: Path) -> tuple[dict[str, Any], str]:
    try:
        data = path.read_bytes()
        if len(data) > MAX_JSON_BYTES:
            _fail("input_report_too_large")
        value = json.loads(data)
    except MappingError:
        raise
    except (OSError, UnicodeDecodeError, json.JSONDecodeError):
        _fail("input_report_invalid")
    if not isinstance(value, dict):
        _fail("input_report_invalid")
    return value, _hash(data)


def _safe_coordinate(value: Any) -> bool:
    return isinstance(value, str) and bool(re.fullmatch(r"[A-Za-z0-9._+-]{1,200}", value))


def _safe_archive_member(name: str) -> bool:
    if not name or "\x00" in name or "\\" in name or name.startswith("/"):
        return False
    parts = name.rstrip("/").split("/")
    return bool(parts) and all(part not in ("", ".", "..") for part in parts) and ":" not in parts[0]


def _aar_candidates(root: Path, artifact: dict[str, Any]) -> list[Path]:
    group, name, version, filename, expected_hash = (
        artifact.get("group"), artifact.get("name"), artifact.get("version"),
        artifact.get("artifact"), artifact.get("sha256"),
    )
    if not all(_safe_coordinate(value) for value in (group, name, version, filename)):
        _fail("gradle_artifact_identity_invalid")
    if not isinstance(expected_hash, str) or not re.fullmatch(r"[0-9a-f]{64}", expected_hash):
        _fail("gradle_artifact_digest_invalid")
    if not filename.endswith(".aar"):
        return []
    folder = root / group / name / version
    if not folder.is_dir():
        return []
    candidates = [folder / expected_hash / filename]
    if not candidates[0].is_file():
        candidates = sorted(folder.rglob(filename))
    root_real = root.resolve()
    return [
        candidate for candidate in candidates
        if candidate.is_file() and candidate.resolve().is_relative_to(root_real)
        and _hash_file(candidate) == expected_hash
    ]


def _aar_native_members(path: Path) -> list[tuple[str, str]]:
    try:
        size = path.stat().st_size
        if not stat.S_ISREG(path.stat().st_mode) or size <= 0 or size > MAX_AAR_BYTES:
            _fail("aar_size_or_type_invalid")
        with zipfile.ZipFile(path, "r") as archive:
            infos = archive.infolist()
            if len(infos) > MAX_AAR_MEMBERS:
                _fail("aar_limits_exceeded")
            names: set[str] = set()
            total = 0
            result: list[tuple[str, str]] = []
            for info in infos:
                if not _safe_archive_member(getattr(info, "orig_filename", info.filename)):
                    _fail("aar_member_path_invalid")
                if info.filename in names:
                    _fail("aar_member_duplicate")
                names.add(info.filename)
                mode = info.external_attr >> 16
                file_type = stat.S_IFMT(mode) if info.create_system == 3 else 0
                if file_type == stat.S_IFLNK or file_type not in (0, stat.S_IFREG, stat.S_IFDIR):
                    _fail("aar_member_unsupported_type")
                if info.flag_bits & 1:
                    _fail("aar_member_encrypted")
                if info.is_dir() or info.filename.endswith("/"):
                    continue
                if info.file_size > MAX_AAR_MEMBER_BYTES:
                    _fail("aar_limits_exceeded")
                total += info.file_size
                if total > MAX_AAR_CONTENT_BYTES:
                    _fail("aar_limits_exceeded")
                parts = PurePosixPath(info.filename).parts
                if len(parts) != 3 or parts[0] != "jni" or not info.filename.endswith(".so"):
                    continue
                digest = hashlib.sha256()
                actual = 0
                with archive.open(info, "r") as member:
                    for chunk in iter(lambda: member.read(1024 * 1024), b""):
                        actual += len(chunk)
                        if actual > info.file_size or actual > MAX_AAR_MEMBER_BYTES:
                            _fail("aar_member_size_mismatch")
                        digest.update(chunk)
                if actual != info.file_size:
                    _fail("aar_member_size_mismatch")
                result.append((info.filename, digest.hexdigest()))
            return result
    except MappingError:
        raise
    except (OSError, zipfile.BadZipFile, zipfile.LargeZipFile, RuntimeError, ValueError):
        _fail("aar_archive_invalid")


def map_native_sources(
    package_reports: list[dict[str, Any]],
    runtime_inventory: dict[str, Any],
    rust_scopes: dict[str, dict[str, Any]],
    aar_root: Path,
    input_report_hashes: dict[str, str] | None = None,
) -> dict[str, Any]:
    if not 1 <= len(package_reports) <= 2:
        _fail("apk_inventory_count_invalid")
    build_types: set[str] = set()
    package_occurrences: dict[tuple[str, str], list[dict[str, str]]] = {}
    for report in package_reports:
        if report.get("schema") != "screenbridge.android-apk-content-inventory" or report.get("schema_version") != 1:
            _fail("apk_inventory_schema_invalid")
        if report.get("build_type") not in ("debug", "release"):
            _fail("apk_inventory_build_type_invalid")
        if report["build_type"] in build_types:
            _fail("apk_inventory_duplicate_build_type")
        build_types.add(report["build_type"])
        artifacts = report.get("artifacts")
        if not isinstance(artifacts, list) or len(artifacts) != 2 or {item.get("variant") for item in artifacts if isinstance(item, dict)} != {"controller", "agent"}:
            _fail("apk_inventory_artifacts_invalid")
        for apk in artifacts:
            role, apk_hash = apk.get("variant"), apk.get("sha256")
            if role not in ("controller", "agent") or not isinstance(apk_hash, str) or not re.fullmatch(r"[0-9a-f]{64}", apk_hash):
                _fail("apk_inventory_artifacts_invalid")
            for native in apk.get("native_libraries", []):
                path, digest, abi = native.get("path"), native.get("sha256"), native.get("abi")
                if not isinstance(path, str) or not path.startswith("lib/") or not _safe_archive_member(path):
                    _fail("apk_native_identity_invalid")
                if abi not in TARGETS or path.split("/")[1] != abi:
                    _fail("apk_native_identity_invalid")
                if not isinstance(digest, str) or not re.fullmatch(r"[0-9a-f]{64}", digest):
                    _fail("apk_native_digest_invalid")
                package_occurrences.setdefault((path, digest), []).append({
                    "build_type": report["build_type"], "variant": role, "apk_sha256": apk_hash,
                })

    if runtime_inventory.get("schema") != "screenbridge.android-gradle-runtime-dependency-inventory":
        _fail("gradle_inventory_schema_invalid")
    if runtime_inventory.get("schema_version") != 1:
        _fail("gradle_inventory_schema_invalid")
    artifacts = runtime_inventory.get("artifacts")
    components = runtime_inventory.get("components")
    if not isinstance(artifacts, list) or not isinstance(components, list):
        _fail("gradle_inventory_schema_invalid")
    component_meta = {
        (item.get("group"), item.get("name"), item.get("version")): item.get("license_metadata", {})
        for item in components if isinstance(item, dict)
    }
    expected_files = runtime_inventory.get("resolution_inputs_sha256")
    if not isinstance(expected_files, dict) or not expected_files:
        _fail("gradle_inventory_inputs_missing")

    source_index: dict[tuple[str, str], list[dict[str, Any]]] = {}
    seen_artifacts: set[tuple[str, str, str, str, str]] = set()
    for artifact in artifacts:
        if not isinstance(artifact, dict):
            _fail("gradle_inventory_artifact_invalid")
        if not str(artifact.get("artifact", "")).endswith(".aar"):
            continue
        key = tuple(str(artifact.get(field, "")) for field in ("group", "name", "version", "artifact", "sha256"))
        if key in seen_artifacts:
            continue
        seen_artifacts.add(key)
        for aar in _aar_candidates(aar_root, artifact):
            members = _aar_native_members(aar)
            for member, digest in members:
                parts = PurePosixPath(member).parts
                if len(parts) != 3 or parts[1] not in TARGETS:
                    continue
                apk_path = f"lib/{parts[1]}/{parts[2]}"
                origin = {
                    "origin_kind": "gradle_runtime_aar_exact_member_hash",
                    "group": artifact["group"],
                    "name": artifact["name"],
                    "version": artifact["version"],
                    "aar_artifact": artifact["artifact"],
                    "aar_sha256": artifact["sha256"],
                    "aar_member": member,
                    "member_sha256": digest,
                    "license_metadata": component_meta.get((artifact["group"], artifact["name"], artifact["version"]), {}),
                }
                source_index.setdefault((apk_path, digest), []).append(origin)

    rust_by_abi: dict[str, dict[str, Any]] = {}
    for target, scope in rust_scopes.items():
        abi = next((key for key, value in TARGETS.items() if value == target), None)
        if abi is None or not isinstance(scope, dict):
            _fail("rust_scope_target_invalid")
        collection = scope.get("collection", {})
        artifact_hash = scope.get("artifact_sha256")
        if (scope.get("target") != target or scope.get("partial") is not True
                or scope.get("binary_composition_verified") is not False
                or not isinstance(artifact_hash, str) or not re.fullmatch(r"[0-9a-f]{64}", artifact_hash)
                or collection.get("method") != "tool_collected"
                or collection.get("target_filter_evidence") != "tool_collected"):
            _fail("rust_scope_binding_invalid")
        rust_by_abi[abi] = {
            "origin_kind": "rust_target_source_inventory_artifact_hash",
            "target": target,
            "artifact_sha256": artifact_hash,
                    "cargo_lock_sha256": scope.get("lockfile_sha256"),
            "source_package_count": len(scope.get("packages", [])),
            "toolchain": collection.get("toolchain"),
            "source_inventory_scope": "partial_rust_source_graph",
        }

    bindings: list[dict[str, Any]] = []
    for (path, digest), occurrences in sorted(package_occurrences.items()):
        abi = path.split("/")[1]
        origins: list[dict[str, Any]] = []
        if PurePosixPath(path).name == "libscreenbridge_mobile.so":
            rust = rust_by_abi.get(abi)
            if rust is not None and rust["artifact_sha256"] == digest:
                origins.append(rust)
        origins.extend(source_index.get((path, digest), []))
        if not origins:
            _fail("apk_native_source_unmapped")
        bindings.append({
            "apk_native_path": path,
            "sha256": digest,
            "abi": abi,
            "occurrences": occurrences,
            "exact_hash_origins": origins,
        })

    return {
        "schema": "screenbridge.android-apk-native-source-bindings",
        "schema_version": 1,
        "captured_at_utc": dt.datetime.now(dt.timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z"),
        "native_library_count": len(bindings),
        "all_packaged_native_libraries_exactly_mapped": True,
        "package_inventory_sha256": sorted(
            (input_report_hashes or {}).get("package", []),
            key=lambda item: (item.get("build_type", ""), item.get("sha256", "")),
        ),
        "gradle_inventory_sha256": (input_report_hashes or {}).get("gradle"),
        "rust_scope_sha256": dict(sorted((input_report_hashes or {}).get("rust_scopes", {}).items())),
        "rust_spdx_sha256": dict(sorted((input_report_hashes or {}).get("rust_spdx", {}).items())),
        "mapper_tool_sha256": _hash_file(Path(__file__)),
        "native_libraries": bindings,
        "limits": [
            "Exact native-library hashes map to a collected Rust target artifact or to a member of a SHA-256-verified selected Gradle runtime AAR.",
            "Maven license values are publisher declarations only and artifact-cache hashes do not authenticate initial upstream provenance.",
            "This does not map classes.dex, resources, Android SDK/framework components, or the complete APK to source packages.",
            "This is not APK signature verification, a complete SBOM, license approval, or an independent security review.",
        ],
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="把APK内native库哈希精确关联到Rust产物或Gradle AAR成员")
    parser.add_argument("--package-inventory", action="append", required=True, type=Path)
    parser.add_argument("--gradle-inventory", required=True, type=Path)
    parser.add_argument("--rust-scope", action="append", required=True, metavar="TARGET=PATH")
    parser.add_argument("--rust-spdx", action="append", required=True, metavar="TARGET=PATH")
    parser.add_argument("--aar-cache-root", type=Path, default=None)
    parser.add_argument("--project-root", type=Path, default=Path.cwd())
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args(argv)
    try:
        package_reports, package_hashes = [], []
        for path in args.package_inventory:
            report, digest = _read_json(path)
            package_reports.append(report)
            package_hashes.append(digest)
        runtime, runtime_hash = _read_json(args.gradle_inventory)
        project_root = args.project_root.resolve()
        for relative, expected in runtime["resolution_inputs_sha256"].items():
            candidate = project_root / relative
            if not candidate.resolve().is_relative_to(project_root) or not candidate.is_file() or _hash_file(candidate) != expected:
                _fail("gradle_inventory_source_inputs_stale")
        scopes: dict[str, dict[str, Any]] = {}
        scope_hashes: dict[str, str] = {}
        spdx_hashes: dict[str, str] = {}
        for target_arg, spdx_arg in zip(args.rust_scope, args.rust_spdx, strict=True):
            if "=" not in target_arg or "=" not in spdx_arg:
                _fail("rust_scope_argument_invalid")
            target, raw_path = target_arg.split("=", 1)
            spdx_target, raw_spdx = spdx_arg.split("=", 1)
            if target != spdx_target or target in scopes:
                _fail("rust_scope_argument_invalid")
            scope, scope_digest = _read_json(Path(raw_path))
            spdx_bytes = Path(raw_spdx).read_bytes()
            if _hash(spdx_bytes) != scope.get("spdx_sha256"):
                _fail("rust_scope_spdx_binding_invalid")
            scopes[target] = scope
            scope_hashes[target] = scope_digest
            spdx_hashes[target] = _hash(spdx_bytes)
        gradle_home = Path(os.environ.get("GRADLE_USER_HOME", str(Path.home() / ".gradle")))
        aar_root = args.aar_cache_root or (gradle_home / "caches/modules-2/files-2.1")
        report = map_native_sources(package_reports, runtime, scopes, aar_root, {
            "package": [
                {"build_type": item["build_type"], "sha256": digest}
                for item, digest in zip(package_reports, package_hashes, strict=True)
            ],
            "gradle": runtime_hash,
            "rust_scopes": scope_hashes,
            "rust_spdx": spdx_hashes,
        })
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    except (MappingError, OSError, ValueError):
        print(json.dumps({"bindings_written": False, "reason": "native_source_mapping_failed"}), file=sys.stderr)
        return 1
    print(json.dumps({
        "bindings_written": True,
        "native_library_count": report["native_library_count"],
        "all_packaged_native_libraries_exactly_mapped": report["all_packaged_native_libraries_exactly_mapped"],
    }))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
