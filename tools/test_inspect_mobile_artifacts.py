import contextlib
import io
import json
import plistlib
import stat
import struct
import subprocess
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

import inspect_mobile_artifacts as inspect


APP_ID = "org.example.screenbridge"
CONTRACT = {
    "android": {
        "release_signer_sha256": "ab" * 32,
        "controller": {"identifier": APP_ID, "version": "0.1.0", "build": 100},
        "agent": {"identifier": APP_ID + ".agent", "version": "0.1.0-agent", "build": 100},
    },
    "ios": {"identifier": APP_ID, "extension_identifier": APP_ID + ".broadcast", "version": "0.1.0", "build": "100"},
}
FINGERPRINT = "ab" * 32


def macho(signed=False):
    header = struct.pack("<IIIIIIII", 0xFEEDFACF, 0x0100000C, 0, 2, int(signed), 16 if signed else 0, 0, 0)
    return header + (struct.pack("<IIII", 0x1D, 16, 48, 12) + b"signature123" if signed else b"")


class MobileArtifactTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.directory = Path(self.temp.name)
        self.apk = self.directory / "private-account-192.0.2.8.apk"
        self.apk.write_bytes(b"APK fixture; tool output supplied separately")

    def runner(self, badging=None, certs=None):
        def run(command):
            if command[0] == "aapt2":
                return badging if badging is not None else (
                    f"package: name='{APP_ID}' versionCode='100' versionName='0.1.0' platformBuildVersionName='17'\n"
                    "application-debuggable\napplication-label:'private label'\n"
                )
            return certs if certs is not None else (
                "Signer #1 certificate DN: C=US, O=Android, CN=Android Debug\n"
                f"Signer #1 certificate SHA-256 digest: {FINGERPRINT}\n"
                "Signer #1 certificate SHA-1 digest: private-unused-field\n"
            )
        return run

    def ipa(self, app_changes=None, extension_changes=None, app_binary=None, extension_binary=None,
            omit_extension=False, extra=()):
        app = {"CFBundleIdentifier": APP_ID, "CFBundleShortVersionString": "0.1.0",
               "CFBundleVersion": "100", "CFBundleExecutable": "ScreenBridge"}
        extension = {"CFBundleIdentifier": APP_ID + ".broadcast", "CFBundleShortVersionString": "0.1.0",
                     "CFBundleVersion": "100", "CFBundleExecutable": "ScreenBridgeBroadcast",
                     "NSExtension": {"NSExtensionPointIdentifier": "com.apple.broadcast-services-upload",
                                     "RPBroadcastProcessMode": "RPBroadcastProcessModeSampleBuffer",
                                     "NSExtensionPrincipalClass": "ScreenBridgeBroadcast.BroadcastUploadHandler"}}
        app.update(app_changes or {})
        extension.update(extension_changes or {})
        path = self.directory / "misleading-unsigned-private-name.ipa"
        with zipfile.ZipFile(path, "w") as archive:
            archive.writestr("Payload/ScreenBridge.app/Info.plist", plistlib.dumps(app))
            archive.writestr("Payload/ScreenBridge.app/ScreenBridge", app_binary if app_binary is not None else macho())
            if not omit_extension:
                archive.writestr("Payload/ScreenBridge.app/PlugIns/Broadcast.appex/Info.plist", plistlib.dumps(extension))
                archive.writestr("Payload/ScreenBridge.app/PlugIns/Broadcast.appex/ScreenBridgeBroadcast",
                                 extension_binary if extension_binary is not None else macho())
            for name, value in extra:
                archive.writestr(name, value)
        return path

    def assertFailure(self, code, call):
        with self.assertRaises(inspect.InspectionError) as caught:
            call()
        self.assertEqual(caught.exception.code, code)

    def test_verified_debug_apk_is_not_an_established_release_signer(self):
        result = inspect.inspect_apk(self.apk, "controller", CONTRACT, "aapt2", "apksigner", self.runner())
        self.assertEqual(result["signature_status"], "verified")
        self.assertEqual(result["signer_certificate_sha256"], [FINGERPRINT])
        self.assertEqual(result["signer_scope"], "debug_artifact_only")
        self.assertEqual(result["established_release_signer"], "not_checked")
        text = json.dumps(result)
        for value in (str(self.directory), "private-account", "192.0.2.8", "private label", "C=US"):
            self.assertNotIn(value, text)

    def test_release_apk_must_match_established_signer(self):
        badging = f"package: name='{APP_ID}' versionCode='100' versionName='0.1.0' platformBuildVersionName='17'\n"
        result = inspect.inspect_apk(self.apk, "controller", CONTRACT, "aapt2", "apksigner",
                                     self.runner(badging=badging))
        self.assertFalse(result["debuggable"])
        self.assertEqual("match", result["established_release_signer"])
        wrong = "cd" * 32
        certs = ("Signer #1 certificate DN: C=US, O=ScreenBridge, CN=Release\n"
                 f"Signer #1 certificate SHA-256 digest: {wrong}\n")
        self.assertFailure("apk_release_signer_mismatch", lambda: inspect.inspect_apk(
            self.apk, "controller", CONTRACT, "aapt2", "apksigner",
            self.runner(badging=badging, certs=certs)))

    def test_apk_identity_and_version_fail_closed(self):
        for body, code in [
            (f"package: name='private-identity' versionCode='100' versionName='0.1.0'", "apk_identity_mismatch"),
            (f"package: name='{APP_ID}' versionCode='99' versionName='0.1.0'", "apk_version_mismatch"),
            (f"package: name='{APP_ID}' versionCode='100' versionName='0.2.0'", "apk_version_mismatch"),
        ]:
            self.assertFailure(code, lambda body=body: inspect.inspect_apk(self.apk, "controller", CONTRACT, "aapt2", "apksigner", self.runner(badging=body)))

    def test_apk_signer_parse_failure_does_not_become_verified(self):
        for certs in ["", "Signer #1 certificate DN: private-subject\nSigner #1 certificate SHA-256 digest: bogus",
                      f"Signer #1 certificate SHA-256 digest: {FINGERPRINT}",
                      f"Signer #1 certificate DN: fixture\nSigner #1 certificate SHA-256 digest: {FINGERPRINT}\nSigner #1 certificate SHA-256 digest: {FINGERPRINT}"]:
            self.assertFailure("apk_signer_fingerprint_invalid", lambda certs=certs: inspect.inspect_apk(
                self.apk, "controller", CONTRACT, "aapt2", "apksigner", self.runner(certs=certs)))

    def test_apk_actual_tool_failure_and_missing_tool_fail(self):
        self.assertFailure("inspection_tool_failed", lambda: inspect.run_tool(["/usr/bin/false"]))
        self.assertFailure("android_tool_missing", lambda: inspect.find_android_tool("aapt2", self.directory / "missing-private-tool"))

    def test_apksigner_distinguishes_unsigned_from_invalid_signature_without_echoing_output(self):
        unsigned = b"DOES NOT VERIFY\nERROR: Missing META-INF/MANIFEST.MF\n"
        self.assertFailure("apk_signature_missing", lambda: inspect.parse_apksigner_verification(
            1, b"", unsigned))
        invalid = b"DOES NOT VERIFY\nERROR: APK Signature Scheme v2 signer #1: Digest mismatch in APK Signing Block\n"
        self.assertFailure("apk_signature_invalid", lambda: inspect.parse_apksigner_verification(
            1, b"", invalid))
        self.assertFailure("apk_signature_invalid", lambda: inspect.parse_apksigner_verification(
            1, b"", b"DOES NOT VERIFY\nERROR: private path /secret/cert.p12 invalid\n"))
        self.assertEqual(inspect.parse_apksigner_verification(
            0, b"Signer #1 certificate SHA-256 digest: " + FINGERPRINT.encode() + b"\n", b""),
            "Signer #1 certificate SHA-256 digest: " + FINGERPRINT + "\n")

    def test_unsigned_ipa_requires_actual_unsigned_macho_and_metadata(self):
        result = inspect.inspect_ipa(self.ipa(), CONTRACT)
        self.assertEqual(result["signature_status"], "unsigned")
        self.assertEqual(result["macho_binaries_inspected"], 2)
        self.assertEqual(result["provisioned_app_groups_and_keychain"], "not_checked")
        self.assertEqual(result["version"], "0.1.0")
        self.assertNotIn("misleading", json.dumps(result))

    def test_signed_binary_cannot_be_called_unsigned_by_filename(self):
        for kwargs in ({"app_binary": macho(True)}, {"extension_binary": macho(True)},
                       {"extra": [("Payload/ScreenBridge.app/_CodeSignature/CodeResources", b"signature resource")]},
                       {"extra": [("Payload/ScreenBridge.app/Frameworks/Hidden.dylib", macho(True))]}):
            self.assertFailure("ipa_signature_present_unsigned_policy_mismatch", lambda kwargs=kwargs: inspect.inspect_ipa(self.ipa(**kwargs), CONTRACT))

    def test_fat_executable_checks_each_slice(self):
        first, second = macho(), macho(True)
        offset1, offset2 = 48, 48 + len(first)
        fat = struct.pack(">II", 0xCAFEBABE, 2) + struct.pack(">IIIII", 0x0100000C, 0, offset1, len(first), 0) + struct.pack(">IIIII", 0x01000007, 0, offset2, len(second), 0) + first + second
        self.assertFailure("ipa_signature_present_unsigned_policy_mismatch", lambda: inspect.inspect_ipa(self.ipa(app_binary=fat), CONTRACT))

    def test_ipa_app_and_extension_identity_version_are_both_checked(self):
        for kwargs, code in [
            ({"app_changes": {"CFBundleIdentifier": "private-wrong"}}, "ipa_identity_mismatch"),
            ({"extension_changes": {"CFBundleIdentifier": "private-wrong"}}, "ipa_identity_mismatch"),
            ({"app_changes": {"CFBundleVersion": "101"}}, "ipa_version_mismatch"),
            ({"extension_changes": {"CFBundleShortVersionString": "0.2.0"}}, "ipa_version_mismatch"),
        ]:
            self.assertFailure(code, lambda kwargs=kwargs: inspect.inspect_ipa(self.ipa(**kwargs), CONTRACT))

    def test_missing_or_wrong_extension_fails(self):
        self.assertFailure("ipa_extension_count_invalid", lambda: inspect.inspect_ipa(self.ipa(omit_extension=True), CONTRACT))
        self.assertFailure("ipa_extension_configuration_mismatch", lambda: inspect.inspect_ipa(self.ipa(extension_changes={"NSExtension": {"NSExtensionPointIdentifier": "private-wrong"}}), CONTRACT))

    def test_ipa_traversal_absolute_windows_paths_and_symlinks_fail(self):
        for name in ("../private", "/private/file", "Payload/../private", "Payload\\private", "C:/private", "Payload//private"):
            self.assertFailure("ipa_archive_path_invalid", lambda name=name: inspect.inspect_ipa(self.ipa(extra=[(name, b"private")]), CONTRACT))
        link = zipfile.ZipInfo("Payload/ScreenBridge.app/private-link")
        link.create_system = 3
        link.external_attr = (stat.S_IFLNK | 0o777) << 16
        self.assertFailure("ipa_archive_member_unsupported", lambda: inspect.inspect_ipa(self.ipa(extra=[(link, b"../private-target")]), CONTRACT))

    def test_archive_duplicates_and_size_budgets_fail(self):
        with self.assertWarns(UserWarning):
            path = self.ipa(extra=[("Payload/ScreenBridge.app/Info.plist", b"duplicate")])
        self.assertFailure("ipa_archive_duplicate_member", lambda: inspect.inspect_ipa(path, CONTRACT))
        path = self.ipa()
        with patch.object(inspect, "MAX_ARCHIVE_FILES", 1):
            self.assertFailure("ipa_archive_limits_exceeded", lambda: inspect.inspect_ipa(path, CONTRACT))
        with patch.object(inspect, "MAX_PLIST_BYTES", 10):
            self.assertFailure("ipa_archive_limits_exceeded", lambda: inspect.inspect_ipa(path, CONTRACT))

    def test_invalid_or_missing_executable_does_not_claim_unsigned(self):
        for binary in (b"not a macho", macho()[:12], struct.pack("<IIIIIIII", 0xFEEDFACF, 0, 0, 2, 4097, 0, 0, 0)):
            self.assertFailure("ipa_executable_invalid", lambda binary=binary: inspect.inspect_ipa(self.ipa(app_binary=binary), CONTRACT))
        self.assertFailure("ipa_executable_missing", lambda: inspect.inspect_ipa(self.ipa(app_changes={"CFBundleExecutable": "Other"}), CONTRACT))

    def test_malformed_plist_is_static_failure_without_raw_xml(self):
        path = self.ipa()
        with zipfile.ZipFile(path) as old:
            entries = {item.filename: old.read(item) for item in old.infolist()}
        entries["Payload/ScreenBridge.app/Info.plist"] = b'<?xml version="1.0"?><plist><dict><key>private-source</key>'
        with zipfile.ZipFile(path, "w") as archive:
            for name, data in entries.items():
                archive.writestr(name, data)
        self.assertFailure("ipa_plist_invalid", lambda: inspect.inspect_ipa(path, CONTRACT))

    def test_cli_failure_reports_only_static_reason(self):
        output = io.StringIO()
        with patch.object(inspect, "source_contract", return_value=CONTRACT), contextlib.redirect_stdout(output):
            result = inspect.main(["--ipa", str(self.directory / "private-user-secret.ipa")])
        report = json.loads(output.getvalue())
        self.assertEqual(result, 1)
        self.assertFalse(report["artifacts_valid"])
        self.assertNotIn("private", output.getvalue())
        self.assertNotIn(str(self.directory), output.getvalue())

    def test_cli_missing_android_tools_is_explicit_failure(self):
        output = io.StringIO()
        with patch.object(inspect, "source_contract", return_value=CONTRACT), contextlib.redirect_stdout(output):
            result = inspect.main(["--apk", "controller=" + str(self.apk), "--aapt2", str(self.directory / "missing")])
        report = json.loads(output.getvalue())
        self.assertEqual(result, 1)
        self.assertEqual(report["artifacts"][0]["reason"], "android_tool_missing")


if __name__ == "__main__":
    unittest.main()
