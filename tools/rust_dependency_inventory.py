#!/usr/bin/env python3
"""Export a bounded, source-only Rust dependency inventory as SPDX 2.3 JSON."""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path
from urllib.parse import quote


class InventoryError(ValueError):
    """A public error containing no untrusted metadata, paths, or subprocess output."""


SCHEMA = "screenbridge-rust-source-inventory-1.0"
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"
LIMITATIONS = [
    "partial: resolved Rust source dependency inventory only",
    "not binary-composition verified; no claim that every resolved package is linked",
    "Cargo workspace feature unification may over-approximate the build's feature set",
    "build dependencies and proc-macros run on the host; target filtering is Cargo's resolver view",
    "dev-only edges are excluded; normal and build edges are retained",
    "registry checksums identify source .crate archives, not release artifacts",
    "Gradle transitive dependencies, Apple SDK/runtime, system libraries, drivers and container packages are not inventoried",
    "license declarations are not license approval, vulnerability scanning or independent security review",
    "hash bindings detect changes against a trusted sidecar; this unsigned inventory does not authenticate its producer",
    "commit and toolchain labels are caller assertions; source-tree cleanliness and compiler identity are not independently attested",
]
TOKEN = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.+-]{0,127}\Z")
FEATURE = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.+-]{0,127}\Z")
NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9_-]{0,127}\Z")
HEX = re.compile(r"[0-9a-f]{64}\Z")
COMMIT = re.compile(r"[0-9a-f]{7,64}\Z")
TARGET = re.compile(r"[a-z0-9_]+(?:-[a-z0-9_]+){2,5}\Z")
TAG = re.compile(r"[A-Za-z0-9][A-Za-z0-9._/-]{0,127}\Z")
TOOLCHAIN = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.+() -]{0,191}\Z")
# A conservative identifier allowlist, not a license approval list. Unrecognized identifiers
# become NOASSERTION rather than publishing syntactically plausible but invalid SPDX IDs.
# Expand with a reviewed SPDX License List identifier when an actual dependency needs it.
LICENSE_IDS = set("""0BSD AFL-2.1 AGPL-3.0-only AGPL-3.0-or-later Apache-1.1 Apache-2.0
Artistic-2.0 BSD-1-Clause BSD-2-Clause BSD-3-Clause BSD-4-Clause BSL-1.0 BUSL-1.1
CC-BY-3.0 CC-BY-4.0 CC0-1.0 CDLA-Permissive-2.0 CDDL-1.0 CDDL-1.1
EPL-1.0 EPL-2.0 GPL-2.0-only GPL-2.0-or-later GPL-3.0-only GPL-3.0-or-later
ISC LGPL-2.1-only LGPL-2.1-or-later LGPL-3.0-only LGPL-3.0-or-later
MIT MIT-0 MPL-1.1 MPL-2.0 MS-PL NCSA OFL-1.1 OpenSSL PostgreSQL
Python-2.0 Unicode-3.0 Unicode-DFS-2016 Unlicense WTFPL Zlib NOASSERTION NONE""".split())
LICENSE_EXCEPTIONS = {"LLVM-exception", "GCC-exception-3.1", "Classpath-exception-2.0", "OpenSSL-exception"}


def require(condition: bool, reason: str) -> None:
    if not condition:
        raise InventoryError(reason)


def safe(value: object, pattern: re.Pattern, reason: str) -> str:
    require(isinstance(value, str) and pattern.fullmatch(value) is not None, reason)
    return value


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def encoded(value: object) -> bytes:
    return (json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2) + "\n").encode()


def read_bytes(path: Path) -> bytes:
    try:
        return path.read_bytes()
    except OSError:
        raise InventoryError("required input is missing or unreadable") from None


def read_json(path: Path) -> dict:
    try:
        value = json.loads(read_bytes(path))
    except (ValueError, UnicodeError):
        raise InventoryError("invalid JSON input") from None
    require(isinstance(value, dict), "JSON input must be an object")
    return value


def license_expression(value: object) -> str:
    if value is None or value == "":
        return "NOASSERTION"
    require(isinstance(value, str) and len(value) <= 1024, "invalid license expression")
    # Cargo historically accepted slash-separated alternatives; SPDX requires OR.
    if re.fullmatch(r"[A-Za-z0-9.-]+\s*/\s*[A-Za-z0-9.-]+", value):
        value = " OR ".join(part.strip() for part in value.split("/"))
    tokens = re.findall(r"\(|\)|[A-Za-z0-9][A-Za-z0-9.+-]*", value)
    require("".join(tokens) == re.sub(r"\s", "", value), "invalid license expression")
    position = 0

    def atom() -> None:
        nonlocal position
        require(position < len(tokens), "invalid license expression")
        if tokens[position] == "(":
            position += 1
            expression()
            require(position < len(tokens) and tokens[position] == ")", "invalid license expression")
            position += 1
        else:
            require(tokens[position] not in {"AND", "OR", "WITH", ")"}, "invalid license expression")
            position += 1
        if position < len(tokens) and tokens[position] == "WITH":
            position += 1
            require(position < len(tokens) and tokens[position] not in {"AND", "OR", "WITH", "(", ")"},
                    "invalid license expression")
            position += 1

    def expression() -> None:
        nonlocal position
        atom()
        while position < len(tokens) and tokens[position] in {"AND", "OR"}:
            position += 1
            atom()

    expression()
    require(position == len(tokens), "invalid license expression")
    # No extracted licensing text is collected, so custom LicenseRefs cannot be resolved.
    if any(token not in LICENSE_IDS | LICENSE_EXCEPTIONS | {"AND", "OR", "WITH", "(", ")"} for token in tokens):
        return "NOASSERTION"
    for index, token in enumerate(tokens):
        if token == "WITH":
            require(index > 0 and tokens[index - 1] in LICENSE_IDS and tokens[index + 1] in LICENSE_EXCEPTIONS,
                    "invalid license exception")
        elif token in LICENSE_EXCEPTIONS:
            require(index > 0 and tokens[index - 1] == "WITH", "license exception has no base license")
    return " ".join(tokens).replace("( ", "(").replace(" )", ")")


def lock_packages(lock_bytes: bytes) -> list[dict]:
    try:
        packages = tomllib.loads(lock_bytes.decode())["package"]
    except (ValueError, KeyError, UnicodeError):
        raise InventoryError("invalid Cargo.lock input") from None
    require(isinstance(packages, list), "invalid Cargo.lock package table")
    return packages


def source_record(package: dict, locks: list[dict]) -> dict:
    source = package.get("source")
    if source is None:
        matches = [p for p in locks if p.get("name") == package["name"] and
                   p.get("version") == package["version"] and p.get("source") is None]
        require(len(matches) == 1, "local package is missing or ambiguous in Cargo.lock")
        return {"kind": "workspace_or_path", "download_location": "NOASSERTION"}
    require(isinstance(source, str), "invalid source identity")
    if source.startswith("registry+"):
        matches = [p for p in locks if p.get("name") == package["name"] and
                   p.get("version") == package["version"] and p.get("source") == source]
        require(len(matches) == 1, "registry package is missing or ambiguous in Cargo.lock")
        checksum = safe(matches[0].get("checksum"), HEX, "registry source checksum is missing or invalid")
        return {"kind": "crates_io" if source == CRATES_IO else "opaque_registry",
                "identity_sha256": digest(source.encode()), "archive_sha256": checksum,
                "download_location": ("https://crates.io/api/v1/crates/" + package["name"] + "/" +
                                      package["version"] + "/download") if source == CRATES_IO else "NOASSERTION"}
    if source.startswith("git+"):
        revision = source.rsplit("#", 1)[-1]
        require(re.fullmatch(r"[0-9a-f]{40,64}", revision) is not None, "Git source requires a locked revision")
        matches = [p for p in locks if p.get("name") == package["name"] and
                   p.get("version") == package["version"] and p.get("source") == source]
        require(len(matches) == 1, "Git package is missing or ambiguous in Cargo.lock")
        # Even a URL path may contain a secret. Never publish arbitrary Git/registry URLs.
        return {"kind": "opaque_git", "identity_sha256": digest(source.encode()), "revision": revision,
                "download_location": "NOASSERTION"}
    raise InventoryError("unsupported source kind")


def package_id(record: dict) -> str:
    identity = {key: record[key] for key in ("name", "version", "source")}
    return "SPDXRef-Package-" + digest(encoded(identity))[:32]


def resolve_graph(metadata: dict, lock_bytes: bytes, root_selector: str) -> tuple[list[dict], list[dict], str]:
    packages = metadata.get("packages")
    nodes_list = (metadata.get("resolve") or {}).get("nodes")
    require(isinstance(packages, list) and isinstance(nodes_list, list), "resolved Cargo metadata is required")
    require(all(isinstance(p, dict) and isinstance(p.get("id"), str) for p in packages), "invalid package metadata")
    require(all(isinstance(n, dict) and isinstance(n.get("id"), str) for n in nodes_list), "invalid resolve metadata")
    package_map = {p["id"]: p for p in packages}
    nodes = {n["id"]: n for n in nodes_list}
    require(len(package_map) == len(packages) and len(nodes) == len(nodes_list), "duplicate Cargo package identity")
    roots = [p for p in packages if p.get("name") == root_selector or
             str(p.get("name")) + "@" + str(p.get("version")) == root_selector]
    require(len(roots) == 1, "root package is missing or ambiguous")
    root_id = roots[0]["id"]
    pending = [root_id]
    reachable: set[str] = set()
    raw_edges: set[tuple[str, str, str]] = set()
    while pending:
        current = pending.pop()
        if current in reachable:
            continue
        require(current in package_map and current in nodes, "dependency node is missing")
        reachable.add(current)
        deps = nodes[current].get("deps")
        require(isinstance(deps, list), "dependency edge metadata is missing")
        for dependency in deps:
            require(isinstance(dependency, dict), "invalid dependency edge")
            kinds = dependency.get("dep_kinds")
            require(isinstance(kinds, list) and bool(kinds), "dependency kinds are missing")
            for entry in kinds:
                require(isinstance(entry, dict) and entry.get("kind") in (None, "build", "dev"), "unknown dependency kind")
                if entry.get("kind") == "dev":
                    continue
                child = dependency.get("pkg")
                require(isinstance(child, str) and child in package_map and child in nodes, "dependency node is missing")
                raw_edges.add((current, child, entry.get("kind") or "normal"))
                pending.append(child)
    records: dict[str, dict] = {}
    locks = lock_packages(lock_bytes)
    for identifier in reachable:
        p = package_map[identifier]
        name = safe(p.get("name"), NAME, "invalid package name")
        version = safe(p.get("version"), TOKEN, "invalid package version")
        require(re.match(r"[0-9]+\.[0-9]+\.[0-9]+(?:[.+-]|$)", version) is not None, "invalid package version")
        targets = p.get("targets", [])
        require(isinstance(targets, list) and all(isinstance(t, dict) for t in targets), "invalid package targets")
        features = nodes[identifier].get("features")
        require(isinstance(features, list), "resolved features are missing")
        clean_features = sorted({safe(f, FEATURE, "invalid feature name") for f in features})
        record = {"name": name, "version": version, "source": source_record(p, locks),
                  "license_declared": license_expression(p.get("license")), "features": clean_features,
                  "proc_macro": any("proc-macro" in t.get("kind", []) for t in targets),
                  "compilation_domains": []}
        record["spdx_id"] = package_id(record)
        records[identifier] = record
    require(len({p["spdx_id"] for p in records.values()}) == len(records), "sanitized package identities are ambiguous")
    domains = {identifier: set() for identifier in reachable}
    domains[root_id].add("target")
    changed = True
    while changed:
        changed = False
        for parent, child, kind in raw_edges:
            for domain in list(domains[parent]):
                destination = "host" if domain == "host" or kind == "build" or records[child]["proc_macro"] else "target"
                if destination not in domains[child]:
                    domains[child].add(destination)
                    changed = True
    for identifier, record in records.items():
        record["compilation_domains"] = sorted(domains[identifier])
    edges = [{"parent": records[parent]["spdx_id"], "dependency": records[child]["spdx_id"],
              "cargo_kind": kind} for parent, child, kind in raw_edges]
    return sorted(records.values(), key=lambda r: r["spdx_id"]), sorted(edges, key=lambda e: tuple(e.values())), records[root_id]["spdx_id"]


def spdx_document(records: list[dict], edges: list[dict], root: str, *, target: str,
                  commit: str, lock_hash: str, created: str) -> dict:
    packages = []
    by_id = {r["spdx_id"]: r for r in records}
    for record in records:
        source = record["source"]
        qualifiers = ""
        if source["kind"] in {"opaque_registry", "opaque_git"}:
            qualifiers = "?source_digest=" + source["identity_sha256"]
        elif source["kind"] == "workspace_or_path":
            qualifiers = "?source_type=local"
        purl = "pkg:cargo/" + quote(record["name"], safe="") + "@" + quote(record["version"], safe="") + qualifiers
        package = {"SPDXID": record["spdx_id"], "name": record["name"], "versionInfo": record["version"],
                   "downloadLocation": source["download_location"], "filesAnalyzed": False,
                   "licenseDeclared": record["license_declared"], "licenseConcluded": "NOASSERTION",
                   "copyrightText": "NOASSERTION", "externalRefs": [
                       {"referenceCategory": "PACKAGE-MANAGER", "referenceType": "purl", "referenceLocator": purl}],
                   "sourceInfo": "Resolved source kind: " + source["kind"] + "; binary composition is not verified."}
        if "archive_sha256" in source:
            package["checksums"] = [{"algorithm": "SHA256", "checksumValue": source["archive_sha256"]}]
            package["sourceInfo"] += " Checksum identifies the registry .crate source archive."
        if source["kind"].startswith("opaque_"):
            package["sourceInfo"] += " Source identity SHA-256: " + source["identity_sha256"] + "."
        if "revision" in source:
            package["sourceInfo"] += " Git revision: " + source["revision"] + "."
        packages.append(package)
    relations = [{"spdxElementId": "SPDXRef-DOCUMENT", "relationshipType": "DESCRIBES", "relatedSpdxElement": root}]
    for edge in edges:
        if edge["cargo_kind"] == "build" or by_id[edge["dependency"]]["proc_macro"]:
            relation = {"spdxElementId": edge["dependency"], "relationshipType": "BUILD_DEPENDENCY_OF", "relatedSpdxElement": edge["parent"]}
        else:
            relation = {"spdxElementId": edge["parent"], "relationshipType": "DEPENDS_ON", "relatedSpdxElement": edge["dependency"]}
        if relation not in relations:
            relations.append(relation)
    namespace = digest(encoded({"records": records, "edges": edges, "root": root, "target": target,
                                "commit": commit, "lock_sha256": lock_hash}))
    return {"spdxVersion": "SPDX-2.3", "dataLicense": "CC0-1.0", "SPDXID": "SPDXRef-DOCUMENT",
            "name": "ScreenBridge resolved Rust source dependency inventory",
            "documentNamespace": "https://screenbridge.invalid/dependency-inventory/" + namespace,
            "creationInfo": {"created": created, "creators": ["Tool: ScreenBridge-rust-dependency-inventory-1.0"]},
            "documentComment": "Partial source dependency inventory. Not binary-composition verified. See the bound scope sidecar.",
            "packages": packages, "relationships": relations}


def metadata_command(target: str, cargo_toolchain: str | None = None) -> list[str]:
    command = ["cargo"]
    if cargo_toolchain:
        command.append("+" + safe(cargo_toolchain, TOKEN, "invalid Cargo toolchain selector"))
    return command + ["metadata", "--format-version", "1", "--locked", "--offline", "--filter-platform", target]


def generate(metadata: dict, *, metadata_hash: str, lock_bytes: bytes, root: str, target: str,
             commit: str, tag: str, toolchain: str, collected: bool = False,
             cargo_toolchain: str | None = None, artifact_bytes: bytes | None = None,
             deny_unknown_license: bool = False) -> tuple[dict, dict]:
    target = safe(target, TARGET, "invalid target triple")
    commit = safe(commit, COMMIT, "invalid commit identifier")
    tag = safe(tag, TAG, "invalid release tag")
    toolchain = safe(toolchain, TOOLCHAIN, "invalid toolchain label")
    safe(metadata_hash, HEX, "invalid metadata digest")
    require(isinstance(root, str) and re.fullmatch(r"[A-Za-z0-9_-]+(?:@[A-Za-z0-9.+-]+)?", root) is not None,
            "invalid root selector")
    records, edges, root_id = resolve_graph(metadata, lock_bytes, root)
    unknown = [r["spdx_id"] for r in records if r["license_declared"] in {"NOASSERTION", "NONE"}]
    require(not deny_unknown_license or not unknown, "unknown license policy blocks this inventory")
    lock_hash = digest(lock_bytes)
    created = dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    document = spdx_document(records, edges, root_id, target=target, commit=commit, lock_hash=lock_hash, created=created)
    scope = {"schema_version": SCHEMA, "scope": "resolved_rust_source_dependencies", "partial": True,
             "binary_composition_verified": False, "created": created, "target": target,
             "commit": commit, "tag": tag, "root_spdx_id": root_id, "root_selector": root,
             "lockfile_sha256": lock_hash, "spdx_sha256": digest(encoded(document)),
             "artifact_sha256": digest(artifact_bytes) if artifact_bytes is not None else None,
             "collection": {"method": "tool_collected" if collected else "caller_supplied_metadata",
                            "target_filter_evidence": "tool_collected" if collected else "caller_asserted",
                            "command": metadata_command(target, cargo_toolchain), "toolchain": toolchain,
                            "metadata_sha256": metadata_hash},
             "license_review": {"status": "pending" if unknown else "declarations_only_not_approved",
                                "unknown_packages": unknown, "identifiers_not_independently_audited": True},
             "packages": records, "dependency_edges": edges, "limitations": LIMITATIONS}
    return document, scope


def verify(document_bytes: bytes, scope: dict, *, lock_bytes: bytes, root: str, target: str,
           commit: str, tag: str, artifact_bytes: bytes | None = None) -> None:
    expected_keys = {"schema_version", "scope", "partial", "binary_composition_verified", "created", "target",
                     "commit", "tag", "root_spdx_id", "root_selector", "lockfile_sha256", "spdx_sha256",
                     "artifact_sha256", "collection", "license_review", "packages", "dependency_edges", "limitations"}
    require(set(scope) == expected_keys and scope["schema_version"] == SCHEMA, "invalid scope schema")
    require(scope["scope"] == "resolved_rust_source_dependencies" and scope["partial"] is True and
            scope["binary_composition_verified"] is False and scope["limitations"] == LIMITATIONS, "inventory scope was altered")
    require(scope["root_selector"] == root and scope["target"] == target and scope["commit"] == commit and scope["tag"] == tag,
            "inventory subject does not match expected root, target, commit or tag")
    safe(target, TARGET, "invalid target triple"); safe(commit, COMMIT, "invalid commit identifier"); safe(tag, TAG, "invalid tag")
    require(scope["lockfile_sha256"] == digest(lock_bytes), "Cargo.lock integrity check failed")
    require(scope["spdx_sha256"] == digest(document_bytes), "SPDX integrity check failed")
    require(scope["artifact_sha256"] == (digest(artifact_bytes) if artifact_bytes is not None else None), "artifact integrity binding failed")
    require(isinstance(scope["created"], str) and re.fullmatch(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z", scope["created"]) is not None,
            "invalid creation timestamp")
    collection = scope["collection"]
    require(isinstance(collection, dict) and set(collection) == {"method", "target_filter_evidence", "command", "toolchain", "metadata_sha256"},
            "invalid collection scope")
    require((collection["method"], collection["target_filter_evidence"]) in {
        ("caller_supplied_metadata", "caller_asserted"), ("tool_collected", "tool_collected")}, "invalid collection evidence")
    safe(collection["toolchain"], TOOLCHAIN, "invalid toolchain label")
    safe(collection["metadata_sha256"], HEX, "invalid metadata digest")
    command = collection["command"]
    require(isinstance(command, list), "invalid collection command")
    selector = command[1][1:] if len(command) > 1 and isinstance(command[1], str) and command[1].startswith("+") else None
    require(command == metadata_command(target, selector), "collection command does not match scope")
    records = scope["packages"]; edges = scope["dependency_edges"]
    require(isinstance(records, list) and records and isinstance(edges, list), "invalid dependency graph")
    lock_entries = lock_packages(lock_bytes)
    for record in records:
        require(isinstance(record, dict) and set(record) == {"spdx_id", "name", "version", "source", "license_declared", "features", "proc_macro", "compilation_domains"},
                "invalid package record")
        safe(record["name"], NAME, "invalid package name"); safe(record["version"], TOKEN, "invalid package version")
        require(re.match(r"[0-9]+\.[0-9]+\.[0-9]+(?:[.+-]|$)", record["version"]) is not None, "invalid package version")
        require(record["license_declared"] == license_expression(record["license_declared"]), "invalid package license")
        require(isinstance(record["features"], list) and record["features"] == sorted(set(record["features"])), "invalid feature list")
        for feature in record["features"]: safe(feature, FEATURE, "invalid feature name")
        require(type(record["proc_macro"]) is bool and record["compilation_domains"] in (["host"], ["target"], ["host", "target"]), "invalid compilation boundary")
        source = record["source"]
        require(isinstance(source, dict), "invalid package source")
        kind = source.get("kind")
        fields = {"workspace_or_path": {"kind", "download_location"},
                  "crates_io": {"kind", "download_location", "identity_sha256", "archive_sha256"},
                  "opaque_registry": {"kind", "download_location", "identity_sha256", "archive_sha256"},
                  "opaque_git": {"kind", "download_location", "identity_sha256", "revision"}}
        require(kind in fields and set(source) == fields[kind], "invalid package source fields")
        wanted_location = "https://crates.io/api/v1/crates/" + record["name"] + "/" + record["version"] + "/download" if kind == "crates_io" else "NOASSERTION"
        require(source["download_location"] == wanted_location, "unapproved source URL")
        if kind != "workspace_or_path":
            safe(source["identity_sha256"], HEX, "invalid source identity digest")
            matches = [p for p in lock_entries if p.get("name") == record["name"] and p.get("version") == record["version"] and
                       isinstance(p.get("source"), str) and digest(p["source"].encode()) == source["identity_sha256"]]
            require(len(matches) == 1, "source does not match Cargo.lock")
            if kind in {"crates_io", "opaque_registry"}:
                require(matches[0].get("checksum") == source["archive_sha256"], "source archive checksum mismatch")
                safe(source["archive_sha256"], HEX, "invalid archive checksum")
                require(matches[0]["source"].startswith("registry+") and (matches[0]["source"] == CRATES_IO) == (kind == "crates_io"), "source kind mismatch")
            else:
                require(matches[0]["source"].startswith("git+") and matches[0]["source"].rsplit("#", 1)[-1] == source["revision"] and
                        re.fullmatch(r"[0-9a-f]{40,64}", source["revision"] or "") is not None, "Git source revision mismatch")
        else:
            require(sum(p.get("name") == record["name"] and p.get("version") == record["version"] and
                        p.get("source") is None for p in lock_entries) == 1, "local package does not match Cargo.lock")
        require(record["spdx_id"] == package_id(record), "package identity mismatch")
    by_id = {r["spdx_id"]: r for r in records}
    require(len(by_id) == len(records) and scope["root_spdx_id"] in by_id, "duplicate or missing root identity")
    root_record = by_id[scope["root_spdx_id"]]
    require(root in {root_record["name"], root_record["name"] + "@" + root_record["version"]}, "root package mismatch")
    adjacency: dict[str, set[str]] = {identifier: set() for identifier in by_id}
    seen_edges = set()
    for edge in edges:
        require(isinstance(edge, dict) and set(edge) == {"parent", "dependency", "cargo_kind"} and
                edge["parent"] in by_id and edge["dependency"] in by_id and edge["cargo_kind"] in {"normal", "build"}, "dependency edge is invalid or missing a package")
        identity = (edge["parent"], edge["dependency"], edge["cargo_kind"])
        require(identity not in seen_edges, "duplicate dependency edge")
        seen_edges.add(identity)
        adjacency[edge["parent"]].add(edge["dependency"])
    reachable = set(); pending = [scope["root_spdx_id"]]
    while pending:
        current = pending.pop()
        if current not in reachable:
            reachable.add(current); pending.extend(adjacency[current])
    require(reachable == set(by_id), "inventory contains unreachable packages")
    domains = {identifier: set() for identifier in by_id}
    domains[scope["root_spdx_id"]].add("target")
    changed = True
    while changed:
        changed = False
        for edge in edges:
            for domain in list(domains[edge["parent"]]):
                destination = "host" if domain == "host" or edge["cargo_kind"] == "build" or by_id[edge["dependency"]]["proc_macro"] else "target"
                if destination not in domains[edge["dependency"]]:
                    domains[edge["dependency"]].add(destination)
                    changed = True
    require(all(record["compilation_domains"] == sorted(domains[record["spdx_id"]]) for record in records),
            "compilation boundary does not match graph")
    unknown = [r["spdx_id"] for r in records if r["license_declared"] in {"NOASSERTION", "NONE"}]
    require(scope["license_review"] == {"status": "pending" if unknown else "declarations_only_not_approved",
            "unknown_packages": unknown, "identifiers_not_independently_audited": True}, "invalid license review status")
    expected = spdx_document(records, edges, scope["root_spdx_id"], target=target, commit=commit,
                             lock_hash=digest(lock_bytes), created=scope["created"])
    try:
        actual = json.loads(document_bytes)
    except ValueError:
        raise InventoryError("invalid SPDX JSON") from None
    require(actual == expected, "SPDX graph or sanitized fields do not match scope")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    create = sub.add_parser("generate")
    inputs = create.add_mutually_exclusive_group(required=True)
    inputs.add_argument("--metadata", type=Path)
    inputs.add_argument("--collect", action="store_true")
    create.add_argument("--toolchain", required=True, help="public toolchain/version label")
    create.add_argument("--cargo-toolchain", help="optional rustup toolchain selector for --collect")
    create.add_argument("--output", type=Path, required=True)
    create.add_argument("--scope-output", type=Path, required=True)
    create.add_argument("--deny-unknown-license", action="store_true")
    check = sub.add_parser("verify")
    check.add_argument("--inventory", type=Path, required=True)
    check.add_argument("--scope", type=Path, required=True)
    for command in (create, check):
        command.add_argument("--lockfile", type=Path, required=True)
        command.add_argument("--root", required=True)
        command.add_argument("--target", required=True)
        command.add_argument("--commit", required=True)
        command.add_argument("--tag", required=True)
        command.add_argument("--artifact", type=Path)
    args = parser.parse_args(argv)
    try:
        lock = read_bytes(args.lockfile)
        artifact = read_bytes(args.artifact) if args.artifact else None
        common = dict(lock_bytes=lock, root=args.root, target=args.target, commit=args.commit, tag=args.tag, artifact_bytes=artifact)
        if args.action == "generate":
            safe(args.target, TARGET, "invalid target triple")
            paths = [args.output.resolve(), args.scope_output.resolve()]
            inputs = [args.lockfile.resolve()]
            if args.artifact:
                inputs.append(args.artifact.resolve())
            if args.metadata:
                inputs.append(args.metadata.resolve())
            require(paths[0] != paths[1] and all(path not in inputs for path in paths),
                    "output paths must be distinct from each other and all inputs")
            if args.collect:
                command = metadata_command(args.target, args.cargo_toolchain)
                result = subprocess.run(command, cwd=args.lockfile.resolve().parent, capture_output=True, timeout=180)
                require(result.returncode == 0, "Cargo metadata collection failed; raw output withheld")
                metadata_bytes = result.stdout
            else:
                metadata_bytes = read_bytes(args.metadata)
            try:
                metadata = json.loads(metadata_bytes)
            except (ValueError, UnicodeError):
                raise InventoryError("invalid Cargo metadata JSON") from None
            require(isinstance(metadata, dict), "invalid Cargo metadata root")
            document, scope = generate(metadata, metadata_hash=digest(metadata_bytes), toolchain=args.toolchain,
                                       collected=args.collect, cargo_toolchain=args.cargo_toolchain,
                                       deny_unknown_license=args.deny_unknown_license, **common)
            document_bytes = encoded(document)
            verify(document_bytes, scope, **common)
            args.output.write_bytes(document_bytes)
            args.scope_output.write_bytes(encoded(scope))
            print(json.dumps({"status": "generated", "scope": scope["scope"], "partial": True,
                              "packages": len(scope["packages"]), "license_review": scope["license_review"]["status"]}))
        else:
            verify(read_bytes(args.inventory), read_json(args.scope), **common)
            print(json.dumps({"status": "integrity_verified", "scope": "resolved_rust_source_dependencies", "partial": True}))
        return 0
    except (InventoryError, OSError, subprocess.SubprocessError, TypeError, KeyError, AttributeError, IndexError, RecursionError) as error:
        reason = str(error) if isinstance(error, InventoryError) else "inventory operation failed; raw details withheld"
        print(json.dumps({"status": "fail", "reason": reason}), file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
