"""Release-blocking tests for the artifact manifest generator."""

from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

from release_artifacts import ManifestError, assemble_manifest, make_record, verify_manifest, _write_json


class ReleaseArtifactManifestTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.assets = self.root / "assets"
        self.assets.mkdir()
        self.mac = self.assets / "screenbridge-macos-arm64.pkg"
        self.windows = self.assets / "screenbridge-windows-x64-setup.exe"
        self.mac.write_bytes(b"mac package fixture")
        self.windows.write_bytes(b"windows package fixture")
        self.records = self.root / "records"
        self.records.mkdir()
        self.mac_record_path = self.records / "mac.json"
        self.windows_record_path = self.records / "windows.json"
        self.mac_record = self.make_record(
            self.mac,
            platform="macos",
            variant="arm64-pkg",
            artifact_signing_status="unsigned",
            application_signing_status="signed",
            identity_identifier="io.github.screenbridge",
            fingerprint_algorithm="SHA1",
            fingerprint="a" * 40,
        )
        self.windows_record = self.make_record(
            self.windows,
            platform="windows",
            variant="x64-setup",
            artifact_signing_status="unsigned",
            application_signing_status="unsigned",
            identity_identifier="ScreenBridge Windows Installer",
        )
        _write_json(self.mac_record_path, self.mac_record)
        _write_json(self.windows_record_path, self.windows_record)
        self.manifest = self.root / "release-artifacts.json"

    def tearDown(self) -> None:
        self.temp.cleanup()

    def make_record(self, artifact: Path, *, platform: str, variant: str,
                    artifact_signing_status: str, application_signing_status: str,
                    identity_identifier: str, fingerprint_algorithm: str | None = None,
                    fingerprint: str | None = None, version: str = "0.5.0",
                    tag: str | None = None, artifact_fingerprint_algorithm: str | None = None,
                    artifact_fingerprint: str | None = None) -> dict:
        return make_record(
            artifact,
            platform=platform,
            variant=variant,
            version=version,
            tag=tag or "v" + version,
            tag_prefix="v",
            run_id="123456789",
            run_attempt="1",
            repository="owner/screen-bridge",
            artifact_signing_status=artifact_signing_status,
            app_signing_status=application_signing_status,
            identity_identifier=identity_identifier,
            fingerprint_algorithm=fingerprint_algorithm,
            fingerprint=fingerprint,
            artifact_fingerprint_algorithm=artifact_fingerprint_algorithm,
            artifact_fingerprint=artifact_fingerprint,
        )

    def assemble(self, records: list[Path] | None = None) -> dict:
        return assemble_manifest(
            records=records or [self.mac_record_path, self.windows_record_path],
            assets_dir=self.assets,
            output=self.manifest,
            tag="v0.5.0",
            version="0.5.0",
            tag_prefix="v",
            expected={("macos", "arm64-pkg"), ("windows", "x64-setup")},
            run_id="123456789",
            run_attempt="1",
            repository="owner/screen-bridge",
        )

    def test_valid_manifest_has_hashes_signing_identity_and_ci_run(self) -> None:
        manifest = self.assemble()
        self.assertEqual(manifest["schema_version"], "1.0")
        self.assertEqual(manifest["ci_run"]["run_id"], "123456789")
        self.assertEqual(len(manifest["artifacts"]), 2)
        mac = next(item for item in manifest["artifacts"] if item["platform"] == "macos")
        self.assertEqual(mac["artifact_signing_status"], "unsigned")
        self.assertEqual(mac["application_signing_status"], "signed")
        self.assertEqual(mac["identity_fingerprint"]["algorithm"], "SHA1")
        verify_manifest(
            self.manifest, self.assets, tag="v0.5.0", version="0.5.0", tag_prefix="v",
            expected={("macos", "arm64-pkg"), ("windows", "x64-setup")},
            run_id="123456789", run_attempt="1", repository="owner/screen-bridge",
        )
        self.assertNotIn(str(self.root), self.manifest.read_text(encoding="utf-8"))

    def test_missing_artifact_blocks_assembly(self) -> None:
        self.windows.unlink()
        with self.assertRaisesRegex(ManifestError, "missing or unreadable"):
            self.assemble()

    def test_tampered_artifact_blocks_assembly_and_publish_verification(self) -> None:
        self.mac.write_bytes(b"tampered package")
        with self.assertRaisesRegex(ManifestError, "integrity check failed"):
            self.assemble()

        # A previously assembled manifest is rechecked against the release directory as well.
        self.mac.write_bytes(b"mac package fixture")
        self.assemble()
        self.mac.write_bytes(b"tampered package")
        with self.assertRaisesRegex(ManifestError, "integrity check failed"):
            verify_manifest(
                self.manifest, self.assets, tag="v0.5.0", version="0.5.0", tag_prefix="v",
                expected={("macos", "arm64-pkg"), ("windows", "x64-setup")},
                run_id="123456789", run_attempt="1", repository="owner/screen-bridge",
            )

    def test_tag_or_version_mismatch_blocks_record_creation(self) -> None:
        with self.assertRaisesRegex(ManifestError, "tag and package version"):
            self.make_record(
                self.mac,
                platform="macos",
                variant="arm64-pkg",
                artifact_signing_status="signed",
                application_signing_status="signed",
                identity_identifier="io.github.screenbridge",
                fingerprint_algorithm="SHA1",
                fingerprint="a" * 40,
                version="0.5.1",
                tag="v0.5.0",
            )

    def test_missing_expected_variant_blocks_assembly(self) -> None:
        with self.assertRaisesRegex(ManifestError, "required artifact record is missing"):
            assemble_manifest(
                records=[self.mac_record_path],
                assets_dir=self.assets,
                output=self.manifest,
                tag="v0.5.0",
                version="0.5.0",
                tag_prefix="v",
                expected={("macos", "arm64-pkg"), ("windows", "x64-setup")},
                run_id="123456789",
                run_attempt="1",
                repository="owner/screen-bridge",
            )

    def test_signed_application_requires_identity_fingerprint(self) -> None:
        with self.assertRaisesRegex(ManifestError, "missing its identity fingerprint"):
            self.make_record(
                self.mac,
                platform="macos",
                variant="arm64-pkg",
                artifact_signing_status="signed",
                application_signing_status="signed",
                identity_identifier="io.github.screenbridge",
            )

    def test_signed_application_is_recorded_independently_from_unsigned_installer(self) -> None:
        record = self.make_record(
            self.windows,
            platform="windows", variant="x64-setup",
            artifact_signing_status="unsigned", application_signing_status="signed",
            identity_identifier="ScreenBridge Windows Application",
            fingerprint_algorithm="SHA1", fingerprint="b" * 40,
        )
        _write_json(self.windows_record_path, record)
        windows = next(item for item in self.assemble()["artifacts"] if item["platform"] == "windows")
        self.assertEqual(windows["artifact_signing_status"], "unsigned")
        self.assertEqual(windows["application_signing_status"], "signed")
        self.assertEqual(windows["identity_fingerprint"]["value"], "b" * 40)
        self.assertNotIn("artifact_identity_fingerprint", windows)

    def test_signed_installer_does_not_imply_signed_application(self) -> None:
        record = self.make_record(
            self.windows,
            platform="windows", variant="x64-setup",
            artifact_signing_status="signed", application_signing_status="unsigned",
            identity_identifier="ScreenBridge Windows Application",
            artifact_fingerprint_algorithm="SHA1", artifact_fingerprint="c" * 40,
        )
        _write_json(self.windows_record_path, record)
        windows = next(item for item in self.assemble()["artifacts"] if item["platform"] == "windows")
        self.assertEqual(windows["artifact_signing_status"], "signed")
        self.assertEqual(windows["application_signing_status"], "unsigned")
        self.assertIsNone(windows["identity_fingerprint"])
        self.assertEqual(windows["artifact_identity_fingerprint"]["value"], "c" * 40)
        verify_manifest(self.manifest, self.assets, tag="v0.5.0", version="0.5.0", tag_prefix="v")

    def test_distinct_installer_and_application_signers_are_preserved(self) -> None:
        record = self.make_record(
            self.windows,
            platform="windows", variant="x64-setup",
            artifact_signing_status="signed", application_signing_status="signed",
            identity_identifier="ScreenBridge Windows Application",
            fingerprint_algorithm="SHA1", fingerprint="b" * 40,
            artifact_fingerprint_algorithm="SHA256", artifact_fingerprint="c" * 64,
        )
        _write_json(self.windows_record_path, record)
        windows = next(item for item in self.assemble()["artifacts"] if item["platform"] == "windows")
        self.assertEqual(windows["identity_fingerprint"], {"algorithm": "SHA1", "value": "b" * 40})
        self.assertEqual(windows["artifact_identity_fingerprint"], {"algorithm": "SHA256", "value": "c" * 64})

    def test_unsigned_installer_cannot_carry_a_signer_fingerprint(self) -> None:
        self.windows_record["artifact"]["artifact_identity_fingerprint"] = {
            "algorithm": "SHA1", "value": "c" * 40
        }
        _write_json(self.windows_record_path, self.windows_record)
        with self.assertRaisesRegex(ManifestError, "unsigned artifact must not carry"):
            self.assemble()


if __name__ == "__main__":
    unittest.main()
