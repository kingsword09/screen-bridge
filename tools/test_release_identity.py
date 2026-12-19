"""Configuration and fixture tests for cross-platform release identity checks."""

from __future__ import annotations

import copy
import json
import plistlib
import shutil
import tempfile
import unittest
from pathlib import Path

from release_identity import inspect_repository, validate_contract


ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "tools/fixtures/release-identity-source-sample.json"
SOURCE_FILES = (
    "mobile/android/app/build.gradle.kts", "mobile/android/version.properties",
    "tools/package-android.sh",
    "client/macos/Info.plist", "client/Cargo.toml", "tools/package-mac-pkg.sh",
    "tools/package-mac.sh", "installer/screenbridge.nsi", "client/src/host/service.rs",
    "tools/package-windows.ps1", ".github/workflows/build.yml", "mobile/ios/project.yml",
    "tools/package-ios-ipa.sh", "tools/release-notes.sh", ".github/workflows/ios.yml",
    ".github/workflows/android.yml", "mobile/ios/Info.plist", "mobile/ios/Broadcast/Info.plist",
    "mobile/ios/ScreenBridge.entitlements", "mobile/ios/Broadcast/ScreenBridgeBroadcast.entitlements",
)


class ReleaseIdentityTests(unittest.TestCase):
    def setUp(self) -> None:
        self.sample = json.loads(FIXTURE.read_text(encoding="utf-8"))

    def failing_checks(self, contract: dict) -> set[tuple[str, str]]:
        return {
            (item["platform"], item["check"])
            for item in validate_contract(contract)
            if item["status"] == "fail"
        }

    def source_snapshot(self) -> Path:
        """Copy only public identity declarations; never copy signing inputs or binaries."""
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        for relative in SOURCE_FILES:
            destination = root / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / relative, destination)
        return root

    def repository_failures(self, root: Path) -> set[str]:
        return {item["check"] for item in inspect_repository(root)["checks"] if item["status"] == "fail"}

    def mutate_plist(self, path: Path, change) -> None:
        value = plistlib.loads(path.read_bytes())
        change(value)
        path.write_bytes(plistlib.dumps(value))

    def test_source_configuration_fixture_passes_without_signing_claims(self) -> None:
        self.assertEqual(set(), self.failing_checks(self.sample))
        self.assertNotIn("release_signer_fingerprint", self.sample["android"])
        self.assertNotIn("certificate_sha256", self.sample["macos"])

    def test_android_identity_and_agent_separation_are_release_gates(self) -> None:
        contract = copy.deepcopy(self.sample)
        contract["android"]["controller_application_id"] += ".new"
        contract["android"]["agent_application_id"] = contract["android"]["controller_application_id"]
        failures = self.failing_checks(contract)
        self.assertIn(("android", "controller_application_id_preserved"), failures)
        self.assertIn(("android", "agent_identity_is_distinct_flavor"), failures)

    def test_android_established_signer_fingerprint_is_pinned(self) -> None:
        contract = copy.deepcopy(self.sample)
        contract["android"]["release_signer_sha256"] = "invalid"
        self.assertIn(("android", "established_release_signer_is_pinned"), self.failing_checks(contract))

    def test_macos_bundle_identity_and_package_destination_are_checked(self) -> None:
        contract = copy.deepcopy(self.sample)
        contract["macos"]["bundle_id"] += ".dev"
        contract["macos"]["pkg_install_location_is_applications"] = False
        failures = self.failing_checks(contract)
        self.assertIn(("macos", "bundle_id_matches_established_identity"), failures)
        self.assertIn(("macos", "package_installs_to_applications"), failures)

    def test_windows_installer_service_and_storage_identities_must_align(self) -> None:
        contract = copy.deepcopy(self.sample)
        contract["windows"]["service_name"] = "OtherService"
        contract["windows"]["registry_key"] = "Software\\OtherService"
        failures = self.failing_checks(contract)
        self.assertIn(("windows", "installer_and_service_names_match"), failures)
        self.assertIn(("windows", "settings_registry_identity"), failures)

    def test_ios_extension_identity_and_unsigned_distribution_are_explicit(self) -> None:
        contract = copy.deepcopy(self.sample)
        contract["ios"]["extension_bundle_id"] = contract["ios"]["app_bundle_id"]
        contract["ios"]["code_signing_allowed_no"] = False
        failures = self.failing_checks(contract)
        self.assertIn(("ios", "broadcast_extension_identity_is_stable"), failures)
        self.assertIn(("ios", "unsigned_ipa_policy_is_explicit"), failures)

    def test_repository_source_audit_passes_config_but_leaves_artifact_gates_open(self) -> None:
        report = inspect_repository(ROOT)
        self.assertTrue(report["configuration_valid"])
        self.assertEqual("source_configuration_only", report["scope"])
        self.assertEqual("not_checked", report["release_signature_fingerprints"])
        self.assertEqual("not_checked", report["installer_and_ipa_artifacts"])
        self.assertEqual("not_checked", report["installed_upgrade_behavior"])
        self.assertEqual("not_checked", report["ios_provisioned_app_groups_and_signed_entitlements"])

    def test_ios_app_group_entitlement_mismatch_fails_source_audit(self) -> None:
        root = self.source_snapshot()
        path = root / "mobile/ios/Broadcast/ScreenBridgeBroadcast.entitlements"
        self.mutate_plist(path, lambda value: value.update({"com.apple.security.application-groups": ["group.other.product"]}))
        self.assertIn("shared_app_group_entitlements_match", self.repository_failures(root))

    def test_ios_keychain_group_requires_shared_build_prefix(self) -> None:
        root = self.source_snapshot()
        path = root / "mobile/ios/ScreenBridge.entitlements"
        self.mutate_plist(path, lambda value: value.update({"keychain-access-groups": ["io.github.example.screenbridge.broadcast-shared"]}))
        self.assertIn("shared_keychain_entitlements_match", self.repository_failures(root))

    def test_ios_plist_group_values_must_match_shared_entitlements(self) -> None:
        for field, check in (
            ("ScreenBridgeAppGroup", "app_group_plists_match_entitlements"),
            ("ScreenBridgeKeychainAccessGroup", "keychain_group_plists_match_entitlements"),
        ):
            with self.subTest(field=field):
                root = self.source_snapshot()
                self.mutate_plist(root / "mobile/ios/Broadcast/Info.plist", lambda value: value.update({field: "other.group"}))
                self.assertIn(check, self.repository_failures(root))

    def test_ios_targets_must_bind_their_own_entitlement_files(self) -> None:
        root = self.source_snapshot()
        path = root / "mobile/ios/project.yml"
        text = path.read_text(encoding="utf-8").replace(
            "CODE_SIGN_ENTITLEMENTS: Broadcast/ScreenBridgeBroadcast.entitlements",
            "CODE_SIGN_ENTITLEMENTS: ScreenBridge.entitlements",
        )
        path.write_text(text, encoding="utf-8")
        self.assertIn("broadcast_entitlements_are_bound_to_targets", self.repository_failures(root))

    def test_ios_sample_buffer_mode_must_be_a_direct_extension_setting(self) -> None:
        root = self.source_snapshot()
        def nest_process_mode(value):
            extension = value["NSExtension"]
            mode = extension.pop("RPBroadcastProcessMode")
            extension["NSExtensionAttributes"] = {"RPBroadcastProcessMode": mode}
        self.mutate_plist(root / "mobile/ios/Broadcast/Info.plist", nest_process_mode)
        self.assertIn("broadcast_upload_process_mode_is_sample_buffer", self.repository_failures(root))

    def test_ios_extension_ffi_and_security_links_cannot_be_removed(self) -> None:
        for target_change in (
            lambda target: target.replace("        embed: false", "        embed: false\n        link: false"),
            lambda target: target.replace("      - sdk: Security.framework\n", ""),
            lambda target: target.replace('          - "-lresolv"\n', ""),
        ):
            with self.subTest(change=target_change):
                root = self.source_snapshot()
                path = root / "mobile/ios/project.yml"
                prefix, extension = path.read_text(encoding="utf-8").split("  ScreenBridgeBroadcast:", 1)
                path.write_text(prefix + "  ScreenBridgeBroadcast:" + target_change(extension), encoding="utf-8")
                self.assertIn("shared_host_ffi_link_configuration", self.repository_failures(root))

    def test_ios_extension_embedding_and_api_only_mode_are_required(self) -> None:
        for before, after in (
            ("APPLICATION_EXTENSION_API_ONLY: YES", "APPLICATION_EXTENSION_API_ONLY: NO"),
            ("        embed: true\n        link: false", "        embed: false\n        link: false"),
        ):
            with self.subTest(setting=before):
                root = self.source_snapshot()
                path = root / "mobile/ios/project.yml"
                path.write_text(path.read_text(encoding="utf-8").replace(before, after), encoding="utf-8")
                self.assertIn("broadcast_extension_is_embedded_safely", self.repository_failures(root))

    def test_ios_broadcast_media_frameworks_are_checked_in_extension_target(self) -> None:
        for name in ("ReplayKit", "VideoToolbox", "CoreImage", "CoreMedia", "CoreVideo"):
            with self.subTest(framework=name):
                root = self.source_snapshot()
                path = root / "mobile/ios/project.yml"
                prefix, extension = path.read_text(encoding="utf-8").split("  ScreenBridgeBroadcast:", 1)
                extension = extension.replace(f"      - sdk: {name}.framework\n", "")
                path.write_text(prefix + "  ScreenBridgeBroadcast:" + extension, encoding="utf-8")
                self.assertIn("broadcast_media_frameworks_are_linked", self.repository_failures(root))


if __name__ == "__main__":
    unittest.main()
