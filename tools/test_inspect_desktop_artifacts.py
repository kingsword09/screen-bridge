"""Fixture and boundary tests for read-only desktop artifact identity checks."""

from __future__ import annotations

import copy
import contextlib
import io
import json
import plistlib
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import inspect_desktop_artifacts as inspector


FIXTURE = Path(__file__).parent / "fixtures/windows-artifact-metadata-v1.json"


def command_result(args, returncode=0, stdout="", stderr=""):
    return inspector.subprocess.CompletedProcess(args, returncode, stdout, stderr)


class DesktopArtifactTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temporary = tempfile.TemporaryDirectory(prefix="screenbridge-desktop-artifact-test-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)

    def make_app(self, path: Path, bundle_id: str = inspector.EXPECTED_BUNDLE_ID,
                 version: str = "0.5.0", build: str = "202612121741") -> Path:
        executable = path / "Contents/MacOS/ScreenBridge"
        executable.parent.mkdir(parents=True, exist_ok=True)
        executable.write_bytes(b"fixture executable bytes")
        info = {
            "CFBundleIdentifier": bundle_id,
            "CFBundleShortVersionString": version,
            "CFBundleVersion": build,
            "CFBundleExecutable": "ScreenBridge",
        }
        (path / "Contents/Info.plist").write_bytes(plistlib.dumps(info))
        return path

    def mock_macos_tools(self, signature="adhoc", architectures="arm64"):
        def run(args, timeout=30):
            if args[0] == "codesign" and "-dv" in args:
                detail = "Signature=adhoc\n" if signature == "adhoc" else "Authority=ScreenBridge\n"
                return command_result(args, stdout=detail)
            if args[0] == "codesign" and "--verify" in args:
                return command_result(args, returncode=0 if signature != "invalid" else 1)
            if args[0] == "lipo":
                return command_result(args, stdout=architectures)
            if args[0] == "pkgutil" and "--check-signature" in args:
                return command_result(args, stdout="Package: fixture\nStatus: no signature\n")
            raise AssertionError(f"unexpected metadata command: {args[0]}")
        return run

    def test_macos_app_and_pkg_match_identity_version_arch_and_payload_bytes(self):
        app = self.make_app(self.root / "ScreenBridge.app")
        pkg = self.root / "screenbridge.pkg"
        pkg.write_bytes(b"pkg fixture")
        def expand(_pkg: Path, destination: Path) -> Path:
            component = destination / "screenbridge-app.pkg"
            payload_app = component / "Payload/ScreenBridge.app"
            self.make_app(payload_app)
            info = (
                f'<pkg-info identifier="{inspector.EXPECTED_BUNDLE_ID}.pkg" version="0.5.0" '
                f'install-location="/Applications"><bundle id="{inspector.EXPECTED_BUNDLE_ID}" '
                'version="0.5.0"/></pkg-info>'
            )
            component.mkdir(parents=True, exist_ok=True)
            (component / "PackageInfo").write_text(info, encoding="utf-8")
            return destination

        with patch.object(inspector, "_safe_command", side_effect=self.mock_macos_tools()), \
             patch.object(inspector, "_expand_package", side_effect=expand), \
             patch.object(inspector, "_package_signature", return_value="unsigned"):
            result = inspector.inspect_macos(app, pkg, "0.5.0")

        self.assertTrue(result["artifacts_valid"])
        self.assertEqual("adhoc", result["artifacts"][0]["signature_status"])
        self.assertEqual("unsigned", result["artifacts"][1]["signature_status"])
        self.assertTrue(result["checks"]["macos_pkg"]["payload_matches_inspected_app_executable"])
        self.assertNotIn(str(self.root), json.dumps(result))

        with patch.object(inspector, "_safe_command", side_effect=self.mock_macos_tools()), \
             patch.object(inspector, "_expand_package", side_effect=expand), \
             patch.object(inspector, "_package_signature", return_value="unsigned"):
            pkg_only = inspector.inspect_macos(None, pkg, "0.5.0")
        self.assertTrue(pkg_only["artifacts_valid"])
        self.assertNotIn("payload_matches_inspected_app_executable", pkg_only["checks"]["macos_pkg"])

    def test_package_signature_status_classifies_untrusted_and_missing(self):
        with patch.object(inspector, "_safe_command", side_effect=lambda args, timeout=30: command_result(
                args, returncode=1, stdout='Status: signed by a certificate that is not trusted\n')):
            self.assertEqual("signed_untrusted", inspector._package_signature(self.root / "untrusted.pkg"))
        with patch.object(inspector, "_safe_command", side_effect=lambda args, timeout=30: command_result(
                args, returncode=1, stdout='Package does not exist\n')):
            self.assertEqual("invalid_or_unknown", inspector._package_signature(self.root / "missing.pkg"))

    def test_macos_wrong_identity_version_or_arch_fails_closed(self):
        app = self.make_app(self.root / "ScreenBridge.app", bundle_id="io.github.example.other", version="0.4.0")
        with patch.object(inspector, "_safe_command", side_effect=self.mock_macos_tools(architectures="x86_64")):
            result = inspector.inspect_macos(app, None, "0.5.0")
        self.assertFalse(result["artifacts_valid"])
        checks = result["checks"]["macos_app"]
        self.assertFalse(checks["bundle_id_matches_expected"])
        self.assertFalse(checks["version_matches_expected"])
        self.assertFalse(checks["arm64_executable_present"])

    def test_invalid_code_signature_does_not_become_adhoc_or_valid(self):
        app = self.make_app(self.root / "ScreenBridge.app")
        with patch.object(inspector, "_safe_command", side_effect=self.mock_macos_tools(signature="invalid")):
            result = inspector.inspect_macos(app, None, "0.5.0")
        self.assertEqual("invalid", result["artifacts"][0]["signature_status"])
        self.assertFalse(result["checks"]["macos_app"]["code_signature_is_valid"])

    def test_app_executable_symlink_cannot_escape_bundle(self):
        app = self.make_app(self.root / "ScreenBridge.app")
        target = self.root / "outside"
        target.write_bytes(b"outside")
        executable = app / "Contents/MacOS/ScreenBridge"
        executable.unlink()
        executable.symlink_to(target)
        with self.assertRaisesRegex(ValueError, "macos_app_executable_path_invalid"):
            inspector._app_metadata(app, "0.5.0")

    def test_windows_metadata_fixture_matches_expected_artifacts(self):
        metadata = json.loads(FIXTURE.read_text(encoding="utf-8"))
        result = inspector.validate_windows_metadata(metadata, "0.5.0")
        self.assertTrue(result["artifacts_valid"])
        self.assertEqual("windows_pe_and_version_resource_metadata_only", result["scope"])
        self.assertEqual("not_checked", result["installed_upgrade_behavior"])

    def test_windows_metadata_cli_reports_sample_and_rejects_mismatch(self):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            result = inspector.main(["--windows-metadata", str(FIXTURE), "--expected-version", "0.5.0"])
        self.assertEqual(0, result)
        self.assertTrue(json.loads(output.getvalue())["artifacts_valid"])
        metadata = json.loads(FIXTURE.read_text(encoding="utf-8"))
        metadata["installer"]["product_version"] = "0.4.0"
        path = self.root / "mismatch.json"
        path.write_text(json.dumps(metadata), encoding="utf-8")
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            result = inspector.main(["--windows-metadata", str(path), "--expected-version", "0.5.0"])
        self.assertEqual(1, result)
        self.assertFalse(json.loads(output.getvalue())["artifacts_valid"])

    def test_windows_arch_version_filename_and_signature_mismatches_fail(self):
        base = json.loads(FIXTURE.read_text(encoding="utf-8"))
        mutations = (
            ("application", "architecture", "arm64", "application_is_x64_pe"),
            ("installer", "architecture", "x64", "installer_is_x86_nsis_pe"),
            ("application", "file_name", "other.exe", "application_filename_is_stable"),
            ("installer", "product_name", "OtherProduct", "installer_product_name_matches"),
            ("installer", "product_version", "0.4.0", "installer_product_version_matches"),
            ("installer", "signature_status", "signed_invalid", "installer_signature_is_classified"),
        )
        for artifact, key, value, expected_check in mutations:
            with self.subTest(check=expected_check):
                metadata = copy.deepcopy(base)
                metadata[artifact][key] = value
                result = inspector.validate_windows_metadata(metadata, "0.5.0")
                self.assertFalse(result["artifacts_valid"])
                self.assertFalse(result["checks"]["windows"][expected_check])

    def test_windows_signed_artifact_requires_a_fingerprint(self):
        metadata = json.loads(FIXTURE.read_text(encoding="utf-8"))
        metadata["installer"]["signature_status"] = "signed_valid"
        metadata["installer"]["signer_sha256"] = None
        result = inspector.validate_windows_metadata(metadata, "0.5.0")
        self.assertFalse(result["checks"]["windows"]["installer_signature_is_classified"])

    def test_unknown_windows_metadata_schema_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "windows_metadata_schema_invalid"):
            inspector.validate_windows_metadata({"schema": "unknown", "schema_version": 1}, "0.5.0")


if __name__ == "__main__":
    unittest.main()
