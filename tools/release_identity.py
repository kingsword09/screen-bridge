#!/usr/bin/env python3
"""Check ScreenBridge release identity declarations without reading signing secrets.

This is a source-configuration consistency check. It does not inspect release signatures,
certificate fingerprints, installer binaries, app-store records, or installed upgrade behavior.
"""

from __future__ import annotations

import argparse
import json
import plistlib
import re
import sys
from pathlib import Path
from typing import Any


EXPECTED_APP_ID = "io.github.kingsword09.screenbridge"
EXPECTED_AGENT_SUFFIX = ".agent"
EXPECTED_IOS_EXTENSION_ID = EXPECTED_APP_ID + ".broadcast"
EXPECTED_IOS_APP_GROUP = "group." + EXPECTED_APP_ID
EXPECTED_IOS_KEYCHAIN_GROUP = "$(AppIdentifierPrefix)" + EXPECTED_APP_ID + ".broadcast-shared"
EXPECTED_PRODUCT_NAME = "ScreenBridge"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _capture(pattern: str, text: str, label: str) -> str:
    match = re.search(pattern, text, re.MULTILINE)
    if not match:
        raise ValueError(f"无法读取配置字段：{label}")
    return match.group(1).strip()


def _target_block(text: str, target: str) -> str:
    match = re.search(rf"(?m)^  {re.escape(target)}:\s*$", text)
    if not match:
        raise ValueError(f"缺少 iOS target：{target}")
    tail = text[match.end() :]
    end = re.search(r"(?m)^  [A-Za-z][A-Za-z0-9_-]*:\s*$|^schemes:\s*$", tail)
    return tail[: end.start()] if end else tail


def _target_setting(text: str, key: str) -> str:
    """Read an explicit base build setting; unsupported/missing declarations fail closed."""
    match = re.search(rf"(?m)^        {re.escape(key)}:\s*([^\n#]+)", text)
    return match.group(1).strip().strip("\"'") if match else ""


def _target_dependency(text: str, kind: str, name: str) -> dict[str, str]:
    """Read one XcodeGen dependency item without treating adjacent items as attributes."""
    matches = list(re.finditer(r"(?m)^      - ([A-Za-z_]+):\s*([^\n]+)$", text))
    for index, match in enumerate(matches):
        if match.group(1) != kind or match.group(2).strip().strip("\"'") != name:
            continue
        end = matches[index + 1].start() if index + 1 < len(matches) else len(text)
        item = text[match.end() : end]
        return {
            key: value.strip().strip("\"'").lower()
            for key, value in re.findall(r"(?m)^        ([A-Za-z_]+):\s*([^\n#]+)$", item)
        } | {"declared": "true"}
    return {}


def _ffi_link_is_configured(target: str) -> bool:
    dependency = _target_dependency(target, "framework", "Frameworks/ScreenBridgeMobileFFI.xcframework")
    return (
        dependency.get("declared") == "true"
        and dependency.get("embed") == "false"
        and dependency.get("link", "true") == "true"
        and bool(re.search(r'^          - ["\']\$\(PROJECT_DIR\)/Frameworks["\']\s*$', target, re.MULTILINE))
        and bool(re.search(r'^          - ["\']-lresolv["\']\s*$', target, re.MULTILINE))
    )


def _load_plist(path: Path) -> dict[str, Any]:
    value = plistlib.loads(path.read_bytes())
    if not isinstance(value, dict):
        raise ValueError("plist 根对象无效")
    return value


def _load_contract(root: Path) -> dict[str, Any]:
    android_gradle = _read(root / "mobile/android/app/build.gradle.kts")
    android_version = _read(root / "mobile/android/version.properties")
    android_packaging = _read(root / "tools/package-android.sh")
    namespace = _capture(r'^\s*namespace\s*=\s*"([^"]+)"', android_gradle, "Android namespace")
    app_ids = re.findall(r'^\s*applicationId\s*=\s*"([^"]+)"', android_gradle, re.MULTILINE)
    if len(app_ids) != 2:
        raise ValueError("Android controller/default applicationId 声明数量不符")
    agent_suffix = _capture(r'^\s*applicationIdSuffix\s*=\s*"([^"]+)"', android_gradle, "Android agent applicationIdSuffix")
    android_app_version = _capture(r"^versionName\s*=\s*([^\s#]+)", android_version, "Android versionName")
    android_release_signer = _capture(r"^RELEASE_CERT_SHA256=([0-9a-f]{64})$", android_packaging, "Android release signer fingerprint")

    mac_plist = plistlib.loads((root / "client/macos/Info.plist").read_bytes())
    if not isinstance(mac_plist, dict):
        raise ValueError("macOS Info.plist 根对象无效")
    mac_bundle_id = mac_plist.get("CFBundleIdentifier")
    desktop_version = _capture(r'^version\s*=\s*"([^"]+)"', _read(root / "client/Cargo.toml"), "desktop Cargo version")
    mac_package_script = _read(root / "tools/package-mac-pkg.sh")
    mac_app_package_script = _read(root / "tools/package-mac.sh")
    mac_pkg_derives_from_app_id = bool(
        re.search(r"id=\$\(/usr/libexec/PlistBuddy[^\n]*CFBundleIdentifier", mac_package_script)
        and re.search(r"--identifier \$id\.pkg", mac_package_script)
        and re.search(r"--install-location /Applications", mac_package_script)
    )
    mac_package_signing_is_operator_supplied = "SCREENBRIDGE_PKG_SIGN_ID" in mac_package_script
    mac_version_comes_from_cargo = "client/Cargo.toml" in mac_app_package_script and "@VERSION@" in _read(root / "client/macos/Info.plist")

    windows_nsis = _read(root / "installer/screenbridge.nsi")
    windows_service = _read(root / "client/src/host/service.rs")
    windows_package_script = _read(root / "tools/package-windows.ps1")
    windows_workflow = _read(root / ".github/workflows/build.yml")
    mac_workflow_inspects_actual_artifacts = (
        "tools/inspect_desktop_artifacts.py" in windows_workflow
        and "--mac-app dist/ScreenBridge.app" in windows_workflow
        and "--mac-pkg screenbridge-macos-arm64.pkg" in windows_workflow
    )
    windows_workflow_inspects_actual_artifacts = (
        "tools/inspect-windows-artifacts.ps1" in windows_workflow.replace("\\", "/")
        and "tools/inspect_desktop_artifacts.py" in windows_workflow
        and "--windows-metadata" in windows_workflow
    )
    windows = {
        "product_name": _capture(r'^Name\s+"([^"]+)"', windows_nsis, "Windows installer Name"),
        "install_dir": _capture(r'^InstallDir\s+"\$PROGRAMFILES64\\([^\"]+)"', windows_nsis, "Windows install directory"),
        "registry_key": _capture(r'^!define REGKEY\s+"([^"]+)"', windows_nsis, "Windows settings registry key"),
        "uninstall_key": _capture(r'^!define UNKEY\s+"([^"]+)"', windows_nsis, "Windows uninstall registry key"),
        "installer_service_query": bool(re.search(r'sc\.exe query ScreenBridge', windows_nsis)),
        "service_name": _capture(r'pub const NAME: PCWSTR = w!\("([^"]+)"\)', windows_service, "Windows service name"),
        "service_display_name": _capture(r'const DISPLAY_NAME: PCWSTR = w!\("([^"]+)"\)', windows_service, "Windows service display name"),
        "service_install_path": bool(re.search(r'base\.join\("ScreenBridge"\)\.join\("screenbridge\.exe"\)', windows_service)),
        "version_is_shared_from_cargo": "client\\Cargo.toml" in windows_package_script and '"/DVERSION=$version"' in windows_package_script,
        "installer_version_resource_uses_version": bool(re.search(r'^VIProductVersion\s+"\$\{VERSION\}\.0"', windows_nsis, re.MULTILINE)),
        "workflow_checks_desktop_tag_version": "tools/package-windows.ps1" in windows_workflow and 'refs/tags/v' in windows_workflow,
        "workflow_inspects_built_exe_and_setup": windows_workflow_inspects_actual_artifacts,
    }

    ios_project = _read(root / "mobile/ios/project.yml")
    ios_app_block = _target_block(ios_project, "ScreenBridgeIOS")
    ios_extension_block = _target_block(ios_project, "ScreenBridgeBroadcast")
    ios_package_script = _read(root / "tools/package-ios-ipa.sh")
    ios_release_notes = _read(root / "tools/release-notes.sh")
    ios_workflow = _read(root / ".github/workflows/ios.yml")
    android_workflow = _read(root / ".github/workflows/android.yml")
    ios_app_plist = _load_plist(root / "mobile/ios/Info.plist")
    ios_extension_plist = _load_plist(root / "mobile/ios/Broadcast/Info.plist")
    ios_app_entitlements = _load_plist(root / "mobile/ios/ScreenBridge.entitlements")
    ios_extension_entitlements = _load_plist(root / "mobile/ios/Broadcast/ScreenBridgeBroadcast.entitlements")
    extension_config = ios_extension_plist.get("NSExtension", {})
    if not isinstance(extension_config, dict):
        extension_config = {}
    embedded_extension = _target_dependency(ios_app_block, "target", "ScreenBridgeBroadcast")

    return {
        "android": {
            "namespace": namespace,
            "default_application_id": app_ids[0],
            "controller_application_id": app_ids[1],
            "agent_application_id": app_ids[1] + agent_suffix,
            "version": android_app_version,
            "release_signer_sha256": android_release_signer,
            "version_code_monotonic_formula": "appVersion.first * 10000 + appVersion.second * 100 + appVersion.third" in android_gradle,
            "release_tag_matches_version_source": "android-v$version" in android_workflow and "mobile/android/version.properties" in android_workflow,
            # Never load keystore.properties or environment values; their contents are secrets.
            "release_signer_fingerprint": "not_inspected",
        },
        "macos": {
            "bundle_id": mac_bundle_id,
            "plist_version_is_package_placeholder": mac_plist.get("CFBundleShortVersionString") == "@VERSION@",
            "pkg_identity_derives_from_bundle_id": mac_pkg_derives_from_app_id,
            "pkg_install_location_is_applications": bool(re.search(r"--install-location /Applications", mac_package_script)),
            "pkg_signing_is_operator_supplied": mac_package_signing_is_operator_supplied,
            "version_source_matches_desktop": mac_version_comes_from_cargo,
            "desktop_version": desktop_version,
            "workflow_inspects_built_app_and_pkg": mac_workflow_inspects_actual_artifacts,
        },
        "windows": windows,
        "ios": {
            "app_bundle_id": _capture(r'^\s*PRODUCT_BUNDLE_IDENTIFIER:\s*(\S+)', ios_app_block, "iOS app bundle identifier"),
            "extension_bundle_id": _capture(r'^\s*PRODUCT_BUNDLE_IDENTIFIER:\s*(\S+)', ios_extension_block, "iOS extension bundle identifier"),
            "app_plist_uses_product_bundle_id": ios_app_plist.get("CFBundleIdentifier") == "$(PRODUCT_BUNDLE_IDENTIFIER)",
            "extension_plist_uses_product_bundle_id": ios_extension_plist.get("CFBundleIdentifier") == "$(PRODUCT_BUNDLE_IDENTIFIER)",
            "version": _capture(r'^\s*MARKETING_VERSION:\s*["\']?([^"\'\s]+)', ios_app_block, "iOS marketing version"),
            "code_signing_allowed_no": bool(re.search(r"CODE_SIGNING_ALLOWED=NO", ios_package_script)),
            "package_filename_declares_unsigned": bool(re.search(r"screenbridge-ios-\$version-unsigned\.ipa", ios_package_script)),
            "release_notes_explain_user_signing": bool(re.search(r"unsigned|未签名|自己签名", ios_release_notes, re.IGNORECASE)),
            "release_tag_matches_version_source": "ios-v$version" in ios_workflow and "mobile/ios/project.yml" in ios_workflow,
            "build_number_formula_matches_semver": "BASH_REMATCH[1] * 10000" in ios_package_script and "CURRENT_PROJECT_VERSION=\"$build\"" in ios_package_script,
            "app_entitlements_path": _target_setting(ios_app_block, "CODE_SIGN_ENTITLEMENTS"),
            "extension_entitlements_path": _target_setting(ios_extension_block, "CODE_SIGN_ENTITLEMENTS"),
            "app_application_groups": ios_app_entitlements.get("com.apple.security.application-groups"),
            "extension_application_groups": ios_extension_entitlements.get("com.apple.security.application-groups"),
            "app_keychain_access_groups": ios_app_entitlements.get("keychain-access-groups"),
            "extension_keychain_access_groups": ios_extension_entitlements.get("keychain-access-groups"),
            "app_info_app_group": ios_app_plist.get("ScreenBridgeAppGroup"),
            "extension_info_app_group": ios_extension_plist.get("ScreenBridgeAppGroup"),
            "app_info_keychain_group": ios_app_plist.get("ScreenBridgeKeychainAccessGroup"),
            "extension_info_keychain_group": ios_extension_plist.get("ScreenBridgeKeychainAccessGroup"),
            "broadcast_extension_point": extension_config.get("NSExtensionPointIdentifier"),
            "broadcast_process_mode": extension_config.get("RPBroadcastProcessMode"),
            "broadcast_principal_class": extension_config.get("NSExtensionPrincipalClass"),
            "extension_api_only": _target_setting(ios_extension_block, "APPLICATION_EXTENSION_API_ONLY").upper() == "YES",
            "app_embeds_broadcast_extension": embedded_extension.get("embed") == "true" and embedded_extension.get("link") == "false",
            "app_links_mobile_ffi": _ffi_link_is_configured(ios_app_block),
            "extension_links_mobile_ffi": _ffi_link_is_configured(ios_extension_block),
            "app_links_security": _target_dependency(ios_app_block, "sdk", "Security.framework").get("declared") == "true",
            "extension_links_security": _target_dependency(ios_extension_block, "sdk", "Security.framework").get("declared") == "true",
            "extension_links_media_frameworks": all(
                _target_dependency(ios_extension_block, "sdk", name).get("declared") == "true"
                for name in ("ReplayKit.framework", "VideoToolbox.framework", "CoreImage.framework", "CoreMedia.framework", "CoreVideo.framework")
            ),
        },
    }


def validate_contract(contract: dict[str, Any]) -> list[dict[str, str]]:
    checks: list[dict[str, str]] = []

    def add(platform: str, field: str, okay: bool, reason: str) -> None:
        checks.append({
            "platform": platform,
            "check": field,
            "status": "pass" if okay else "fail",
            "reason": reason,
        })

    android = contract.get("android", {})
    add("android", "namespace_matches_stable_application_id", android.get("namespace") == EXPECTED_APP_ID and android.get("default_application_id") == EXPECTED_APP_ID, "controller/default package identity must remain stable")
    add("android", "controller_application_id_preserved", android.get("controller_application_id") == EXPECTED_APP_ID, "controller updates require the established applicationId")
    add("android", "agent_identity_is_distinct_flavor", android.get("agent_application_id") == EXPECTED_APP_ID + EXPECTED_AGENT_SUFFIX, "agent must remain separately installable")
    add("android", "version_is_semver", bool(re.fullmatch(r"\d+\.\d+\.\d+", str(android.get("version", "")))), "Android versionName must be major.minor.patch")
    add("android", "version_code_is_monotonic", android.get("version_code_monotonic_formula") is True, "Android versionCode must follow the increasing version formula")
    add("android", "tag_matches_app_version_source", android.get("release_tag_matches_version_source") is True, "android-v release tag must match version.properties")
    release_signer = android.get("release_signer_sha256")
    add("android", "established_release_signer_is_pinned", isinstance(release_signer, str) and bool(re.fullmatch(r"[0-9a-f]{64}", release_signer)), "Android release packaging must pin the established signer certificate fingerprint")

    macos = contract.get("macos", {})
    add("macos", "bundle_id_matches_established_identity", macos.get("bundle_id") == EXPECTED_APP_ID, "macOS bundle identifier must match the established product identity")
    add("macos", "package_derives_identity_from_app_bundle", macos.get("pkg_identity_derives_from_bundle_id") is True, "pkg identifier must derive from the packaged app bundle identifier")
    add("macos", "package_installs_to_applications", macos.get("pkg_install_location_is_applications") is True, "macOS installer target must remain /Applications")
    add("macos", "version_metadata_is_injected", macos.get("plist_version_is_package_placeholder") is True, "package step must inject the release version")
    add("macos", "bundle_version_comes_from_desktop_version", macos.get("version_source_matches_desktop") is True, "macOS package version must derive from client/Cargo.toml")
    add("macos", "workflow_inspects_built_app_and_pkg", macos.get("workflow_inspects_built_app_and_pkg") is True, "macOS CI must inspect the built app bundle and installer package metadata")

    windows = contract.get("windows", {})
    add("windows", "installer_product_name", windows.get("product_name") == EXPECTED_PRODUCT_NAME, "installer product identity must remain ScreenBridge")
    add("windows", "fixed_install_directory", windows.get("install_dir") == EXPECTED_PRODUCT_NAME, "service upgrade path expects Program Files\\ScreenBridge")
    add("windows", "settings_registry_identity", windows.get("registry_key") == "Software\\ScreenBridge", "settings migration uses this registry identity")
    add("windows", "uninstall_registry_identity", windows.get("uninstall_key") == "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\ScreenBridge", "uninstall identity must remain stable")
    add("windows", "installer_and_service_names_match", windows.get("installer_service_query") is True and windows.get("service_name") == EXPECTED_PRODUCT_NAME, "installer service operations and SCM service name must match")
    add("windows", "service_display_and_binary_path", windows.get("service_display_name") == "ScreenBridge 被控服务" and windows.get("service_install_path") is True, "service display name and installed binary path must stay aligned")
    add("windows", "installer_version_uses_desktop_version", windows.get("version_is_shared_from_cargo") is True and windows.get("installer_version_resource_uses_version") is True and windows.get("workflow_checks_desktop_tag_version") is True, "Windows executable and installer versions must derive from the desktop version and release tag")
    add("windows", "workflow_inspects_built_exe_and_setup", windows.get("workflow_inspects_built_exe_and_setup") is True, "Windows CI must inspect the built EXE and setup PE/version/signature metadata")

    ios = contract.get("ios", {})
    add("ios", "app_bundle_id_matches_established_identity", ios.get("app_bundle_id") == EXPECTED_APP_ID, "iOS app bundle identifier must match the established product identity")
    add("ios", "broadcast_extension_identity_is_stable", ios.get("extension_bundle_id") == EXPECTED_IOS_EXTENSION_ID, "ReplayKit extension bundle identifier must remain stable")
    add("ios", "plists_resolve_product_bundle_id", ios.get("app_plist_uses_product_bundle_id") is True and ios.get("extension_plist_uses_product_bundle_id") is True, "app and extension plists must use build-resolved product bundle identifiers")
    add("ios", "unsigned_ipa_policy_is_explicit", ios.get("code_signing_allowed_no") is True and ios.get("package_filename_declares_unsigned") is True and ios.get("release_notes_explain_user_signing") is True, "iOS archive must stay unsigned and release notes must explain user signing")
    add("ios", "version_is_semver", bool(re.fullmatch(r"\d+\.\d+\.\d+", str(ios.get("version", "")))), "iOS MARKETING_VERSION must be major.minor.patch")
    add("ios", "release_version_and_build_are_checked", ios.get("release_tag_matches_version_source") is True and ios.get("build_number_formula_matches_semver") is True, "ios-v release tag and CFBundleVersion must derive from the declared project version")
    add("ios", "broadcast_entitlements_are_bound_to_targets", ios.get("app_entitlements_path") == "ScreenBridge.entitlements" and ios.get("extension_entitlements_path") == "Broadcast/ScreenBridgeBroadcast.entitlements", "app and broadcast targets must use their declared entitlement files")
    add("ios", "shared_app_group_entitlements_match", ios.get("app_application_groups") == [EXPECTED_IOS_APP_GROUP] and ios.get("extension_application_groups") == [EXPECTED_IOS_APP_GROUP], "app and broadcast extension must declare the same product App Group")
    add("ios", "shared_keychain_entitlements_match", ios.get("app_keychain_access_groups") == [EXPECTED_IOS_KEYCHAIN_GROUP] and ios.get("extension_keychain_access_groups") == [EXPECTED_IOS_KEYCHAIN_GROUP], "app and broadcast extension must declare the same build-prefixed shared Keychain group")
    add("ios", "app_group_plists_match_entitlements", ios.get("app_info_app_group") == EXPECTED_IOS_APP_GROUP and ios.get("extension_info_app_group") == EXPECTED_IOS_APP_GROUP, "both Info.plist App Group values must match the shared entitlement")
    add("ios", "keychain_group_plists_match_entitlements", ios.get("app_info_keychain_group") == EXPECTED_IOS_KEYCHAIN_GROUP and ios.get("extension_info_keychain_group") == EXPECTED_IOS_KEYCHAIN_GROUP, "both Info.plist Keychain group values must match the shared entitlement")
    add("ios", "broadcast_upload_process_mode_is_sample_buffer", ios.get("broadcast_extension_point") == "com.apple.broadcast-services-upload" and ios.get("broadcast_process_mode") == "RPBroadcastProcessModeSampleBuffer" and ios.get("broadcast_principal_class") == "$(PRODUCT_MODULE_NAME).BroadcastUploadHandler", "ReplayKit upload extension must directly declare its sample-buffer process mode and handler")
    add("ios", "broadcast_extension_is_embedded_safely", ios.get("extension_api_only") is True and ios.get("app_embeds_broadcast_extension") is True, "app must embed the extension without linking it and extension API-only mode must stay enabled")
    add("ios", "shared_host_ffi_link_configuration", ios.get("app_links_mobile_ffi") is True and ios.get("extension_links_mobile_ffi") is True and ios.get("app_links_security") is True and ios.get("extension_links_security") is True, "both targets must link MobileFFI and Security with the configured framework search path and resolver library")
    add("ios", "broadcast_media_frameworks_are_linked", ios.get("extension_links_media_frameworks") is True, "broadcast sample-buffer pipeline must link ReplayKit, VideoToolbox, CoreImage, CoreMedia and CoreVideo")
    return checks


def inspect_repository(root: Path) -> dict[str, Any]:
    contract = _load_contract(root)
    checks = validate_contract(contract)
    return {
        "configuration_valid": all(item["status"] == "pass" for item in checks),
        "scope": "source_configuration_only",
        "release_signature_fingerprints": "not_checked",
        "installer_and_ipa_artifacts": "not_checked",
        "installed_upgrade_behavior": "not_checked",
        "ios_provisioned_app_groups_and_signed_entitlements": "not_checked",
        "checks": checks,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="检查 ScreenBridge 各平台身份配置，不读取或输出签名密钥。")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--pretty", action="store_true")
    args = parser.parse_args()
    try:
        result = inspect_repository(args.root)
    except (OSError, ValueError, plistlib.InvalidFileException):
        print(json.dumps({"configuration_valid": False, "scope": "source_configuration_only", "error": "required_metadata_unreadable"}, ensure_ascii=False))
        return 2
    print(json.dumps(result, ensure_ascii=False, indent=2 if args.pretty else None))
    return 0 if result["configuration_valid"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
