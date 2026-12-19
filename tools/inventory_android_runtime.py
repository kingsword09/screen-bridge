#!/usr/bin/env python3
"""Capture Android release runtime artifacts resolved by Gradle, with bounded disclosure."""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Any, Callable


ROOT = Path(__file__).resolve().parents[1]
ANDROID = ROOT / "mobile" / "android"
CONFIGURATIONS = (
    "controllerReleaseRuntimeClasspath",
    "agentReleaseRuntimeClasspath",
)
MARKER = "SCREENBRIDGE_GRADLE_ARTIFACT_INVENTORY="
COORDINATE = re.compile(r"^[A-Za-z0-9_.-]+:[A-Za-z0-9_.-]+:[A-Za-z0-9][A-Za-z0-9_.+-]*$")
SHA256 = re.compile(r"^[0-9a-f]{64}$")
SAFE_VERSION = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_.+-]{0,127}$")
PUBLIC_POM_REPOSITORIES = (
    "https://dl.google.com/dl/android/maven2",
    "https://repo1.maven.org/maven2",
)


class _NoCrossHostRedirect(urllib.request.HTTPRedirectHandler):
    """Do not let public Maven metadata lookups follow redirects to arbitrary hosts."""

    def redirect_request(self, request: Any, response: Any, code: int, message: str, headers: Any, new_url: str) -> None:
        return None


INIT_SCRIPT = r'''import groovy.json.JsonOutput
import java.security.MessageDigest

allprojects { p ->
  p.afterEvaluate {
    if (p.path == ':app') {
      p.tasks.register('screenbridgeResolvedRuntimeInventory') {
        doLast {
          def rows = []
          ['controllerReleaseRuntimeClasspath', 'agentReleaseRuntimeClasspath'].each { configurationName ->
            def configuration = p.configurations.getByName(configurationName)
            configuration.resolvedConfiguration.resolvedArtifacts.each { artifact ->
              def id = artifact.moduleVersion.id
              def file = artifact.file
              def digest = MessageDigest.getInstance('SHA-256')
              file.withInputStream { stream ->
                byte[] buffer = new byte[1024 * 1024]
                int read
                while ((read = stream.read(buffer)) != -1) digest.update(buffer, 0, read)
              }
              rows << [configuration: configurationName, group: id.group, name: id.name,
                version: id.version, artifact: file.name, bytes: file.length(),
                sha256: digest.digest().encodeHex().toString()]
            }
          }
          rows.sort { a, b ->
            (a.configuration <=> b.configuration) ?: (a.group <=> b.group) ?: (a.name <=> b.name) ?: (a.version <=> b.version) ?: (a.artifact <=> b.artifact)
          }
          println('SCREENBRIDGE_GRADLE_ARTIFACT_INVENTORY=' + JsonOutput.toJson([
            gradleVersion: gradle.gradleVersion,
            configurations: ['controllerReleaseRuntimeClasspath', 'agentReleaseRuntimeClasspath'],
            artifactCount: rows.size(), artifacts: rows]))
        }
      }
    }
  }
}'''


class InventoryError(Exception):
    pass


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def parse_gradle_marker(stdout: str) -> dict[str, Any]:
    matches = [line[len(MARKER) :] for line in stdout.splitlines() if line.startswith(MARKER)]
    if len(matches) != 1:
        raise InventoryError("Gradle did not return exactly one inventory result")
    try:
        result = json.loads(matches[0])
    except json.JSONDecodeError as error:
        raise InventoryError("Gradle inventory result was invalid JSON") from error
    if (
        not isinstance(result, dict)
        or result.get("configurations") != list(CONFIGURATIONS)
        or not isinstance(result.get("gradleVersion"), str)
        or not SAFE_VERSION.fullmatch(result["gradleVersion"])
    ):
        raise InventoryError("Gradle inventory configurations did not match the release variants")
    rows = result.get("artifacts")
    if not isinstance(rows, list) or result.get("artifactCount") != len(rows):
        raise InventoryError("Gradle inventory artifact count was invalid")
    for row in rows:
        if not isinstance(row, dict) or set(row) != {
            "configuration", "group", "name", "version", "artifact", "bytes", "sha256"
        }:
            raise InventoryError("Gradle inventory artifact fields were invalid")
        coordinate = f"{row['group']}:{row['name']}:{row['version']}"
        if not COORDINATE.fullmatch(coordinate):
            raise InventoryError("Gradle inventory contained an invalid component identity")
        if row["configuration"] not in CONFIGURATIONS:
            raise InventoryError("Gradle inventory contained an unexpected configuration")
        if not isinstance(row["artifact"], str) or Path(row["artifact"]).name != row["artifact"]:
            raise InventoryError("Gradle inventory artifact name was invalid")
        if type(row["bytes"]) is not int or row["bytes"] <= 0:
            raise InventoryError("Gradle inventory artifact size was invalid")
        if not isinstance(row["sha256"], str) or not SHA256.fullmatch(row["sha256"]):
            raise InventoryError("Gradle inventory artifact digest was invalid")
    return result


def _license_values(pom: bytes) -> tuple[list[dict[str, str]], str]:
    try:
        root = ET.fromstring(pom)
    except ET.ParseError:
        return [], "pom_parse_failed"
    namespace = "{http://maven.apache.org/POM/4.0.0}"
    licenses: list[dict[str, str]] = []
    for item in root.findall(f"./{namespace}licenses/{namespace}license"):
        name = (item.findtext(f"{namespace}name") or "").strip()
        url = (item.findtext(f"{namespace}url") or "").strip()
        if len(name) > 512 or len(url) > 2048 or any(ord(char) < 32 for char in name + url):
            return [], "pom_metadata_rejected"
        record: dict[str, str] = {}
        if name:
            record["name"] = name
        if url:
            record["url"] = url
        if record:
            licenses.append(record)
    return licenses, "declared" if licenses else "no_license_declared"


def _pom_parent_coordinate(pom: bytes) -> tuple[str, str, str] | None:
    try:
        root = ET.fromstring(pom)
    except ET.ParseError:
        return None
    namespace = "{http://maven.apache.org/POM/4.0.0}"
    parent = root.find(f"./{namespace}parent")
    if parent is None:
        return None
    group = (parent.findtext(f"{namespace}groupId") or root.findtext(f"{namespace}groupId") or "").strip()
    name = (parent.findtext(f"{namespace}artifactId") or "").strip()
    version = (parent.findtext(f"{namespace}version") or "").strip()
    coordinate = f"{group}:{name}:{version}"
    parts = coordinate.split(":")
    if len(parts) != 3 or not COORDINATE.fullmatch(coordinate) or any(part in (".", "..") for part in parts):
        return None
    return group, name, version


def _fetch_public_pom(url: str) -> tuple[bytes | None, str | None]:
    request = urllib.request.Request(url, headers={"User-Agent": "ScreenBridgeDependencyInventory/1"})
    try:
        opener = urllib.request.build_opener(_NoCrossHostRedirect())
        with opener.open(request, timeout=8) as response:
            final = response.geturl()
            parsed_final = urllib.parse.urlparse(final)
            allowed_hosts = {urllib.parse.urlparse(repository).hostname for repository in PUBLIC_POM_REPOSITORIES}
            if parsed_final.scheme != "https" or parsed_final.hostname not in allowed_hosts:
                return None, None
            if len(response.headers.get("Content-Length", "")) > 12:
                return None, None
            length = response.headers.get("Content-Length")
            if length and int(length) > 2 * 1024 * 1024:
                return None, None
            content = response.read(2 * 1024 * 1024 + 1)
            if len(content) > 2 * 1024 * 1024:
                return None, None
            return content, parsed_final.hostname
    except (OSError, ValueError, urllib.error.URLError):
        return None, None


def license_metadata(
    group: str,
    name: str,
    version: str,
    gradle_cache: Path,
    fetcher: Callable[[str], tuple[bytes | None, str | None] | bytes | None] = _fetch_public_pom,
    allow_network: bool = True,
) -> dict[str, Any]:
    cache_root = gradle_cache.resolve()

    def load_pom(coordinate: tuple[str, str, str]) -> tuple[bytes | None, str | None, str | None]:
        current_group, current_name, current_version = coordinate
        base = gradle_cache / current_group / current_name / current_version
        if not base.resolve().is_relative_to(cache_root):
            return None, None, None
        cached = sorted(base.rglob("*.pom")) if base.is_dir() and not base.is_symlink() else []
        for path in cached:
            try:
                if path.is_symlink() or not path.is_file() or path.stat().st_size > 2 * 1024 * 1024:
                    continue
                return path.read_bytes(), "local_gradle_metadata_cache", None
            except OSError:
                continue
        if not allow_network:
            return None, None, None
        group_path = "/".join(current_group.split("."))
        file_name = f"{current_name}-{current_version}.pom"
        for repository in PUBLIC_POM_REPOSITORIES:
            url = f"{repository}/{group_path}/{current_name}/{current_version}/{file_name}"
            fetched = fetcher(url)
            if isinstance(fetched, tuple):
                pom_bytes, metadata_repository = fetched
            else:
                pom_bytes = fetched
                metadata_repository = urllib.parse.urlparse(url).hostname if fetched is not None else None
            if pom_bytes is not None and len(pom_bytes) <= 2 * 1024 * 1024:
                return pom_bytes, "public_pom_lookup", metadata_repository
        return None, None, None

    root_coordinate = (group, name, version)
    if not COORDINATE.fullmatch(":".join(root_coordinate)) or any(part in (".", "..") for part in root_coordinate):
        return {"status": "pom_metadata_unavailable", "licenses": []}
    coordinate = root_coordinate
    visited: set[tuple[str, str, str]] = set()
    root_pom_sha: str | None = None
    root_metadata_source: str | None = None
    root_metadata_repository: str | None = None
    for depth in range(4):
        if coordinate in visited:
            return {
                "status": "no_license_declared",
                "licenses": [],
                "license_origin": "unresolved_parent_cycle",
                **({"pom_sha256": root_pom_sha} if root_pom_sha else {}),
            }
        visited.add(coordinate)
        pom_bytes, metadata_source, metadata_repository = load_pom(coordinate)
        if pom_bytes is None:
            if depth == 0:
                return {"status": "pom_metadata_unavailable", "licenses": []}
            return {
                "status": "no_license_declared",
                "licenses": [],
                "pom_sha256": root_pom_sha,
                "metadata_source": root_metadata_source,
                "license_origin": "parent_pom_unavailable",
                "parent_coordinate": ":".join(coordinate),
                "parent_metadata_source": None,
            }
        pom_sha = sha256_bytes(pom_bytes)
        if depth == 0:
            root_pom_sha = pom_sha
            root_metadata_source = metadata_source
            root_metadata_repository = metadata_repository
        licenses, status = _license_values(pom_bytes)
        if status == "declared":
            result = {
                "status": "declared",
                "licenses": licenses,
                "pom_sha256": root_pom_sha,
                "metadata_source": root_metadata_source,
                "license_origin": "component_pom" if depth == 0 else "parent_pom",
            }
            if root_metadata_repository is not None:
                result["metadata_repository"] = root_metadata_repository
            if depth > 0:
                result["license_parent"] = {
                    "coordinate": ":".join(coordinate),
                    "pom_sha256": pom_sha,
                    "metadata_source": metadata_source,
                    "inheritance_depth": depth,
                }
                if metadata_repository is not None:
                    result["license_parent"]["metadata_repository"] = metadata_repository
            return result
        if status != "no_license_declared":
            return {
                "status": status,
                "licenses": [],
                "pom_sha256": root_pom_sha,
                "metadata_source": root_metadata_source,
            }
        parent_coordinate = _pom_parent_coordinate(pom_bytes)
        if parent_coordinate is None:
            result = {
                "status": "no_license_declared",
                "licenses": [],
                "pom_sha256": root_pom_sha,
                "metadata_source": root_metadata_source,
                "license_origin": "not_declared_in_component_or_resolved_parent",
            }
            if root_metadata_repository is not None:
                result["metadata_repository"] = root_metadata_repository
            return result
        coordinate = parent_coordinate
    return {
        "status": "no_license_declared",
        "licenses": [],
        "pom_sha256": root_pom_sha,
        "metadata_source": root_metadata_source,
        "license_origin": "parent_chain_depth_limit",
        "parent_coordinate": ":".join(coordinate),
    }


def _gradle_environment() -> dict[str, str]:
    allowed = {
        "PATH",
        "HOME",
        "JAVA_HOME",
        "GRADLE_USER_HOME",
        "ANDROID_HOME",
        "ANDROID_SDK_ROOT",
        "TMPDIR",
        "LANG",
        "LC_ALL",
        "USER",
        "LOGNAME",
    }
    return {
        key: value
        for key, value in os.environ.items()
        if key in allowed
    }


def _git_facts() -> tuple[str, int]:
    head = subprocess.run(
        ["git", "rev-parse", "--short", "HEAD"], cwd=ROOT, capture_output=True, text=True, check=True
    ).stdout.strip()
    status = subprocess.run(
        ["git", "status", "--porcelain"], cwd=ROOT, capture_output=True, text=True, check=True
    ).stdout
    return head, len(status.splitlines())


def unique_artifacts(rows: list[dict[str, Any]]) -> list[dict[str, Any]]:
    unique: dict[tuple[str, str, str, str, str, str], dict[str, Any]] = {}
    for row in rows:
        key = (
            row["configuration"], row["group"], row["name"], row["version"], row["artifact"], row["sha256"]
        )
        unique[key] = row
    return [unique[key] for key in sorted(unique)]


def _input_hashes() -> dict[str, str]:
    candidates = (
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
    result: dict[str, str] = {}
    for relative in candidates:
        path = ROOT / relative
        if path.is_file():
            result[relative] = sha256_bytes(path.read_bytes())
    return result


def create_inventory(output: Path, allow_network_license_metadata: bool = True) -> dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix="screenbridge-gradle-inventory-") as temporary:
        init_script = Path(temporary) / "inventory.init.gradle"
        init_script.write_text(INIT_SCRIPT, encoding="utf-8")
        command = [
            "./gradlew",
            "-I",
            str(init_script),
            ":app:screenbridgeResolvedRuntimeInventory",
            "--offline",
            "--dependency-verification=strict",
            "--console=plain",
        ]
        run = subprocess.run(
            command,
            cwd=ANDROID,
            env=_gradle_environment(),
            capture_output=True,
            text=True,
            check=False,
        )
    if run.returncode != 0:
        raise InventoryError("offline Gradle runtime dependency resolution failed; raw Gradle output was suppressed")
    resolved = parse_gradle_marker(run.stdout)
    artifact_rows = unique_artifacts(resolved["artifacts"])
    home = Path(os.environ.get("GRADLE_USER_HOME", str(Path.home() / ".gradle")))
    module_cache = home / "caches" / "modules-2" / "files-2.1"
    components: dict[tuple[str, str, str], dict[str, Any]] = {}
    for row in resolved["artifacts"]:
        key = (row["group"], row["name"], row["version"])
        if key not in components:
            components[key] = {
                "group": key[0],
                "name": key[1],
                "version": key[2],
                "license_metadata": license_metadata(*key, module_cache, allow_network=allow_network_license_metadata),
            }
    head, dirty_count = _git_facts()
    gradle_lockfiles = [
        relative
        for relative in ("app/gradle.lockfile", "settings-gradle.lockfile")
        if (ANDROID / relative).is_file()
    ]
    report_scope = {
        "resolution": f"Gradle {resolved['gradleVersion']} offline resolved release runtime classpaths",
        "configurations": list(CONFIGURATIONS),
        "component_count": len(components),
        "gradle_resolved_artifact_entry_count": resolved["artifactCount"],
        "resolved_artifact_file_count": len(artifact_rows),
        "license_metadata_pending_count": 0,
        "gradle_dependency_lockfiles": gradle_lockfiles,
        "gradle_dependency_lockfiles_present": bool(gradle_lockfiles),
        "gradle_dependency_verification_metadata_present": (ANDROID / "gradle/verification-metadata.xml").is_file(),
        "limits": [
            "This is the Gradle release runtime artifact set; it is not proof of final APK binary composition.",
            "Gradle plugin/buildscript dependencies, Android SDK/framework, Rust static libraries, CI actions, and OS runtime components are excluded.",
            "Maven license declarations are raw publisher metadata, not normalized SPDX expressions or legal approval.",
            "Public POM lookup records license metadata but does not prove which repository supplied the resolved binary artifact.",
            "Artifact hashes identify the Gradle-cached AAR/JAR bytes used by this offline resolution.",
        ],
    }
    report = {
        "schema": "screenbridge.android-gradle-runtime-dependency-inventory",
        "schema_version": 1,
        "captured_at_utc": dt.datetime.now(dt.timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z"),
        "git_head": head,
        "dirty_worktree_path_count": dirty_count,
        "inventory_tool_sha256": sha256_bytes(Path(__file__).read_bytes()),
        "scope": report_scope,
        "resolution_inputs_sha256": _input_hashes(),
        "components": [components[key] for key in sorted(components)],
        "artifacts": artifact_rows,
    }
    report_scope["license_metadata_pending_count"] = sum(
        component["license_metadata"]["status"] != "declared"
        for component in report["components"]
    )
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    return report


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="脱敏采集 Android controller/agent release runtime Gradle AAR/JAR 哈希及 Maven license 元数据")
    parser.add_argument("--output", required=True, help="清单 JSON 输出路径")
    parser.add_argument("--offline-license-metadata", action="store_true", help="不从公开 Maven 仓库查询缺失 POM；缺项保持 pending")
    args = parser.parse_args(argv)
    try:
        report = create_inventory(Path(args.output).resolve(), not args.offline_license_metadata)
    except (InventoryError, OSError, subprocess.SubprocessError):
        print("Android runtime dependency inventory failed; raw paths, Gradle output, and environment values were suppressed.", file=sys.stderr)
        return 1
    pending = sum(
        component["license_metadata"]["status"] != "declared"
        for component in report["components"]
    )
    print(json.dumps({
        "inventory_written": True,
        "license_metadata_complete": pending == 0,
        "scope": report["scope"]["resolution"],
        "components": report["scope"]["component_count"],
        "artifacts": report["scope"]["resolved_artifact_file_count"],
        "license_metadata_pending": pending,
        "output": "written",
    }, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
