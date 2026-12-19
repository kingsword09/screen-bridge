#!/usr/bin/env python3
"""Create and verify secret-free ScreenBridge release artifact manifests.

The per-platform ``record`` command fingerprints a just-built package. The release job then
``assemble``s those records after downloading assets and verifies the files again before publishing.
The manifest deliberately contains no runner filesystem paths, environment values, certificates,
keystore data, or application payloads.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path
from typing import Any, Iterable


RECORD_SCHEMA = "screenbridge.release-artifact-record"
MANIFEST_SCHEMA = "screenbridge.release-artifact-manifest"
SCHEMA_VERSION = "1.0"
SIGNING_STATES = {"signed", "unsigned"}
FINGERPRINT_LENGTH = {"SHA1": 40, "SHA256": 64}


class ManifestError(ValueError):
    """A release-blocking manifest validation error with safe, non-secret text."""


def _version_from_tag(tag: str, prefix: str) -> str:
    if not prefix or not tag.startswith(prefix):
        raise ManifestError("release tag does not match platform prefix")
    version = tag[len(prefix) :]
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ManifestError("release tag version must be major.minor.patch")
    return version


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    try:
        with path.open("rb") as stream:
            for block in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(block)
    except OSError:
        raise ManifestError("artifact file is missing or unreadable") from None
    return digest.hexdigest()


def _safe_name(path: Path) -> str:
    name = path.name
    if not name or name in {".", ".."} or "/" in name or "\\" in name:
        raise ManifestError("artifact name is invalid")
    return name


def _validate_fingerprint(
    algorithm: str | None, value: str | None, signing_status: str, *, subject: str = "application"
) -> dict[str, str] | None:
    if value is None:
        if algorithm is not None:
            raise ManifestError("fingerprint algorithm is set without a fingerprint")
        if signing_status == "signed":
            raise ManifestError(f"signed {subject} is missing its identity fingerprint")
        return None
    if algorithm not in FINGERPRINT_LENGTH:
        raise ManifestError("identity fingerprint algorithm must be SHA1 or SHA256")
    if len(value) != FINGERPRINT_LENGTH[algorithm] or not re.fullmatch(r"[0-9a-fA-F]+", value):
        raise ManifestError("identity fingerprint format is invalid")
    return {"algorithm": algorithm, "value": value.lower()}


def make_record(
    artifact: Path,
    *,
    platform: str,
    variant: str,
    version: str,
    tag: str,
    tag_prefix: str,
    run_id: str,
    run_attempt: str,
    repository: str,
    artifact_signing_status: str,
    app_signing_status: str,
    identity_identifier: str,
    fingerprint_algorithm: str | None,
    fingerprint: str | None,
    artifact_fingerprint_algorithm: str | None = None,
    artifact_fingerprint: str | None = None,
) -> dict[str, Any]:
    if _version_from_tag(tag, tag_prefix) != version:
        raise ManifestError("release tag and package version do not match")
    if artifact_signing_status not in SIGNING_STATES or app_signing_status not in SIGNING_STATES:
        raise ManifestError("signing status must be signed or unsigned")
    if not all((platform, variant, run_id, run_attempt, repository, identity_identifier)):
        raise ManifestError("platform, variant, CI run, repository, and identity are required")
    identity_fingerprint = _validate_fingerprint(
        fingerprint_algorithm, fingerprint, app_signing_status
    )
    # This optional v1 field fingerprints the outer package separately from its payload app.
    # Existing records without the field remain valid; never infer one signature from the other.
    artifact_identity_fingerprint = None
    if artifact_fingerprint_algorithm is not None or artifact_fingerprint is not None:
        if artifact_signing_status != "signed":
            raise ManifestError("unsigned artifact must not carry a signing fingerprint")
        artifact_identity_fingerprint = _validate_fingerprint(
            artifact_fingerprint_algorithm, artifact_fingerprint, artifact_signing_status,
            subject="artifact",
        )
    name = _safe_name(artifact)
    record = {
        "schema": RECORD_SCHEMA,
        "schema_version": SCHEMA_VERSION,
        "tag": tag,
        "version": version,
        "ci_run": {
            "repository": repository,
            "run_id": run_id,
            "run_attempt": run_attempt,
            "url": f"https://github.com/{repository}/actions/runs/{run_id}",
        },
        "artifact": {
            "name": name,
            "platform": platform,
            "variant": variant,
            "version": version,
            "sha256": _sha256(artifact),
            "artifact_signing_status": artifact_signing_status,
            "application_signing_status": app_signing_status,
            "identity_identifier": identity_identifier,
            "identity_fingerprint": identity_fingerprint,
        },
    }
    if artifact_identity_fingerprint is not None:
        record["artifact"]["artifact_identity_fingerprint"] = artifact_identity_fingerprint
    return record


def _load_json(path: Path, what: str) -> dict[str, Any]:
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        raise ManifestError(f"{what} JSON is missing or invalid") from None
    if not isinstance(value, dict):
        raise ManifestError(f"{what} JSON must be an object")
    return value


def _validate_identity_and_artifact(artifact: dict[str, Any], *, version: str) -> None:
    required = {
        "name",
        "platform",
        "variant",
        "version",
        "sha256",
        "artifact_signing_status",
        "application_signing_status",
        "identity_identifier",
        "identity_fingerprint",
    }
    if not required.issubset(artifact):
        raise ManifestError("artifact record is missing required metadata")
    if artifact["version"] != version:
        raise ManifestError("artifact version mismatch")
    if artifact["platform"] not in {"macos", "windows", "android", "ios"}:
        raise ManifestError("artifact platform is invalid")
    if not isinstance(artifact["variant"], str) or not artifact["variant"]:
        raise ManifestError("artifact variant is invalid")
    if not isinstance(artifact["identity_identifier"], str) or not artifact["identity_identifier"]:
        raise ManifestError("artifact identity is missing")
    if artifact["artifact_signing_status"] not in SIGNING_STATES or artifact["application_signing_status"] not in SIGNING_STATES:
        raise ManifestError("artifact signing status is invalid")
    digest = artifact["sha256"]
    if not isinstance(digest, str) or not re.fullmatch(r"[0-9a-f]{64}", digest):
        raise ManifestError("artifact SHA-256 format is invalid")
    fingerprint = artifact["identity_fingerprint"]
    if artifact["application_signing_status"] == "signed":
        if not isinstance(fingerprint, dict):
            raise ManifestError("signed application is missing its identity fingerprint")
        algorithm, value = fingerprint.get("algorithm"), fingerprint.get("value")
        _validate_fingerprint(algorithm, value, "signed")
    elif fingerprint is not None:
        if not isinstance(fingerprint, dict):
            raise ManifestError("identity fingerprint is invalid")
        _validate_fingerprint(fingerprint.get("algorithm"), fingerprint.get("value"), "unsigned")
    # Optional in schema v1.0 so manifests already generated without an outer-package
    # fingerprint remain readable. When present it must describe the package, not the app.
    artifact_fingerprint = artifact.get("artifact_identity_fingerprint")
    if artifact_fingerprint is not None:
        if artifact["artifact_signing_status"] != "signed":
            raise ManifestError("unsigned artifact must not carry a signing fingerprint")
        if not isinstance(artifact_fingerprint, dict):
            raise ManifestError("artifact identity fingerprint is invalid")
        _validate_fingerprint(
            artifact_fingerprint.get("algorithm"), artifact_fingerprint.get("value"), "signed",
            subject="artifact",
        )


def _validate_record(
    record: dict[str, Any], *, tag: str, version: str, prefix: str,
    run_id: str, run_attempt: str, repository: str,
) -> dict[str, Any]:
    if record.get("schema") != RECORD_SCHEMA or record.get("schema_version") != SCHEMA_VERSION:
        raise ManifestError("artifact record schema is unsupported")
    if record.get("tag") != tag or record.get("version") != version:
        raise ManifestError("artifact record tag/version mismatch")
    if _version_from_tag(tag, prefix) != version:
        raise ManifestError("release tag and package version do not match")
    artifact = record.get("artifact")
    if not isinstance(artifact, dict):
        raise ManifestError("artifact record is missing artifact metadata")
    _validate_identity_and_artifact(artifact, version=version)
    ci_run = record.get("ci_run")
    if not isinstance(ci_run, dict) or any(
        ci_run.get(key) != expected
        for key, expected in (("run_id", run_id), ("run_attempt", run_attempt), ("repository", repository))
    ):
        raise ManifestError("artifact record belongs to a different CI run")
    return artifact


def assemble_manifest(
    *,
    records: Iterable[Path],
    assets_dir: Path,
    output: Path,
    tag: str,
    version: str,
    tag_prefix: str,
    expected: set[tuple[str, str]],
    run_id: str,
    run_attempt: str,
    repository: str,
) -> dict[str, Any]:
    artifacts: list[dict[str, Any]] = []
    actual: set[tuple[str, str]] = set()
    for record_path in records:
        record = _load_json(record_path, "artifact record")
        artifact = _validate_record(
            record,
            tag=tag,
            version=version,
            prefix=tag_prefix,
            run_id=run_id,
            run_attempt=run_attempt,
            repository=repository,
        )
        key = (artifact["platform"], artifact["variant"])
        if key in actual:
            raise ManifestError("duplicate platform/variant record")
        actual.add(key)
        name = artifact["name"]
        if not isinstance(name, str) or Path(name).name != name:
            raise ManifestError("artifact name is invalid")
        asset_path = assets_dir / name
        actual_sha = _sha256(asset_path)
        if actual_sha != artifact["sha256"]:
            raise ManifestError(f"artifact integrity check failed: {name}")
        artifacts.append(dict(artifact))
    if actual != expected:
        missing = expected - actual
        extra = actual - expected
        if missing:
            raise ManifestError("required artifact record is missing")
        if extra:
            raise ManifestError("unexpected artifact record is present")
    artifacts.sort(key=lambda item: (item["platform"], item["variant"]))
    manifest = {
        "schema": MANIFEST_SCHEMA,
        "schema_version": SCHEMA_VERSION,
        "tag": tag,
        "version": version,
        "ci_run": {
            "repository": repository,
            "run_id": run_id,
            "run_attempt": run_attempt,
            "url": f"https://github.com/{repository}/actions/runs/{run_id}",
        },
        "artifacts": artifacts,
    }
    _write_json(output, manifest)
    return manifest


def verify_manifest(
    manifest_path: Path,
    assets_dir: Path,
    *,
    tag: str,
    version: str,
    tag_prefix: str,
    expected: set[tuple[str, str]] | None = None,
    run_id: str | None = None,
    run_attempt: str | None = None,
    repository: str | None = None,
) -> dict[str, Any]:
    manifest = _load_json(manifest_path, "release manifest")
    if manifest.get("schema") != MANIFEST_SCHEMA or manifest.get("schema_version") != SCHEMA_VERSION:
        raise ManifestError("release manifest schema is unsupported")
    if manifest.get("tag") != tag or manifest.get("version") != version:
        raise ManifestError("release manifest tag/version mismatch")
    if _version_from_tag(tag, tag_prefix) != version:
        raise ManifestError("release tag and manifest version do not match")
    artifacts = manifest.get("artifacts")
    if not isinstance(artifacts, list) or not artifacts:
        raise ManifestError("release manifest contains no artifacts")
    ci_run = manifest.get("ci_run")
    if not isinstance(ci_run, dict) or not all(ci_run.get(key) for key in ("repository", "run_id", "run_attempt", "url")):
        raise ManifestError("release manifest is missing CI run metadata")
    for key, expected_value in (("run_id", run_id), ("run_attempt", run_attempt), ("repository", repository)):
        if expected_value is not None and ci_run.get(key) != expected_value:
            raise ManifestError("release manifest belongs to a different CI run")
    seen: set[tuple[str, str]] = set()
    for artifact in artifacts:
        if not isinstance(artifact, dict):
            raise ManifestError("artifact version mismatch")
        _validate_identity_and_artifact(artifact, version=version)
        key = (artifact.get("platform"), artifact.get("variant"))
        if key in seen:
            raise ManifestError("duplicate platform/variant artifact")
        seen.add(key)
        name = artifact.get("name")
        if not isinstance(name, str) or Path(name).name != name:
            raise ManifestError("artifact name is invalid")
        if _sha256(assets_dir / name) != artifact.get("sha256"):
            raise ManifestError(f"artifact integrity check failed: {name}")
    if expected is not None and seen != expected:
        raise ManifestError("release manifest artifact set does not match requirements")
    return manifest


def _write_json(path: Path, value: dict[str, Any]) -> None:
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    except OSError:
        raise ManifestError("manifest output could not be written") from None


def _add_common_record_args(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--artifact", type=Path, required=True)
    parser.add_argument("--platform", required=True, choices=("macos", "windows", "android", "ios"))
    parser.add_argument("--variant", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--tag-prefix", required=True)
    parser.add_argument("--run-id", required=True)
    parser.add_argument("--run-attempt", required=True)
    parser.add_argument("--repository", required=True)
    parser.add_argument("--artifact-signing-status", required=True, choices=tuple(sorted(SIGNING_STATES)))
    parser.add_argument("--application-signing-status", required=True, choices=tuple(sorted(SIGNING_STATES)))
    parser.add_argument("--identity-identifier", required=True)
    parser.add_argument("--fingerprint-algorithm", choices=tuple(FINGERPRINT_LENGTH))
    parser.add_argument("--fingerprint")
    parser.add_argument("--artifact-fingerprint-algorithm", choices=tuple(FINGERPRINT_LENGTH))
    parser.add_argument("--artifact-fingerprint")
    parser.add_argument("--output", type=Path, required=True)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    record_parser = sub.add_parser("record", help="write a per-artifact provenance record")
    _add_common_record_args(record_parser)
    assemble_parser = sub.add_parser("assemble", help="verify assets and assemble a release manifest")
    assemble_parser.add_argument("--record", type=Path, action="append", required=True)
    assemble_parser.add_argument("--assets-dir", type=Path, required=True)
    assemble_parser.add_argument("--tag", required=True)
    assemble_parser.add_argument("--tag-prefix", required=True)
    assemble_parser.add_argument("--version", required=True)
    assemble_parser.add_argument("--run-id", required=True)
    assemble_parser.add_argument("--run-attempt", required=True)
    assemble_parser.add_argument("--repository", required=True)
    assemble_parser.add_argument("--expected", action="append", required=True, help="platform:variant")
    assemble_parser.add_argument("--output", type=Path, required=True)
    verify_parser = sub.add_parser("verify", help="recheck manifest hashes before publishing")
    verify_parser.add_argument("--manifest", type=Path, required=True)
    verify_parser.add_argument("--assets-dir", type=Path, required=True)
    verify_parser.add_argument("--tag", required=True)
    verify_parser.add_argument("--tag-prefix", required=True)
    verify_parser.add_argument("--version", required=True)
    verify_parser.add_argument("--run-id", required=True)
    verify_parser.add_argument("--run-attempt", required=True)
    verify_parser.add_argument("--repository", required=True)
    verify_parser.add_argument("--expected", action="append", help="required platform:variant")
    args = parser.parse_args(argv)
    try:
        if args.command == "record":
            value = make_record(
                args.artifact,
                platform=args.platform,
                variant=args.variant,
                version=args.version,
                tag=args.tag,
                tag_prefix=args.tag_prefix,
                run_id=args.run_id,
                run_attempt=args.run_attempt,
                repository=args.repository,
                artifact_signing_status=args.artifact_signing_status,
                app_signing_status=args.application_signing_status,
                identity_identifier=args.identity_identifier,
                fingerprint_algorithm=args.fingerprint_algorithm,
                fingerprint=args.fingerprint,
                artifact_fingerprint_algorithm=args.artifact_fingerprint_algorithm,
                artifact_fingerprint=args.artifact_fingerprint,
            )
            _write_json(args.output, value)
        elif args.command == "assemble":
            expected: set[tuple[str, str]] = set()
            for item in args.expected:
                platform_name, sep, variant = item.partition(":")
                if not sep or not platform_name or not variant:
                    raise ManifestError("expected artifact selector must be platform:variant")
                expected.add((platform_name, variant))
            assemble_manifest(
                records=args.record,
                assets_dir=args.assets_dir,
                output=args.output,
                tag=args.tag,
                version=args.version,
                tag_prefix=args.tag_prefix,
                expected=expected,
                run_id=args.run_id,
                run_attempt=args.run_attempt,
                repository=args.repository,
            )
        else:
            expected = None
            if args.expected is not None:
                expected = set()
                for item in args.expected:
                    platform_name, sep, variant = item.partition(":")
                    if not sep or not platform_name or not variant:
                        raise ManifestError("expected artifact selector must be platform:variant")
                    expected.add((platform_name, variant))
            verify_manifest(
                args.manifest,
                args.assets_dir,
                tag=args.tag,
                version=args.version,
                tag_prefix=args.tag_prefix,
                expected=expected,
                run_id=args.run_id,
                run_attempt=args.run_attempt,
                repository=args.repository,
            )
        print(f"release artifact {args.command}: valid")
        return 0
    except ManifestError as error:
        print(f"release artifact {args.command}: blocked ({error})", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
