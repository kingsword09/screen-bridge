import hashlib
import tempfile
import unittest
import zipfile
from pathlib import Path

import map_android_apk_native_sources as mapper


def sha(data):
    return hashlib.sha256(data).hexdigest()


class AndroidNativeSourceMappingTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.arm_rust = b"arm64 rust library bytes"
        self.x64_rust = b"x86 rust library bytes"
        self.arm_aar = b"arm64 aar library bytes"
        self.x64_aar = b"x86 aar library bytes"
        self.aar = self.root / "androidx.graphics/graphics-path/1.1.0/expected/graphics-path-1.1.0.aar"
        self.aar.parent.mkdir(parents=True)
        with zipfile.ZipFile(self.aar, "w", compression=zipfile.ZIP_STORED) as archive:
            archive.writestr("jni/arm64-v8a/libgraphics.so", self.arm_aar)
            archive.writestr("jni/x86_64/libgraphics.so", self.x64_aar)
        self.aar_hash = sha(self.aar.read_bytes())
        self.runtime = {
            "schema": "screenbridge.android-gradle-runtime-dependency-inventory",
            "schema_version": 1,
            "resolution_inputs_sha256": {"Cargo.lock": "a" * 64},
            "components": [{"group": "androidx.graphics", "name": "graphics-path", "version": "1.1.0",
                            "license_metadata": {"status": "declared", "licenses": [{"name": "Apache-2.0"}]}}],
            "artifacts": [{"configuration": "agentReleaseRuntimeClasspath", "group": "androidx.graphics",
                           "name": "graphics-path", "version": "1.1.0", "artifact": "graphics-path-1.1.0.aar",
                           "sha256": self.aar_hash}],
        }
        self.scopes = {
            "aarch64-linux-android": self.rust_scope("aarch64-linux-android", self.arm_rust),
            "x86_64-linux-android": self.rust_scope("x86_64-linux-android", self.x64_rust),
        }
        self.packages = [self.package_report("debug"), self.package_report("release")]

    def rust_scope(self, target, artifact):
        return {
            "target": target,
            "artifact_sha256": sha(artifact),
            "spdx_sha256": "b" * 64,
            "lockfile_sha256": "c" * 64,
            "partial": True,
            "binary_composition_verified": False,
            "collection": {"method": "tool_collected", "target_filter_evidence": "tool_collected",
                           "toolchain": "rustup-1.97.1"},
            "packages": ["source-ref"],
        }

    def package_report(self, build_type, *, arm_rust=None):
        arm_rust = self.arm_rust if arm_rust is None else arm_rust
        libs = [
            {"path": "lib/arm64-v8a/libscreenbridge_mobile.so", "abi": "arm64-v8a", "sha256": sha(arm_rust)},
            {"path": "lib/arm64-v8a/libgraphics.so", "abi": "arm64-v8a", "sha256": sha(self.arm_aar)},
            {"path": "lib/x86_64/libscreenbridge_mobile.so", "abi": "x86_64", "sha256": sha(self.x64_rust)},
            {"path": "lib/x86_64/libgraphics.so", "abi": "x86_64", "sha256": sha(self.x64_aar)},
        ]
        return {
            "schema": "screenbridge.android-apk-content-inventory",
            "schema_version": 1,
            "build_type": build_type,
            "artifacts": [
                {"variant": "controller", "sha256": "d" * 64, "native_libraries": libs},
                {"variant": "agent", "sha256": "e" * 64, "native_libraries": libs},
            ],
        }

    def assert_code(self, code, call):
        with self.assertRaises(mapper.MappingError) as caught:
            call()
        self.assertEqual(caught.exception.code, code)

    def test_maps_package_native_libraries_to_rust_and_exact_aar_member_bytes(self):
        report = mapper.map_native_sources(self.packages, self.runtime, self.scopes, self.root)
        self.assertTrue(report["all_packaged_native_libraries_exactly_mapped"])
        self.assertEqual(report["native_library_count"], 4)
        arm = next(item for item in report["native_libraries"] if item["apk_native_path"].endswith("libgraphics.so") and item["abi"] == "arm64-v8a")
        origin = arm["exact_hash_origins"][0]
        self.assertEqual(origin["origin_kind"], "gradle_runtime_aar_exact_member_hash")
        self.assertEqual(origin["group"], "androidx.graphics")
        self.assertEqual(origin["license_metadata"]["status"], "declared")
        rust = next(item for item in report["native_libraries"] if item["apk_native_path"].endswith("libscreenbridge_mobile.so") and item["abi"] == "x86_64")
        self.assertEqual(rust["exact_hash_origins"][0]["origin_kind"], "rust_target_source_inventory_artifact_hash")
        self.assertEqual(rust["exact_hash_origins"][0]["source_package_count"], 1)

    def test_debug_inventory_alone_can_be_mapped_before_release_signing(self):
        report = mapper.map_native_sources(self.packages[:1], self.runtime, self.scopes, self.root)
        self.assertEqual(report["native_library_count"], 4)
        self.assertTrue(all(item["occurrences"][0]["build_type"] == "debug" for item in report["native_libraries"]))

    def test_unmapped_packaged_native_bytes_fail_closed(self):
        packages = [self.package_report("debug", arm_rust=b"unbound rust bytes")]
        self.assert_code("apk_native_source_unmapped", lambda: mapper.map_native_sources(packages, self.runtime, self.scopes, self.root))

    def test_aar_must_match_the_locked_gradle_artifact_hash(self):
        self.runtime["artifacts"][0]["sha256"] = "f" * 64
        self.assert_code("apk_native_source_unmapped", lambda: mapper.map_native_sources(self.packages[:1], self.runtime, self.scopes, self.root))

    def test_rust_scope_must_match_native_hash_and_be_tool_collected(self):
        self.scopes["aarch64-linux-android"]["collection"]["method"] = "caller_asserted"
        self.assert_code("rust_scope_binding_invalid", lambda: mapper.map_native_sources(self.packages[:1], self.runtime, self.scopes, self.root))

    def test_rust_scope_must_remain_partial_and_not_claim_full_binary_composition(self):
        self.scopes["x86_64-linux-android"]["binary_composition_verified"] = True
        self.assert_code("rust_scope_binding_invalid", lambda: mapper.map_native_sources(self.packages[:1], self.runtime, self.scopes, self.root))

    def test_missing_or_invalid_aar_is_not_treated_as_a_match(self):
        with zipfile.ZipFile(self.aar, "w") as archive:
            archive.writestr("../outside.so", self.arm_aar)
        self.runtime["artifacts"][0]["sha256"] = sha(self.aar.read_bytes())
        self.assert_code("aar_member_path_invalid", lambda: mapper.map_native_sources(self.packages[:1], self.runtime, self.scopes, self.root))

    def test_duplicate_package_inventory_build_type_is_rejected(self):
        self.assert_code("apk_inventory_duplicate_build_type", lambda: mapper.map_native_sources(
            [self.packages[0], self.package_report("debug")], self.runtime, self.scopes, self.root))

    def test_unapproved_license_metadata_is_preserved_as_pending_not_approved(self):
        self.runtime["components"][0]["license_metadata"] = {"status": "no_license_declared", "licenses": []}
        report = mapper.map_native_sources(self.packages[:1], self.runtime, self.scopes, self.root)
        origin = next(item for item in report["native_libraries"] if item["apk_native_path"].endswith("libgraphics.so"))["exact_hash_origins"][0]
        self.assertEqual(origin["license_metadata"]["status"], "no_license_declared")

    def test_reports_bind_the_input_inventory_files_without_echoing_paths(self):
        hashes = {"package": [{"build_type": "debug", "sha256": "1" * 64}], "gradle": "2" * 64,
                  "rust_scopes": {"aarch64-linux-android": "3" * 64},
                  "rust_spdx": {"aarch64-linux-android": "4" * 64}}
        report = mapper.map_native_sources(self.packages[:1], self.runtime, self.scopes, self.root, hashes)
        self.assertEqual(report["package_inventory_sha256"], [{"build_type": "debug", "sha256": "1" * 64}])
        self.assertEqual(report["gradle_inventory_sha256"], "2" * 64)
        self.assertNotIn(str(self.root), str(report))

