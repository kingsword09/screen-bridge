#!/usr/bin/env python3
"""Inventory workflow action references/configuration and deployed container image references.

This is a reference inventory, not a binary SBOM or an approval decision. Optional public
GitHub repository metadata records the repository's current declared license; it is not
bound to the action ref used by a workflow.
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import re
import sys
import urllib.error
import urllib.parse
import urllib.request
from collections import defaultdict
from pathlib import Path
from typing import Any, Callable


ROOT = Path(__file__).resolve().parents[1]
ACTION_LINE = re.compile(r"^\s*-\s*uses:\s*([^\s#]+)", re.MULTILINE)
GITHUB_REPO = re.compile(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")
REF = re.compile(r"^[A-Za-z0-9_.+/-]{1,128}$")
IMAGE = re.compile(r"^[A-Za-z0-9._:/@+-]{1,512}$")
SHA = re.compile(r"^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$")
SPDX_ID = re.compile(r"^[A-Za-z0-9.-]{1,128}$")
WORKFLOW_SUFFIXES = {".yml", ".yaml"}


class InventoryError(ValueError):
    """A sanitized inventory failure; never includes source contents or absolute paths."""


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, response, code, message, headers, new_url):
        return None


def _sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _safe_file(root: Path, relative: str) -> bytes:
    path = root / relative
    try:
        if path.is_symlink() or not path.is_file():
            raise InventoryError("required source file is missing or not a regular file")
        return path.read_bytes()
    except OSError:
        raise InventoryError("required source file is unreadable") from None


def parse_image_reference(value: str) -> dict[str, Any]:
    image = value.strip().strip("\"'")
    if image.startswith("!override "):
        image = image[len("!override "):].strip()
    if not IMAGE.fullmatch(image) or "$" in image or "${" in image:
        raise InventoryError("container image reference is dynamic or malformed")

    name, digest = (image.rsplit("@", 1) + [None])[:2] if "@" in image else (image, None)
    if digest is not None and not re.fullmatch(r"sha256:[0-9a-fA-F]{64}", digest):
        raise InventoryError("container digest reference is malformed")
    tail = name.rsplit("/", 1)[-1]
    tag = tail.rsplit(":", 1)[1] if ":" in tail else None
    return {
        "image": image,
        "name": name,
        "tag": tag,
        "digest_pinned": digest is not None,
        "digest": digest,
    }


def _parse_uses(value: str) -> dict[str, Any]:
    reference = value.strip().strip("\"'")
    if reference.startswith(("./", "../")):
        if ".." in Path(reference).parts:
            raise InventoryError("local action path escapes the repository")
        return {"kind": "local", "reference": reference, "immutable_reference": False}
    if reference.startswith("docker://"):
        image = parse_image_reference(reference[len("docker://"):])
        return {
            "kind": "docker",
            "reference": reference,
            "image": image["image"],
            "repository": image["name"],
            "digest": image["digest"],
            "digest_pinned": image["digest_pinned"],
            "immutable_reference": image["digest_pinned"],
        }
    if "@" not in reference:
        raise InventoryError("remote workflow action has no explicit ref")
    slug, ref = reference.rsplit("@", 1)
    parts = slug.split("/")
    if len(parts) < 2 or not GITHUB_REPO.fullmatch("/".join(parts[:2])) or not REF.fullmatch(ref):
        raise InventoryError("remote workflow action reference is malformed")
    subpath = "/".join(parts[2:]) or None
    if subpath and any(part in {".", ".."} for part in subpath.split("/")):
        raise InventoryError("remote workflow action path is malformed")
    return {
        "kind": "github",
        "reference": reference,
        "repository": "/".join(parts[:2]),
        "subpath": subpath,
        "ref": ref,
        "immutable_reference": SHA.fullmatch(ref) is not None,
    }


def collect_sources(root: Path) -> tuple[list[dict[str, str]], list[dict[str, Any]], list[dict[str, Any]]]:
    workflow_dir = root / ".github" / "workflows"
    if not workflow_dir.is_dir() or workflow_dir.is_symlink():
        raise InventoryError("workflow directory is missing")
    workflow_files = sorted(
        path for path in workflow_dir.iterdir()
        if path.suffix.lower() in WORKFLOW_SUFFIXES and path.is_file() and not path.is_symlink()
    )
    if not workflow_files:
        raise InventoryError("no workflow files were found")

    source_files: list[dict[str, str]] = []
    actions: list[dict[str, Any]] = []
    for path in workflow_files:
        relative = path.relative_to(root).as_posix()
        try:
            data = path.read_bytes()
        except OSError:
            raise InventoryError("workflow file is unreadable") from None
        text = data.decode("utf-8", errors="strict")
        source_files.append({"path": relative, "sha256": _sha256(data)})
        for match in ACTION_LINE.finditer(text):
            line_index = text.count("\n", 0, match.start())
            parsed = _parse_uses(match.group(1))
            if parsed.get("repository") == "gradle/actions" and parsed.get("subpath") == "setup-gradle":
                raise InventoryError("Gradle setup action is excluded pending review of its vendor-included cache component")
            parsed["source"] = relative
            parsed["line"] = line_index + 1
            actions.append(parsed)

    container_sources = (
        "deploy/connectivity/Dockerfile",
        "deploy/connectivity/compose.yml",
    )
    containers: list[dict[str, Any]] = []
    for relative in container_sources:
        data = _safe_file(root, relative)
        text = data.decode("utf-8", errors="strict")
        source_files.append({"path": relative, "sha256": _sha256(data)})
        if relative.endswith("Dockerfile"):
            pattern = re.compile(r"^\s*FROM\s+(?:(?:--platform=\S+)\s+)?([^\s#]+)", re.MULTILINE | re.IGNORECASE)
            matches = [(match.group(1), match.start()) for match in pattern.finditer(text)]
        else:
            pattern = re.compile(r"^\s*image:\s*(.+?)\s*$", re.MULTILINE)
            matches = [(match.group(1).strip(), match.start()) for match in pattern.finditer(text)]
        for value, offset in matches:
            parsed = parse_image_reference(value)
            parsed["source"] = relative
            parsed["line"] = text.count("\n", 0, offset) + 1
            containers.append(parsed)
    return sorted(source_files, key=lambda item: item["path"]), actions, containers


def fetch_upstream_license(repository: str, ref: str) -> dict[str, Any]:
    """Hash a small LICENSE file fetched from the exact declared action ref."""
    if not GITHUB_REPO.fullmatch(repository) or not REF.fullmatch(ref):
        return {"status": "lookup_failed", "spdx_id": "NOASSERTION", "source": "none"}
    encoded_ref = urllib.parse.quote(ref, safe="/")
    opener = urllib.request.build_opener(_NoRedirect())
    for license_file in ("LICENSE", "LICENSE.md", "LICENSE.txt", "COPYING"):
        url = f"https://raw.githubusercontent.com/{repository}/{encoded_ref}/{license_file}"
        request = urllib.request.Request(
            url,
            headers={"User-Agent": "ScreenBridge-CI-Supply-Chain-Inventory/1"},
        )
        try:
            with opener.open(request, timeout=10) as response:
                final = urllib.parse.urlparse(response.geturl())
                if final.scheme != "https" or final.hostname != "raw.githubusercontent.com":
                    return {"status": "lookup_failed", "spdx_id": "NOASSERTION", "source": "none"}
                length = response.headers.get("Content-Length")
                if length and int(length) > 1024 * 1024:
                    return {"status": "lookup_failed", "spdx_id": "NOASSERTION", "source": "none"}
                content = response.read(1024 * 1024 + 1)
                if len(content) > 1024 * 1024:
                    return {"status": "lookup_failed", "spdx_id": "NOASSERTION", "source": "none"}
        except urllib.error.HTTPError as error:
            if error.code == 404:
                continue
            return {"status": "lookup_failed", "spdx_id": "NOASSERTION", "source": "none"}
        except (OSError, ValueError, urllib.error.URLError):
            return {"status": "lookup_failed", "spdx_id": "NOASSERTION", "source": "none"}
        if not content:
            return {"status": "lookup_failed", "spdx_id": "NOASSERTION", "source": "none"}
        try:
            text = content.decode("utf-8")
        except UnicodeError:
            return {"status": "lookup_failed", "spdx_id": "NOASSERTION", "source": "none"}
        identifiers = re.findall(r"(?im)^\s*SPDX-License-Identifier:\s*([A-Za-z0-9.-]+)\s*$", text)
        unique = sorted(set(identifiers))
        spdx = unique[0] if len(unique) == 1 and SPDX_ID.fullmatch(unique[0]) else "NOASSERTION"
        return {
            "status": "spdx_identifier_found" if spdx != "NOASSERTION" else "text_file_present_identifier_not_declared",
            "spdx_id": spdx,
            "source": "raw_github_license_file_at_declared_ref",
            "file": license_file,
            "file_sha256": _sha256(content),
            "url": url,
        }
    return {"status": "license_file_not_found", "spdx_id": "NOASSERTION", "source": "none"}


def build_inventory(
    root: Path = ROOT,
    *,
    resolve_licenses: bool = False,
    require_immutable: bool = False,
    license_fetcher: Callable[[str, str], dict[str, Any]] = fetch_upstream_license,
) -> dict[str, Any]:
    sources, actions, containers = collect_sources(root)
    try:
        generator_bytes = Path(__file__).read_bytes()
    except OSError:
        raise InventoryError("inventory generator is unreadable") from None
    github_refs = sorted({(item["repository"], item["ref"]) for item in actions if item["kind"] == "github"})
    github_repos = sorted({repository for repository, _ in github_refs})
    license_metadata = {
        (repository, ref): license_fetcher(repository, ref) if resolve_licenses else
        {"status": "not_requested", "spdx_id": "NOASSERTION", "source": "none"}
        for repository, ref in github_refs
    }
    for action in actions:
        if action["kind"] == "github":
            action["license"] = {**license_metadata[(action["repository"], action["ref"])], "approved": False}
        else:
            action["license"] = {"status": "not_applicable", "spdx_id": "NOASSERTION", "source": "none", "approved": False}

    actions.sort(key=lambda item: (item["kind"], item.get("repository", ""), item.get("ref", ""), item["source"], item["line"]))
    containers.sort(key=lambda item: (item["image"], item["source"], item["line"]))
    if require_immutable:
        if any(item["kind"] in {"github", "docker"} and not item["immutable_reference"] for item in actions):
            raise InventoryError("remote workflow action ref is not immutable")
        if any(not item["digest_pinned"] for item in containers):
            raise InventoryError("container image is not pinned to a registry digest")
    return {
        "schema": "screenbridge-ci-supply-chain-reference-inventory",
        "schema_version": 1,
        "created_utc": dt.datetime.now(dt.timezone.utc).replace(microsecond=0).isoformat(),
        "scope": "workflow_action_references_and_connectivity_build_or_runtime_image_references",
        "generator": {"path": "tools/inventory_ci_supply_chain.py", "sha256": _sha256(generator_bytes)},
        "source_files": sources,
        "summary": {
            "workflow_action_uses": sum(item["kind"] in {"github", "docker"} for item in actions),
            "unique_github_action_repositories": len(github_repos),
            "unique_github_action_refs": len(github_refs),
            "actions_pinned_to_commit_sha": sum(item.get("immutable_reference", False) for item in actions if item["kind"] == "github"),
            "container_image_references": len(containers),
            "container_images_pinned_by_digest": sum(item["digest_pinned"] for item in containers),
        },
        "workflow_actions": actions,
        "container_images": containers,
        "limitations": [
            "Fetched LICENSE files are hash-bound to the declared ref string but tags and branches may move; no immutable action commit is resolved here.",
            "A license file hash or optional SPDX header does not prove licensing scope, legal compatibility, or approval.",
            "Tags and branches are mutable references; a commit-SHA pin is the only action reference counted as immutable here.",
            "Image tags are mutable references; no registry digest, image layer, OS package, license, vulnerability, or provenance scan is performed.",
            "Local workflow actions, runner images, hosted toolchains, package managers, SDKs, build scripts, and shipped application composition are outside this inventory.",
            "This is not an SPDX SBOM, artifact attestation, vulnerability report, or independent security review.",
        ],
    }


def verify_inventory_report(report: dict[str, Any], root: Path = ROOT) -> None:
    """Confirm the reference rows and source hashes still describe this worktree."""
    expected = build_inventory(root, resolve_licenses=False)
    if (
        report.get("schema") != expected["schema"]
        or report.get("schema_version") != expected["schema_version"]
        or report.get("scope") != expected["scope"]
        or report.get("generator") != expected["generator"]
        or report.get("source_files") != expected["source_files"]
        or report.get("summary") != expected["summary"]
        or report.get("container_images") != expected["container_images"]
    ):
        raise InventoryError("inventory report does not match current source files")
    actual_actions = report.get("workflow_actions")
    expected_actions = expected["workflow_actions"]
    if not isinstance(actual_actions, list) or len(actual_actions) != len(expected_actions):
        raise InventoryError("inventory report action rows do not match current workflows")
    for actual, wanted in zip(actual_actions, expected_actions, strict=True):
        if not isinstance(actual, dict):
            raise InventoryError("inventory report action row is malformed")
        actual_base = {key: value for key, value in actual.items() if key != "license"}
        wanted_base = {key: value for key, value in wanted.items() if key != "license"}
        license_record = actual.get("license")
        if actual_base != wanted_base or not isinstance(license_record, dict) or license_record.get("approved") is not False:
            raise InventoryError("inventory report action row does not match its source")
        if actual["kind"] == "github":
            if license_record.get("status") not in {
                "not_requested", "lookup_failed", "license_file_not_found",
                "text_file_present_identifier_not_declared", "spdx_identifier_found",
            }:
                raise InventoryError("inventory report license status is invalid")
            file_hash = license_record.get("file_sha256")
            if file_hash is not None and (not isinstance(file_hash, str) or not re.fullmatch(r"[0-9a-f]{64}", file_hash)):
                raise InventoryError("inventory report license hash is invalid")
    created = report.get("created_utc")
    if not isinstance(created, str):
        raise InventoryError("inventory report timestamp is missing")
    try:
        dt.datetime.fromisoformat(created.replace("Z", "+00:00"))
    except ValueError:
        raise InventoryError("inventory report timestamp is invalid") from None


def _read_report(path: Path) -> dict[str, Any]:
    try:
        if path.is_symlink() or not path.is_file() or path.stat().st_size > 4 * 1024 * 1024:
            raise InventoryError("inventory report is missing or too large")
        value = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, json.JSONDecodeError):
        raise InventoryError("inventory report is unreadable or invalid") from None
    if not isinstance(value, dict):
        raise InventoryError("inventory report is not an object")
    return value


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT, help="repository root")
    parser.add_argument("--resolve-upstream-licenses", action="store_true", help="read public GitHub repository license metadata")
    parser.add_argument("--require-immutable", action="store_true", help="fail unless every remote action uses a commit SHA and every container image uses a digest")
    parser.add_argument("--output", type=Path, help="write sanitized JSON report to this path")
    parser.add_argument("--verify-report", type=Path, help="verify a saved report against current source references")
    parser.add_argument("--pretty", action="store_true", help="indent JSON output")
    args = parser.parse_args()
    try:
        if args.verify_report:
            if args.output or args.resolve_upstream_licenses:
                raise InventoryError("verification cannot be combined with report generation options")
            verify_inventory_report(_read_report(args.verify_report), args.root)
            sys.stdout.write(json.dumps({"valid": True, "scope": "current_source_reference_match"}, sort_keys=True) + "\n")
            return 0
        report = build_inventory(args.root, resolve_licenses=args.resolve_upstream_licenses, require_immutable=args.require_immutable)
        encoded = json.dumps(report, ensure_ascii=False, indent=2 if args.pretty else None, sort_keys=True) + "\n"
        if args.output:
            args.output.parent.mkdir(parents=True, exist_ok=True)
            args.output.write_text(encoded, encoding="utf-8")
        else:
            sys.stdout.write(encoded)
        return 0
    except (InventoryError, OSError, UnicodeError):
        sys.stderr.write("CI supply-chain inventory failed: input is missing, malformed, or unreadable\n")
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
