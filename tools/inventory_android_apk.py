#!/usr/bin/env python3
"""Read-only APK contents inventory and Android native-library load-alignment check.

The report binds ZIP member hashes to the APK hash and checks required ABI libraries. It does not
claim APK signing, dependency provenance, license approval, or source-to-binary composition.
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
from pathlib import Path, PurePosixPath
from typing import Any


MAX_ARCHIVE_FILES = 16_384
MAX_APK_BYTES = 1024 * 1024 * 1024
MAX_ARCHIVE_CONTENT_BYTES = 1024 * 1024 * 1024
MAX_MEMBER_BYTES = 512 * 1024 * 1024
REQUIRED_NATIVE_LIBS = {
    "arm64-v8a": {"machine": 183, "class_bits": 64, "machine_name": "aarch64"},
    "x86_64": {"machine": 62, "class_bits": 64, "machine_name": "x86_64"},
}
MIN_LOAD_ALIGNMENT = 16 * 1024


class InventoryError(Exception):
    """A stable error code that never includes input paths or untrusted archive text."""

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


def _member_kind(info: zipfile.ZipInfo) -> str:
    name = getattr(info, "orig_filename", info.filename)
    if name != info.filename:
        _fail("archive_member_path_invalid")
    if not name or "\x00" in name or "\\" in name or name.startswith("/"):
        _fail("archive_member_path_invalid")
    path = PurePosixPath(name)
    parts = name.rstrip("/").split("/")
    if not parts or any(part in ("", ".", "..") for part in parts) or ":" in parts[0]:
        _fail("archive_member_path_invalid")
    if len(parts) > 32 or any(len(part.encode("utf-8", errors="strict")) > 255 for part in parts):
        _fail("archive_member_path_invalid")
    if path.is_absolute():
        _fail("archive_member_path_invalid")
    mode = info.external_attr >> 16
    file_type = stat.S_IFMT(mode) if info.create_system == 3 else 0
    if file_type == stat.S_IFLNK or file_type not in (0, stat.S_IFREG, stat.S_IFDIR):
        _fail("archive_member_unsupported_type")
    if info.is_dir() or file_type == stat.S_IFDIR:
        if info.file_size != 0:
            _fail("archive_directory_size_invalid")
        return "directory"
    if file_type == stat.S_IFREG or file_type == 0:
        return "file"
    _fail("archive_member_unsupported_type")


def _elf_load_segments(data: bytes) -> dict[str, Any]:
    if len(data) < 64 or data[:4] != b"\x7fELF":
        _fail("native_library_not_elf")
    elf_class, encoding, ident_version = data[4], data[5], data[6]
    if elf_class not in (1, 2) or encoding not in (1, 2) or ident_version != 1:
        _fail("native_library_elf_header_invalid")
    endian = "<" if encoding == 1 else ">"
    class_bits = 32 if elf_class == 1 else 64
    header_bytes = 52 if elf_class == 1 else 64
    if len(data) < header_bytes:
        _fail("native_library_elf_header_invalid")
    machine = struct.unpack_from(endian + "H", data, 18)[0]
    if elf_class == 1:
        phoff = struct.unpack_from(endian + "I", data, 28)[0]
        phentsize, phnum = struct.unpack_from(endian + "HH", data, 42)
        minimum_entry_bytes = 32
    else:
        phoff = struct.unpack_from(endian + "Q", data, 32)[0]
        phentsize, phnum = struct.unpack_from(endian + "HH", data, 54)
        minimum_entry_bytes = 56
    if not 0 < phnum <= 4096 or phentsize < minimum_entry_bytes:
        _fail("native_library_program_headers_invalid")
    table_size = phentsize * phnum
    if phoff > len(data) or table_size > len(data) - phoff:
        _fail("native_library_program_headers_invalid")

    loads: list[dict[str, int]] = []
    for index in range(phnum):
        offset = phoff + index * phentsize
        p_type = struct.unpack_from(endian + "I", data, offset)[0]
        if p_type != 1:  # PT_LOAD
            continue
        if elf_class == 1:
            header = struct.unpack_from(endian + "IIIIIIII", data, offset)
            p_offset, p_vaddr, p_filesz, p_memsz, p_align = header[1], header[2], header[4], header[5], header[7]
        else:
            p_offset, p_vaddr = struct.unpack_from(endian + "QQ", data, offset + 8)
            p_filesz, p_memsz, p_align = struct.unpack_from(endian + "QQQ", data, offset + 32)
        if p_align not in (0, 1) and p_align & (p_align - 1):
            _fail("native_library_load_segment_invalid")
        if p_filesz > p_memsz or p_offset > len(data) or p_filesz > len(data) - p_offset:
            _fail("native_library_load_segment_invalid")
        if p_align > 1 and p_offset % p_align != p_vaddr % p_align:
            _fail("native_library_load_segment_invalid")
        loads.append({"file_offset": p_offset, "virtual_address": p_vaddr, "alignment_bytes": p_align})
    if not loads:
        _fail("native_library_load_segment_missing")
    return {"class_bits": class_bits, "machine": machine, "load_segments": loads}


def _native_zip_data_offset(path: Path, info: zipfile.ZipInfo) -> int:
    try:
        with path.open("rb") as stream:
            stream.seek(info.header_offset)
            header = stream.read(30)
            if len(header) != 30 or struct.unpack_from("<I", header)[0] != 0x04034B50:
                _fail("native_library_zip_header_invalid")
            name_length, extra_length = struct.unpack_from("<HH", header, 26)
            local_name = stream.read(name_length)
            if local_name != info.filename.encode("utf-8"):
                _fail("native_library_zip_header_invalid")
            if len(stream.read(extra_length)) != extra_length:
                _fail("native_library_zip_header_invalid")
        return info.header_offset + 30 + name_length + extra_length
    except OSError:
        _fail("native_library_zip_header_invalid")


def _inventory_one(role: str, build_type: str, path: Path) -> dict[str, Any]:
    if not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,31}", role):
        _fail("apk_role_invalid")
    try:
        initial_stat = path.lstat()
    except OSError:
        _fail("apk_unavailable")
    if not stat.S_ISREG(initial_stat.st_mode) or initial_stat.st_size <= 0 or initial_stat.st_size > MAX_APK_BYTES:
        _fail("apk_size_or_type_invalid")
    before = _sha256_file(path)
    try:
        with zipfile.ZipFile(path, "r") as archive:
            infos = archive.infolist()
            if not infos or len(infos) > MAX_ARCHIVE_FILES:
                _fail("archive_limits_exceeded")
            names: set[str] = set()
            normalized_names: set[str] = set()
            file_infos: list[zipfile.ZipInfo] = []
            total_size = 0
            for info in infos:
                kind = _member_kind(info)
                if info.filename in names:
                    _fail("archive_member_duplicate")
                names.add(info.filename)
                normalized = info.filename.rstrip("/")
                if normalized in normalized_names:
                    _fail("archive_member_duplicate")
                normalized_names.add(normalized)
                if info.flag_bits & 1:
                    _fail("archive_member_encrypted")
                if info.compress_type not in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED):
                    _fail("archive_compression_unsupported")
                if kind == "directory":
                    continue
                if info.file_size < 0 or info.file_size > MAX_MEMBER_BYTES:
                    _fail("archive_limits_exceeded")
                total_size += info.file_size
                if total_size > MAX_ARCHIVE_CONTENT_BYTES:
                    _fail("archive_limits_exceeded")
                file_infos.append(info)

            files: list[dict[str, Any]] = []
            native_by_abi: dict[str, list[dict[str, Any]]] = {}
            dex_count = 0
            has_manifest = False
            for info in file_infos:
                digest = hashlib.sha256()
                retain = info.filename.endswith(".so")
                content = bytearray() if retain else None
                actual_size = 0
                with archive.open(info, "r") as member:
                    for chunk in iter(lambda: member.read(1024 * 1024), b""):
                        actual_size += len(chunk)
                        if actual_size > info.file_size or actual_size > MAX_MEMBER_BYTES:
                            _fail("archive_member_size_mismatch")
                        digest.update(chunk)
                        if content is not None:
                            content.extend(chunk)
                if actual_size != info.file_size:
                    _fail("archive_member_size_mismatch")
                files.append({"path": info.filename, "size_bytes": actual_size, "sha256": digest.hexdigest()})
                if info.filename == "AndroidManifest.xml":
                    has_manifest = True
                if re.fullmatch(r"classes(?:[2-9][0-9]*)?\.dex", PurePosixPath(info.filename).name):
                    dex_count += 1
                if content is not None:
                    parts = PurePosixPath(info.filename).parts
                    if len(parts) < 3 or parts[0] != "lib":
                        _fail("native_library_path_invalid")
                    zip_data_offset = _native_zip_data_offset(path, info)
                    if info.compress_type != zipfile.ZIP_STORED or zip_data_offset % MIN_LOAD_ALIGNMENT:
                        _fail("native_library_zip_alignment_invalid")
                    abi = parts[1]
                    expected = REQUIRED_NATIVE_LIBS.get(abi)
                    elf = _elf_load_segments(bytes(content))
                    if expected is None or elf["machine"] != expected["machine"] or elf["class_bits"] != expected["class_bits"]:
                        _fail("native_library_abi_mismatch")
                    alignments = [segment["alignment_bytes"] for segment in elf["load_segments"]]
                    native = {
                        "path": info.filename,
                        "sha256": digest.hexdigest(),
                        "size_bytes": actual_size,
                        "abi": abi,
                        "elf_machine": expected["machine_name"],
                        "elf_class_bits": elf["class_bits"],
                        "load_segment_alignments_bytes": alignments,
                        "minimum_load_alignment_bytes": min(alignments),
                        "minimum_16k_page_alignment_pass": min(alignments) >= MIN_LOAD_ALIGNMENT,
                        "zip_compression_method": info.compress_type,
                        "zip_data_offset_bytes": zip_data_offset,
                        "zip_data_offset_16k_aligned": True,
                    }
                    native_by_abi.setdefault(abi, []).append(native)
        if not has_manifest or dex_count == 0:
            _fail("apk_required_members_missing")
        for abi in REQUIRED_NATIVE_LIBS:
            libs = native_by_abi.get(abi, [])
            if not libs or not any(lib["path"] == f"lib/{abi}/libscreenbridge_mobile.so" for lib in libs):
                _fail("apk_required_native_library_missing")
            if any(not lib["minimum_16k_page_alignment_pass"] for lib in libs):
                _fail("native_library_16k_alignment_failed")
        if _sha256_file(path) != before:
            _fail("apk_changed_during_inspection")
        return {
            "variant": role,
            "build_type": build_type,
            "sha256": before,
            "size_bytes": initial_stat.st_size,
            "zip_file_count": len(files),
            "uncompressed_content_size_bytes": total_size,
            "dex_file_count": dex_count,
            "native_libraries": [lib for abi in sorted(native_by_abi) for lib in native_by_abi[abi]],
            "files": files,
            "signature_status": "not_checked_by_this_tool",
        }
    except InventoryError:
        raise
    except (OSError, zipfile.BadZipFile, zipfile.LargeZipFile, RuntimeError, ValueError, struct.error):
        _fail("apk_archive_invalid")


def inventory(apks: list[tuple[str, Path]], build_type: str = "debug") -> dict[str, Any]:
    roles = [role for role, _ in apks]
    if build_type not in ("debug", "release") or len(apks) != 2 or set(roles) != {"controller", "agent"} or len(set(roles)) != len(roles):
        _fail("apk_variants_invalid")
    artifacts = [_inventory_one(role, build_type, path) for role, path in sorted(apks)]
    return {
        "schema": "screenbridge.android-apk-content-inventory",
        "schema_version": 1,
        "captured_at_utc": dt.datetime.now(dt.timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z"),
        "scope": "complete_regular_zip_member_hashes_and_required_native_elf_alignment",
        "build_type": build_type,
        "inventory_tool_sha256": _sha256_file(Path(__file__)),
        "limits": [
            "This inventories APK files and native ELF load segments, not their source dependencies or licenses.",
            "APK signer and APK Signature Scheme blocks are not verified by this tool.",
            "ZIP member hashes are bound to the whole APK hash but do not prove source-to-binary provenance.",
            "For each native library, both PT_LOAD alignment and uncompressed ZIP data offset must support 16 KiB pages.",
        ],
        "artifacts": artifacts,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="只读清点 Android APK ZIP 文件哈希并验证 native ELF 16 KiB 对齐")
    parser.add_argument("--apk", action="append", required=True, metavar="VARIANT=PATH", help="重复指定 controller 与 agent APK")
    parser.add_argument("--build-type", choices=("debug", "release"), required=True, help="标记实际输入包的构建类型")
    parser.add_argument("--output", required=True, type=Path, help="JSON 清单输出文件")
    args = parser.parse_args(argv)
    apks: list[tuple[str, Path]] = []
    for value in args.apk:
        if "=" not in value:
            print(json.dumps({"inventory_written": False, "reason": "apk_argument_invalid"}), file=sys.stderr)
            return 2
        role, raw_path = value.split("=", 1)
        apks.append((role, Path(raw_path)))
    try:
        report = inventory(apks, args.build_type)
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    except (InventoryError, OSError):
        print(json.dumps({"inventory_written": False, "reason": "apk_inventory_failed"}), file=sys.stderr)
        return 1
    print(json.dumps({
        "inventory_written": True,
        "artifact_count": len(report["artifacts"]),
        "native_library_count": sum(len(item["native_libraries"]) for item in report["artifacts"]),
        "all_required_native_libraries_16k_aligned": True,
    }))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
