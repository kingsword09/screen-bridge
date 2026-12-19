import contextlib
import io
import json
import struct
import tempfile
import unittest
import warnings
import zipfile
from pathlib import Path
from unittest.mock import patch

import inventory_android_apk as inventory


def elf64(machine=183, alignment=16 * 1024, vaddr=0x10000):
    ident = b"\x7fELF" + bytes((2, 1, 1)) + bytes(9)
    header = ident + struct.pack("<HHIQQQIHHHHHH", 3, machine, 1, 0, 64, 0, 0, 64, 56, 1, 0, 0, 0)
    program = struct.pack("<IIQQQQQQ", 1, 5, 16 * 1024, vaddr, vaddr, 4, 4, alignment)
    return header + program + bytes(16 * 1024 - len(header) - len(program)) + b"ELF!"


def make_apk(path, *, arm=None, x86=None, extra=(), names=None):
    arm = elf64(183) if arm is None else arm
    x86 = elf64(62) if x86 is None else x86
    entries = names or [
        ("AndroidManifest.xml", b"binary manifest fixture"),
        ("classes.dex", b"dex fixture"),
        ("lib/arm64-v8a/libscreenbridge_mobile.so", arm),
        ("lib/x86_64/libscreenbridge_mobile.so", x86),
        *extra,
    ]
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        for name, content in entries:
            if name.endswith(".so"):
                info = zipfile.ZipInfo(name)
                info.compress_type = zipfile.ZIP_STORED
                file_offset = archive.fp.tell()
                needed = (16 * 1024 - (file_offset + 30 + len(name.encode("utf-8"))) % (16 * 1024)) % (16 * 1024)
                if 0 < needed < 4:
                    needed += 16 * 1024
                if needed:
                    info.extra = struct.pack("<HH", 0xD935, needed - 4) + bytes(needed - 4)
                archive.writestr(info, content)
            else:
                archive.writestr(name, content)
    return path


class AndroidApkInventoryTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.controller = make_apk(self.root / "controller.apk")
        self.agent = make_apk(self.root / "agent.apk")

    def call(self, controller=None, agent=None):
        return inventory.inventory([
            ("controller", controller or self.controller),
            ("agent", agent or self.agent),
        ])

    def assert_code(self, code, call):
        with self.assertRaises(inventory.InventoryError) as caught:
            call()
        self.assertEqual(caught.exception.code, code)

    def test_inventory_binds_every_zip_member_and_checks_real_elf_contract(self):
        report = self.call()
        self.assertEqual(report["scope"], "complete_regular_zip_member_hashes_and_required_native_elf_alignment")
        self.assertEqual(len(report["artifacts"]), 2)
        for artifact in report["artifacts"]:
            self.assertEqual(artifact["zip_file_count"], 4)
            self.assertEqual({native["abi"] for native in artifact["native_libraries"]}, {"arm64-v8a", "x86_64"})
            self.assertTrue(all(native["minimum_16k_page_alignment_pass"] for native in artifact["native_libraries"]))
            self.assertTrue(all(native["zip_data_offset_16k_aligned"] for native in artifact["native_libraries"]))
            self.assertEqual(artifact["signature_status"], "not_checked_by_this_tool")
            self.assertIn("AndroidManifest.xml", {entry["path"] for entry in artifact["files"]})

    def test_required_variants_are_distinct_and_complete(self):
        self.assert_code("apk_variants_invalid", lambda: inventory.inventory([("controller", self.controller)]))
        self.assert_code("apk_variants_invalid", lambda: inventory.inventory([
            ("controller", self.controller), ("controller", self.agent)
        ]))

    def test_missing_required_abi_library_fails_closed(self):
        path = make_apk(self.root / "missing.apk", names=[
            ("AndroidManifest.xml", b"m"), ("classes.dex", b"d"),
            ("lib/arm64-v8a/libscreenbridge_mobile.so", elf64(183)),
        ])
        self.assert_code("apk_required_native_library_missing", lambda: self.call(controller=path))

    def test_native_machine_must_match_abi_directory(self):
        path = make_apk(self.root / "wrong-abi.apk", x86=elf64(183))
        self.assert_code("native_library_abi_mismatch", lambda: self.call(controller=path))

    def test_every_load_segment_must_have_16k_alignment(self):
        path = make_apk(self.root / "4k.apk", arm=elf64(183, 4096), x86=elf64(62, 4096))
        self.assert_code("native_library_16k_alignment_failed", lambda: self.call(controller=path))

    def test_native_zip_members_must_be_uncompressed_and_16k_aligned(self):
        path = self.root / "zip-unaligned.apk"
        with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_STORED) as archive:
            for name, content in [
                ("AndroidManifest.xml", b"m"),
                ("classes.dex", b"d"),
                ("lib/arm64-v8a/libscreenbridge_mobile.so", elf64(183)),
                ("lib/x86_64/libscreenbridge_mobile.so", elf64(62)),
            ]:
                archive.writestr(name, content)
        self.assert_code("native_library_zip_alignment_invalid", lambda: self.call(controller=path))

    def test_load_segment_virtual_address_and_file_offset_must_be_congruent(self):
        path = make_apk(self.root / "misaligned.apk", arm=elf64(183, 16384, vaddr=0x10001))
        self.assert_code("native_library_load_segment_invalid", lambda: self.call(controller=path))

    def test_non_elf_native_library_is_rejected(self):
        path = make_apk(self.root / "not-elf.apk", arm=b"not an ELF")
        self.assert_code("native_library_not_elf", lambda: self.call(controller=path))

    def test_duplicate_and_traversal_members_are_rejected(self):
        duplicate = self.root / "duplicate.apk"
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            make_apk(duplicate, extra=[("classes.dex", b"duplicate")])
        self.assert_code("archive_member_duplicate", lambda: self.call(controller=duplicate))
        colliding = self.root / "directory-collision.apk"
        make_apk(colliding, extra=[("assets/", b""), ("assets", b"collision")])
        self.assert_code("archive_member_duplicate", lambda: self.call(controller=colliding))
        traversal = make_apk(self.root / "traversal.apk", extra=[("../outside", b"x")])
        self.assert_code("archive_member_path_invalid", lambda: self.call(controller=traversal))

    def test_archive_file_budget_fails_closed(self):
        with patch.object(inventory, "MAX_ARCHIVE_FILES", 2):
            self.assert_code("archive_limits_exceeded", self.call)

    def test_cli_failure_does_not_echo_private_path(self):
        output = io.StringIO()
        private = str(self.root / "private-account-192.0.2.8.apk")
        with contextlib.redirect_stderr(output):
            result = inventory.main(["--build-type", "release", "--apk", f"controller={private}", "--apk", f"agent={private}",
                                     "--output", str(self.root / "report.json")])
        self.assertEqual(result, 1)
        self.assertEqual(json.loads(output.getvalue())["reason"], "apk_inventory_failed")
        self.assertNotIn("private-account", output.getvalue())
        self.assertNotIn("192.0.2.8", output.getvalue())

