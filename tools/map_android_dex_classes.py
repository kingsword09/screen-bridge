#!/usr/bin/env python3
"""Attribute Android DEX class descriptors to hash-verified dependencies or project outputs.

This maps names only: a DEX descriptor matching a Gradle or project class-file entry is not
bytecode equivalence, full source provenance, signature, or complete-SBOM proof. Unmatched
classes remain explicitly unattributed. The tool reads archives without extracting files.
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import os
import re
import stat
import struct
import sys
import zipfile
from collections import Counter
from pathlib import Path, PurePosixPath
from typing import Any


ROOT = Path(__file__).resolve().parents[1]
ANDROID_INPUTS = (
    "mobile/android/build.gradle.kts",
    "mobile/android/app/build.gradle.kts",
    "mobile/android/settings.gradle.kts",
    "mobile/android/gradle/libs.versions.toml",
    "mobile/android/gradle.properties",
    "mobile/android/gradle/wrapper/gradle-wrapper.jar",
    "mobile/android/gradle/wrapper/gradle-wrapper.properties",
    "mobile/android/app/gradle.lockfile",
    "mobile/android/settings-gradle.lockfile",
    "mobile/android/gradle/verification-metadata.xml",
    "mobile/android/version.properties",
    "Cargo.lock",
)
MAX_APK_BYTES = 1024 * 1024 * 1024
MAX_ZIP_FILES = 16_384
MAX_MEMBER_BYTES = 512 * 1024 * 1024
MAX_DEX_FILES = 32
MAX_TOTAL_DEX_BYTES = 512 * 1024 * 1024
MAX_DEX_STRINGS = 2_000_000
MAX_DEX_TYPES = 1_000_000
MAX_DEX_CLASSES = 1_000_000
MAX_TOTAL_DEX_CLASSES = 250_000
MAX_PROJECT_CLASS_FILES = 100_000
MAX_PROJECT_CLASS_BYTES = 32 * 1024 * 1024
MAX_PROJECT_CLASS_TOTAL_BYTES = 1024 * 1024 * 1024
MAX_CLASS_ENTRIES = 1_000_000
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
COORD_RE = re.compile(r"^[A-Za-z0-9_.-]+:[A-Za-z0-9_.-]+:[A-Za-z0-9][A-Za-z0-9_.+-]*$")
DEX_NAME_RE = re.compile(r"^classes(?:[2-9]|[1-9][0-9]+)?\.dex$")


class InventoryError(Exception):
    """Stable, path-free failure code suitable for CI output."""

    def __init__(self, code: str):
        self.code = code
        super().__init__(code)


def _fail(code: str) -> None:
    raise InventoryError(code)


def _sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _read_regular_file(path: Path, max_bytes: int, code: str) -> bytes:
    try:
        info = path.lstat()
    except OSError:
        _fail(code)
    if not stat.S_ISREG(info.st_mode) or info.st_size <= 0 or info.st_size > max_bytes:
        _fail(code)
    try:
        with path.open("rb") as stream:
            data = stream.read(max_bytes + 1)
    except OSError:
        _fail(code)
    if len(data) != info.st_size or len(data) > max_bytes:
        _fail(code)
    return data


def _uleb128(data: bytes, offset: int) -> tuple[int, int]:
    value = 0
    for index in range(5):
        if offset >= len(data):
            _fail("dex_uleb128_out_of_bounds")
        byte = data[offset]
        offset += 1
        value |= (byte & 0x7F) << (index * 7)
        if byte < 0x80:
            if index == 4 and byte > 0x0F:
                _fail("dex_uleb128_overflow")
            return value, offset
    _fail("dex_uleb128_overflow")


def _decode_mutf8(data: bytes) -> tuple[str, int]:
    """Decode one NUL-terminated DEX modified-UTF8 value and return UTF-16 units."""
    units: list[int] = []
    offset = 0
    while offset < len(data):
        first = data[offset]
        offset += 1
        if first == 0:
            encoded = b"".join(struct.pack("<H", unit) for unit in units)
            return encoded.decode("utf-16le", errors="surrogatepass"), len(units)
        if first < 0x80:
            units.append(first)
            continue
        if 0xC0 <= first <= 0xDF:
            if offset >= len(data):
                _fail("dex_mutf8_truncated")
            second = data[offset]
            offset += 1
            if second & 0xC0 != 0x80:
                _fail("dex_mutf8_invalid_continuation")
            unit = ((first & 0x1F) << 6) | (second & 0x3F)
            if unit < 0x80 and unit != 0:
                _fail("dex_mutf8_overlong")
            if unit == 0 and (first, second) != (0xC0, 0x80):
                _fail("dex_mutf8_invalid_null")
            units.append(unit)
            continue
        if 0xE0 <= first <= 0xEF:
            if offset + 1 >= len(data):
                _fail("dex_mutf8_truncated")
            second, third = data[offset], data[offset + 1]
            offset += 2
            if second & 0xC0 != 0x80 or third & 0xC0 != 0x80:
                _fail("dex_mutf8_invalid_continuation")
            unit = ((first & 0x0F) << 12) | ((second & 0x3F) << 6) | (third & 0x3F)
            if unit < 0x800:
                _fail("dex_mutf8_overlong")
            units.append(unit)
            continue
        # Modified UTF-8 encodes supplementary characters as two surrogate code units.
        _fail("dex_mutf8_invalid_lead")
    _fail("dex_mutf8_unterminated")


def _table_bounds(data: bytes, count: int, offset: int, item_size: int, code: str) -> None:
    if count == 0:
        if offset not in (0, 112):
            _fail(code)
        return
    if offset < 112 or offset % 4 or count > (len(data) - min(offset, len(data))) // item_size:
        _fail(code)


def _valid_class_descriptor(value: str) -> bool:
    if len(value) < 3 or value[0] != "L" or value[-1] != ";":
        return False
    name = value[1:-1]
    if name.startswith("/") or name.endswith("/") or "//" in name:
        return False
    if any(part in ("", ".", "..") for part in name.split("/")):
        return False
    return not any(char in name for char in ".;[\\\x00")


def parse_dex_classes(data: bytes, max_classes: int = MAX_DEX_CLASSES) -> list[str]:
    if len(data) < 112 or data[:4] != b"dex\n" or data[7] != 0:
        _fail("dex_header_invalid")
    version = data[4:7]
    if not version.isdigit() or not 35 <= int(version) <= 40:
        _fail("dex_version_unsupported")
    file_size, header_size, endian_tag = struct.unpack_from("<III", data, 32)
    if file_size != len(data) or header_size != 112 or endian_tag != 0x12345678:
        _fail("dex_header_invalid")
    data_size, data_offset = struct.unpack_from("<II", data, 104)
    if data_size == 0 or data_offset < 112 or data_offset > len(data) or data_size > len(data) - data_offset:
        _fail("dex_data_bounds_invalid")

    string_count, string_offset = struct.unpack_from("<II", data, 56)
    type_count, type_offset = struct.unpack_from("<II", data, 64)
    class_count, class_offset = struct.unpack_from("<II", data, 96)
    if not 0 < string_count <= MAX_DEX_STRINGS:
        _fail("dex_string_count_invalid")
    if not 0 < type_count <= MAX_DEX_TYPES:
        _fail("dex_type_count_invalid")
    if class_count > MAX_DEX_CLASSES or class_count > max_classes:
        _fail("dex_class_count_invalid")
    _table_bounds(data, string_count, string_offset, 4, "dex_string_table_invalid")
    _table_bounds(data, type_count, type_offset, 4, "dex_type_table_invalid")
    _table_bounds(data, class_count, class_offset, 32, "dex_class_table_invalid")

    type_descriptor_indices: list[int] = []
    for index in range(type_count):
        descriptor_index = struct.unpack_from("<I", data, type_offset + index * 4)[0]
        if descriptor_index >= string_count:
            _fail("dex_type_descriptor_index_invalid")
        type_descriptor_indices.append(descriptor_index)

    result: list[str] = []
    seen: set[str] = set()
    for index in range(class_count):
        class_index = struct.unpack_from("<I", data, class_offset + index * 32)[0]
        if class_index >= type_count:
            _fail("dex_class_type_index_invalid")
        string_index = type_descriptor_indices[class_index]
        string_data_offset = struct.unpack_from("<I", data, string_offset + string_index * 4)[0]
        if not data_offset <= string_data_offset < data_offset + data_size:
            _fail("dex_string_data_offset_invalid")
        utf16_size, start = _uleb128(data, string_data_offset)
        if utf16_size > 65_536:
            _fail("dex_class_descriptor_too_large")
        end = data.find(b"\0", start, data_offset + data_size)
        if end < 0:
            _fail("dex_string_data_terminator_missing")
        descriptor, decoded_size = _decode_mutf8(data[start : end + 1])
        if decoded_size != utf16_size:
            _fail("dex_string_utf16_length_mismatch")
        if not _valid_class_descriptor(descriptor):
            _fail("dex_class_descriptor_invalid")
        if descriptor in seen:
            _fail("dex_class_descriptor_duplicate")
        seen.add(descriptor)
        result.append(descriptor)
    return result


def _safe_class_entry(name: str) -> str | None:
    if not name.endswith(".class") or name.startswith("META-INF/versions/"):
        return None
    if not name or name.startswith("/") or "\\" in name or "\x00" in name:
        _fail("dependency_class_path_invalid")
    parts = name.split("/")
    if any(part in ("", ".", "..") for part in parts) or ":" in parts[0]:
        _fail("dependency_class_path_invalid")
    descriptor = "L" + name[:-6] + ";"
    if not _valid_class_descriptor(descriptor):
        _fail("dependency_class_path_invalid")
    return descriptor


def _class_file_info(data: bytes) -> tuple[str, str | None]:
    """Read a class file's declared name and SourceFile basename, without code attributes."""
    if len(data) < 10 or data[:4] != b"\xCA\xFE\xBA\xBE":
        _fail("project_class_file_invalid")
    offset = 8
    constant_pool_count = struct.unpack_from(">H", data, offset)[0]
    offset += 2
    if constant_pool_count < 2:
        _fail("project_class_constant_pool_invalid")
    utf8: dict[int, str] = {}
    class_name_indices: dict[int, int] = {}
    index = 1
    while index < constant_pool_count:
        if offset >= len(data):
            _fail("project_class_constant_pool_truncated")
        tag = data[offset]
        offset += 1
        if tag == 1:  # CONSTANT_Utf8
            if offset + 2 > len(data):
                _fail("project_class_constant_pool_truncated")
            byte_length = struct.unpack_from(">H", data, offset)[0]
            offset += 2
            end = offset + byte_length
            if end > len(data):
                _fail("project_class_constant_pool_truncated")
            value, _ = _decode_mutf8(data[offset:end] + b"\0")
            utf8[index] = value
            offset = end
        elif tag in (3, 4):  # Integer, Float
            offset += 4
        elif tag in (5, 6):  # Long, Double occupy two constant-pool slots
            offset += 8
            index += 1
        elif tag == 7:  # CONSTANT_Class
            if offset + 2 > len(data):
                _fail("project_class_constant_pool_truncated")
            class_name_indices[index] = struct.unpack_from(">H", data, offset)[0]
            offset += 2
        elif tag in (8, 16, 19, 20):  # String, MethodType, Module, Package
            offset += 2
        elif tag in (9, 10, 11, 12, 17, 18):  # refs, NameAndType, Dynamic
            offset += 4
        elif tag == 15:  # MethodHandle
            offset += 3
        else:
            _fail("project_class_constant_pool_tag_invalid")
        if offset > len(data):
            _fail("project_class_constant_pool_truncated")
        index += 1

    def read_u2() -> int:
        nonlocal offset
        if offset + 2 > len(data):
            _fail("project_class_structure_truncated")
        value = struct.unpack_from(">H", data, offset)[0]
        offset += 2
        return value

    def skip_attributes(count: int, collect_source: bool = False) -> str | None:
        nonlocal offset
        source_file: str | None = None
        for _ in range(count):
            attribute_name_index = read_u2()
            if offset + 4 > len(data):
                _fail("project_class_attribute_truncated")
            length = struct.unpack_from(">I", data, offset)[0]
            offset += 4
            end = offset + length
            if end > len(data):
                _fail("project_class_attribute_truncated")
            attribute_name = utf8.get(attribute_name_index)
            if collect_source and attribute_name == "SourceFile":
                if length != 2 or source_file is not None:
                    _fail("project_class_sourcefile_attribute_invalid")
                source_index = struct.unpack_from(">H", data, offset)[0]
                source_file = utf8.get(source_index)
                if source_file is None:
                    _fail("project_class_sourcefile_index_invalid")
            offset = end
        return source_file

    read_u2()  # access_flags
    this_class = read_u2()
    read_u2()  # super_class (zero for java/lang/Object)
    name_index = class_name_indices.get(this_class)
    internal_name = utf8.get(name_index) if name_index is not None else None
    if not isinstance(internal_name, str):
        _fail("project_class_name_index_invalid")
    descriptor = f"L{internal_name};"
    if not _valid_class_descriptor(descriptor):
        _fail("project_class_name_invalid")
    interface_count = read_u2()
    if interface_count > (len(data) - offset) // 2:
        _fail("project_class_interface_table_truncated")
    offset += interface_count * 2
    for _ in range(2):  # fields, then methods
        member_count = read_u2()
        if member_count > MAX_PROJECT_CLASS_FILES:
            _fail("project_class_member_count_invalid")
        for _ in range(member_count):
            read_u2()  # access_flags
            read_u2()  # name_index
            read_u2()  # descriptor_index
            skip_attributes(read_u2())
    source_file = skip_attributes(read_u2(), collect_source=True)
    if offset != len(data):
        _fail("project_class_trailing_bytes")
    if (
        source_file is not None
        and (len(source_file.encode("utf-8")) > 255 or source_file in (".", "..")
             or "/" in source_file or "\\" in source_file
             or any(ord(char) < 32 for char in source_file))
    ):
        source_file = None
    return descriptor, source_file


def _project_compile_outputs(
    build_dir: Path, role: str, build_type: str,
) -> tuple[dict[str, list[dict[str, Any]]], list[dict[str, Any]]]:
    variant = role + build_type.title()
    task_variant = role.title() + build_type.title()
    roots = {
        "kotlin": build_dir / "intermediates" / "built_in_kotlinc" / variant
            / f"compile{task_variant}Kotlin" / "classes",
        "javac": build_dir / "intermediates" / "javac" / variant
            / f"compile{task_variant}JavaWithJavac" / "classes",
    }
    owners: dict[str, list[dict[str, Any]]] = {}
    output_records: list[dict[str, Any]] = []
    total_files = 0
    total_bytes = 0
    for compiler, root in roots.items():
        if not root.is_dir() or root.is_symlink():
            output_records.append({"compiler": compiler, "status": "not_found", "class_file_count": 0})
            continue
        class_files = sorted(root.rglob("*.class"))
        if total_files + len(class_files) > MAX_PROJECT_CLASS_FILES:
            _fail("project_class_file_count_exceeded")
        matched_output_count = 0
        for class_path in class_files:
            raw = _read_regular_file(class_path, MAX_PROJECT_CLASS_BYTES, "project_class_file_unavailable")
            total_bytes += len(raw)
            if total_bytes > MAX_PROJECT_CLASS_TOTAL_BYTES:
                _fail("project_class_output_size_exceeded")
            descriptor, source_file = _class_file_info(raw)
            relative = class_path.relative_to(root).as_posix()
            expected_descriptor = f"L{relative[:-6]};"
            if descriptor != expected_descriptor:
                _fail("project_class_path_name_mismatch")
            record = {
                "kind": "project_compile_output",
                "compiler": compiler,
                "class_file_sha256": hashlib.sha256(raw).hexdigest(),
                "source_file": source_file,
            }
            owners.setdefault(descriptor, []).append(record)
            matched_output_count += 1
        total_files += len(class_files)
        output_records.append({
            "compiler": compiler,
            "status": "inspected",
            "class_file_count": matched_output_count,
        })
    return owners, output_records


def _class_names_from_zip(data: bytes, suffix: str) -> set[str]:
    try:
        with zipfile.ZipFile(__import__("io").BytesIO(data), "r") as archive:
            infos = archive.infolist()
            if not infos or len(infos) > MAX_ZIP_FILES:
                _fail("dependency_archive_limits_exceeded")
            names = [info.filename for info in infos]
            if len(names) != len(set(names)):
                _fail("dependency_archive_duplicate_member")
            for info in infos:
                if info.flag_bits & 1 or info.file_size > MAX_MEMBER_BYTES:
                    _fail("dependency_archive_member_invalid")
                if info.compress_type not in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED):
                    _fail("dependency_archive_compression_invalid")
                mode = info.external_attr >> 16
                file_type = stat.S_IFMT(mode) if info.create_system == 3 else 0
                if file_type == stat.S_IFLNK or file_type not in (0, stat.S_IFREG, stat.S_IFDIR):
                    _fail("dependency_archive_member_type_invalid")
                if info.is_dir():
                    continue
                if info.filename.startswith("/") or "\\" in info.filename or "\x00" in info.filename:
                    _fail("dependency_archive_path_invalid")
                if any(part in ("", ".", "..") for part in info.filename.rstrip("/").split("/")):
                    _fail("dependency_archive_path_invalid")
            if suffix == ".jar":
                return {descriptor for name in names if (descriptor := _safe_class_entry(name))}
            if suffix != ".aar":
                _fail("dependency_artifact_type_unsupported")
            nested_jars = [name for name in names if name == "classes.jar" or (name.startswith("libs/") and name.endswith(".jar"))]
            descriptors: set[str] = set()
            total_nested_bytes = 0
            for nested_name in nested_jars:
                info = archive.getinfo(nested_name)
                total_nested_bytes += info.file_size
                if total_nested_bytes > MAX_MEMBER_BYTES:
                    _fail("dependency_nested_archive_limits_exceeded")
                nested = archive.read(info)
                descriptors.update(_class_names_from_zip(nested, ".jar"))
            return descriptors
    except InventoryError:
        raise
    except (OSError, zipfile.BadZipFile, zipfile.LargeZipFile, RuntimeError, ValueError):
        _fail("dependency_archive_invalid")


def _runtime_artifacts(inventory_path: Path, role: str) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    raw = _read_regular_file(inventory_path, 64 * 1024 * 1024, "runtime_inventory_unavailable")
    try:
        inventory = json.loads(raw)
    except (UnicodeDecodeError, json.JSONDecodeError):
        _fail("runtime_inventory_invalid")
    if not isinstance(inventory, dict) or inventory.get("schema") != "screenbridge.android-gradle-runtime-dependency-inventory":
        _fail("runtime_inventory_schema_invalid")
    if not isinstance(inventory.get("artifacts"), list) or not isinstance(inventory.get("resolution_inputs_sha256"), dict):
        _fail("runtime_inventory_fields_invalid")
    scope = inventory.get("scope")
    if not isinstance(scope, dict) or scope.get("configurations") != [
        "controllerReleaseRuntimeClasspath", "agentReleaseRuntimeClasspath"
    ]:
        _fail("runtime_inventory_scope_invalid")
    if set(inventory["resolution_inputs_sha256"]) != set(ANDROID_INPUTS):
        _fail("runtime_inventory_inputs_incomplete")
    for relative, expected in inventory["resolution_inputs_sha256"].items():
        if not isinstance(relative, str):
            _fail("runtime_inventory_input_path_invalid")
        relative_path = PurePosixPath(relative)
        if relative_path.is_absolute() or any(part in ("", ".", "..") for part in relative_path.parts):
            _fail("runtime_inventory_input_path_invalid")
        input_path = ROOT.joinpath(*relative_path.parts)
        if not isinstance(expected, str) or not SHA256_RE.fullmatch(expected):
            _fail("runtime_inventory_input_hash_invalid")
        if not input_path.is_file() or _sha256_file(input_path) != expected:
            _fail("runtime_inventory_inputs_changed")

    configuration = f"{role}ReleaseRuntimeClasspath"
    rows = [row for row in inventory["artifacts"] if isinstance(row, dict) and row.get("configuration") == configuration]
    if not rows:
        _fail("runtime_inventory_variant_missing")
    components = inventory.get("components")
    if not isinstance(components, list) or any(not isinstance(component, dict) for component in components):
        _fail("runtime_inventory_components_invalid")
    validated: dict[tuple[str, str], dict[str, Any]] = {}
    component_artifacts: dict[str, tuple[str, str, int]] = {}
    for row in rows:
        if any(not isinstance(row.get(key), str) for key in ("group", "name", "version")):
            _fail("runtime_inventory_artifact_identity_invalid")
        coordinate = f"{row['group']}:{row['name']}:{row['version']}"
        artifact = row.get("artifact")
        digest = row.get("sha256")
        size = row.get("bytes")
        if not COORD_RE.fullmatch(coordinate) or not isinstance(artifact, str) or Path(artifact).name != artifact:
            _fail("runtime_inventory_artifact_identity_invalid")
        if not isinstance(digest, str) or not SHA256_RE.fullmatch(digest) or type(size) is not int or size <= 0:
            _fail("runtime_inventory_artifact_digest_invalid")
        suffix = Path(artifact).suffix.lower()
        if suffix not in (".aar", ".jar"):
            continue
        component = next((c for c in components if f"{c.get('group')}:{c.get('name')}:{c.get('version')}" == coordinate), {})
        license_info = component.get("license_metadata", {}) if isinstance(component, dict) else {}
        item = {
            "coordinate": coordinate,
            "artifact": artifact,
            "sha256": digest,
            "size_bytes": size,
            "suffix": suffix,
            "license_metadata_status": license_info.get("status", "not_recorded") if isinstance(license_info, dict) else "not_recorded",
        }
        identity = (digest, artifact, size)
        if coordinate in component_artifacts and component_artifacts[coordinate] != identity:
            _fail("runtime_inventory_component_has_multiple_artifacts")
        component_artifacts[coordinate] = identity
        key = (coordinate, digest)
        existing = validated.get(key)
        if existing and (existing["artifact"], existing["size_bytes"]) != (artifact, size):
            _fail("runtime_inventory_duplicate_artifact_conflict")
        validated[key] = item
    return inventory, list(validated.values())


def _artifact_cache_path(cache: Path, row: dict[str, Any]) -> Path | None:
    group, name, version = row["coordinate"].split(":", 2)
    base = cache / group / name / version
    if not base.is_dir() or base.is_symlink():
        return None
    matches: list[Path] = []
    try:
        for candidate in base.rglob(row["artifact"]):
            if candidate.is_symlink() or not candidate.is_file():
                continue
            info = candidate.stat()
            if info.st_size == row["size_bytes"] and _sha256_file(candidate) == row["sha256"]:
                matches.append(candidate)
                if len(matches) > 16:
                    break
    except OSError:
        return None
    return matches[0] if matches else None


def _package_prefix(descriptor: str) -> str:
    package = descriptor[1:-1].rsplit("/", 1)[0] if "/" in descriptor[1:-1] else "(default)"
    parts = package.split("/")
    return ".".join(parts[: min(3, len(parts))])


def _dex_members(apk_path: Path) -> tuple[str, list[dict[str, Any]]]:
    try:
        info = apk_path.lstat()
    except OSError:
        _fail("apk_unavailable")
    if not stat.S_ISREG(info.st_mode) or info.st_size <= 0 or info.st_size > MAX_APK_BYTES:
        _fail("apk_size_or_type_invalid")
    apk_digest = _sha256_file(apk_path)
    try:
        with zipfile.ZipFile(apk_path, "r") as archive:
            infos = archive.infolist()
            if not infos or len(infos) > MAX_ZIP_FILES:
                _fail("apk_archive_limits_exceeded")
            names = [item.filename for item in infos]
            if len(names) != len(set(names)):
                _fail("apk_archive_duplicate_member")
            candidates = [item for item in infos if item.filename.lower().endswith(".dex")]
            if not candidates or len(candidates) > MAX_DEX_FILES:
                _fail("apk_dex_members_invalid")
            if any(not DEX_NAME_RE.fullmatch(item.filename) for item in candidates):
                _fail("apk_dex_name_invalid")
            if "classes.dex" not in {item.filename for item in candidates}:
                _fail("apk_primary_dex_missing")
            dex_records = []
            seen_descriptors: set[str] = set()
            total_dex_bytes = 0
            total_class_count = 0
            for item in sorted(candidates, key=lambda entry: (0 if entry.filename == "classes.dex" else int(entry.filename[7:-4]))):
                if (
                    item.flag_bits & 1
                    or item.file_size <= 0
                    or item.file_size > MAX_MEMBER_BYTES
                    or item.file_size > MAX_TOTAL_DEX_BYTES - total_dex_bytes
                ):
                    _fail("apk_dex_member_invalid")
                data = archive.read(item)
                total_dex_bytes += len(data)
                classes = parse_dex_classes(data, MAX_TOTAL_DEX_CLASSES - total_class_count)
                total_class_count += len(classes)
                if total_class_count > MAX_TOTAL_DEX_CLASSES:
                    _fail("apk_dex_total_classes_exceeded")
                if seen_descriptors.intersection(classes):
                    _fail("apk_dex_duplicate_class")
                seen_descriptors.update(classes)
                dex_records.append({
                    "path": item.filename,
                    "sha256": hashlib.sha256(data).hexdigest(),
                    "size_bytes": len(data),
                    "defined_class_count": len(classes),
                    "descriptors": classes,
                })
            if _sha256_file(apk_path) != apk_digest:
                _fail("apk_changed_during_inspection")
            return apk_digest, dex_records
    except InventoryError:
        raise
    except (OSError, zipfile.BadZipFile, zipfile.LargeZipFile, RuntimeError, ValueError):
        _fail("apk_archive_invalid")


def create_report(
    role: str,
    build_type: str,
    apk_path: Path,
    runtime_inventory_path: Path,
    gradle_cache: Path,
    project_build_dir: Path | None = None,
) -> dict[str, Any]:
    if role not in ("controller", "agent"):
        _fail("variant_invalid")
    if build_type not in ("debug", "release"):
        _fail("build_type_invalid")
    runtime_inventory, artifacts = _runtime_artifacts(runtime_inventory_path, role)
    apk_digest, dex_records = _dex_members(apk_path)
    owners: dict[str, list[dict[str, Any]]] = {}
    component_records: dict[str, dict[str, Any]] = {}
    cache_verified_artifacts = 0
    unavailable_artifacts = 0
    for row in artifacts:
        cached = _artifact_cache_path(gradle_cache, row)
        if cached is None:
            unavailable_artifacts += 1
            continue
        cache_verified_artifacts += 1
        try:
            content = _read_regular_file(cached, MAX_MEMBER_BYTES, "dependency_artifact_unreadable")
            names = _class_names_from_zip(content, row["suffix"])
        except InventoryError:
            raise
        coordinate = row["coordinate"]
        component_records[coordinate] = {
            "coordinate": coordinate,
            "artifact_sha256": row["sha256"],
            "artifact_size_bytes": row["size_bytes"],
            "license_metadata_status": row["license_metadata_status"],
            "class_file_name_count": len(names),
        }
        for descriptor in names:
            owners.setdefault(descriptor, []).append({
                "kind": "gradle_dependency",
                "component": coordinate,
                "artifact": row["artifact"],
                "artifact_sha256": row["sha256"],
            })

    compile_owners, project_compile_outputs = _project_compile_outputs(
        project_build_dir or ROOT / "mobile/android/app/build", role, build_type,
    )
    for descriptor, records in compile_owners.items():
        owners.setdefault(descriptor, []).extend(records)

    all_classes = [descriptor for dex in dex_records for descriptor in dex["descriptors"]]
    matched_counts: Counter[str] = Counter()
    ambiguous = 0
    project_match_counts: Counter[str] = Counter()
    unattributed_packages: Counter[str] = Counter()
    class_records: list[dict[str, Any]] = []
    for descriptor in all_classes:
        matches = sorted(
            owners.get(descriptor, ()),
            key=lambda owner: (
                owner["kind"], owner.get("component", ""), owner.get("compiler", ""),
                owner.get("artifact_sha256", ""), owner.get("class_file_sha256", ""),
            ),
        )
        if len(matches) == 1:
            owner = matches[0]
            if owner["kind"] == "gradle_dependency":
                matched_counts[owner["component"]] += 1
                class_records.append({
                    "descriptor": descriptor,
                    "attribution": "unique_gradle_class_name_match",
                    **owner,
                })
            else:
                project_match_counts[owner["compiler"]] += 1
                class_records.append({
                    "descriptor": descriptor,
                    "attribution": "unique_project_compile_class_name_match",
                    **owner,
                })
        elif len(matches) > 1:
            ambiguous += 1
            class_records.append({"descriptor": descriptor, "attribution": "ambiguous_class_name_match", "owners": matches})
        else:
            unattributed_packages[_package_prefix(descriptor)] += 1
            class_records.append({"descriptor": descriptor, "attribution": "unattributed"})
    for coordinate, count in matched_counts.items():
        component_records[coordinate]["matched_dex_class_count"] = count
    for output in project_compile_outputs:
        output["matched_dex_class_count"] = project_match_counts[output["compiler"]]

    for dex in dex_records:
        del dex["descriptors"]
    result = {
        "schema": "screenbridge.android-dex-class-attribution",
        "schema_version": 1,
        "captured_at_utc": dt.datetime.now(dt.timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z"),
        "git_head": _git_head(),
        "dirty_worktree_path_count": _dirty_count(),
        "variant": role,
        "build_type": build_type,
        "apk_sha256": apk_digest,
        "runtime_inventory_sha256": _sha256_file(runtime_inventory_path),
        "tool_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "gradle_resolution_inputs_sha256": runtime_inventory["resolution_inputs_sha256"],
        "scope": {
            "method": "DEX class descriptor matched by name to a SHA-256-verified Gradle class entry or local Kotlin/Java compiler output",
            "attribution_is_name_only": True,
            "bytecode_or_source_equivalence_verified": False,
            "complete_apk_sbom": False,
            "unmatched_or_synthetic_classes_are_not_assigned": True,
            "dependency_artifact_provenance_verified": False,
        },
        "dex_files": dex_records,
        "class_counts": {
            "defined_classes": len(all_classes),
            "unique_gradle_class_name_matches": sum(matched_counts.values()),
            "unique_project_compile_class_name_matches": sum(project_match_counts.values()),
            "ambiguous_class_name_matches": ambiguous,
            "unattributed": len(all_classes) - sum(matched_counts.values()) - sum(project_match_counts.values()) - ambiguous,
        },
        "gradle_artifact_cache": {
            "expected_release_runtime_artifacts": len(artifacts),
            "sha256_verified_against_inventory": cache_verified_artifacts,
            "not_found_or_hash_mismatched": unavailable_artifacts,
        },
        "matched_components": [component_records[key] for key in sorted(matched_counts)],
        "project_compile_outputs": project_compile_outputs,
        "unattributed_package_prefixes": [
            {"prefix": prefix, "class_count": count}
            for prefix, count in sorted(unattributed_packages.items(), key=lambda pair: (-pair[1], pair[0]))
        ],
        "class_attributions": class_records,
    }
    return result


def _git_head() -> str:
    try:
        import subprocess

        return subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return "unknown"


def _dirty_count() -> int | None:
    try:
        import subprocess

        output = subprocess.run(["git", "status", "--short"], cwd=ROOT, capture_output=True, text=True, check=True).stdout
        return len(output.splitlines())
    except (OSError, subprocess.SubprocessError):
        return None


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--variant", choices=("controller", "agent"), required=True)
    parser.add_argument("--build-type", choices=("debug", "release"), required=True)
    parser.add_argument("--apk", type=Path, required=True)
    parser.add_argument("--runtime-inventory", type=Path, required=True)
    parser.add_argument("--gradle-cache", type=Path, default=Path(os.environ.get("GRADLE_USER_HOME", Path.home() / ".gradle")) / "caches/modules-2/files-2.1")
    parser.add_argument("--output", type=Path)
    parser.add_argument("--pretty", action="store_true")
    args = parser.parse_args()
    try:
        report = create_report(args.variant, args.build_type, args.apk, args.runtime_inventory, args.gradle_cache)
        text = json.dumps(report, indent=2 if args.pretty else None, ensure_ascii=False) + "\n"
        if args.output:
            args.output.write_text(text, encoding="utf-8")
        else:
            sys.stdout.write(text)
        return 0
    except InventoryError as error:
        sys.stderr.write(f"android_dex_inventory_error: {error.code}\n")
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
