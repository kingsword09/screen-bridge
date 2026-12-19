"""Source graph, integrity, provenance scope and privacy checks for the inventory tool."""
from __future__ import annotations

import contextlib
import copy
import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import rust_dependency_inventory as inventory

REGISTRY = inventory.CRATES_IO
GIT = "git+https://username:private-token@example.invalid/private/token-path?access_token=hidden#" + "a" * 40


def package(name, version="1.0.0", source=REGISTRY, *, macro=False):
    return {"id": (source or "path+file:///Users/private-account/private-project") + "#" + name + "@" + version,
            "name": name, "version": version, "source": source, "license": "MIT OR Apache-2.0",
            "manifest_path": "/Users/private-account/private-project/Cargo.toml",
            "repository": "https://username:private-token@example.invalid/private/token-path",
            "targets": [{"kind": ["proc-macro" if macro else "lib"], "src_path": "/Users/private-account/source.rs"}]}


def edge(p, kind=None):
    return {"name": p["name"], "pkg": p["id"], "dep_kinds": [{"kind": kind, "target": None}]}


def graph():
    root = package("mobile-ffi", "0.4.0", None)
    shared, builder, macro, helper, dev = package("shared"), package("builder"), package("derive", macro=True), package("macro-helper"), package("test-only")
    values = [root, shared, builder, macro, helper, dev]
    return {"packages": values, "workspace_root": "/Users/private-account/private-project", "resolve": {"nodes": [
        {"id": root["id"], "features": ["default"], "deps": [edge(shared), edge(builder, "build"), edge(macro), edge(dev, "dev")]},
        {"id": shared["id"], "features": [], "deps": []},
        {"id": builder["id"], "features": [], "deps": [edge(shared)]},
        {"id": macro["id"], "features": [], "deps": [edge(helper)]},
        {"id": helper["id"], "features": [], "deps": []},
        {"id": dev["id"], "features": [], "deps": []}]}}


def lockfile(metadata):
    lines = ["version = 4"]
    for p in metadata["packages"]:
        lines += ["", "[[package]]", "name = " + json.dumps(p["name"]), "version = " + json.dumps(p["version"])]
        if p["source"]:
            lines += ["source = " + json.dumps(p["source"])]
        if (p["source"] or "").startswith("registry+"):
            lines += ['checksum = "' + "b" * 64 + '"']
    return "\n".join(lines).encode()


class RustInventoryTests(unittest.TestCase):
    def setUp(self):
        self.metadata = graph()
        self.lock = lockfile(self.metadata)
        self.common = {"lock_bytes": self.lock, "root": "mobile-ffi", "target": "aarch64-apple-ios", "commit": "c" * 40, "tag": "ios-v0.1.0", "artifact_bytes": b"fixture device IPA"}

    def generate(self, metadata=None, **overrides):
        value = metadata or self.metadata
        return inventory.generate(value, **{**self.common, "metadata_hash": inventory.digest(inventory.encoded(value)), "toolchain": "rustup-1.100.1", **overrides})

    def verify(self, document, scope, **overrides):
        inventory.verify(inventory.encoded(document), scope, **{**self.common, **overrides})

    def add(self, value):
        self.metadata["packages"].append(value)
        self.metadata["resolve"]["nodes"].append({"id": value["id"], "features": [], "deps": []})
        self.metadata["resolve"]["nodes"][0]["deps"].append(edge(value))

    def test_normal_build_and_proc_macro_domains_exclude_dev(self):
        document, scope = self.generate(); self.verify(document, scope)
        names = {p["name"]: p for p in scope["packages"]}
        self.assertNotIn("test-only", names)
        self.assertEqual(names["shared"]["compilation_domains"], ["host", "target"])
        for name in ("derive", "macro-helper", "builder"):
            self.assertEqual(names[name]["compilation_domains"], ["host"])
        self.assertTrue(any(r["relationshipType"] == "BUILD_DEPENDENCY_OF" for r in document["relationships"]))
        self.assertTrue(any(r["relationshipType"] == "DEPENDS_ON" for r in document["relationships"]))

    def test_target_filtered_metadata_produces_different_graphs(self):
        _, ios = self.generate()
        self.add(package("windows-only"))
        _, windows = self.generate(target="x86_64-pc-windows-msvc", lock_bytes=lockfile(self.metadata))
        self.assertEqual(len(windows["packages"]), len(ios["packages"]) + 1)
        self.assertEqual(windows["collection"]["target_filter_evidence"], "caller_asserted")

    def test_same_name_versions_and_sources_keep_distinct_identities(self):
        self.add(package("shared", "2.0.0")); self.add(package("shared", source=GIT))
        document, scope = self.generate(lock_bytes=lockfile(self.metadata))
        shared = [p for p in scope["packages"] if p["name"] == "shared"]
        self.assertEqual(len({p["spdx_id"] for p in shared}), 3)
        self.verify(document, scope, lock_bytes=lockfile(self.metadata))

    def test_raw_paths_urls_and_credentials_never_reach_outputs(self):
        self.add(package("git-source", source=GIT))
        self.add(package("private-source", source="registry+https://user:private-secret@example.invalid/token-path/index?api_key=hidden"))
        document, scope = self.generate(lock_bytes=lockfile(self.metadata))
        output = inventory.encoded([document, scope]).decode()
        for forbidden in ("private-account", "private-project", "example.invalid", "private-token", "private-secret", "token-path", "api_key", "access_token"):
            self.assertNotIn(forbidden, output)
        self.assertIn("opaque_git", output); self.assertIn("opaque_registry", output)

    def test_malformed_name_features_license_version_fail_without_echo(self):
        for where in ("name", "feature", "license", "version"):
            metadata = copy.deepcopy(self.metadata); secret = "/Users/account-secret/token-secret"
            if where == "feature": metadata["resolve"]["nodes"][0]["features"] = [secret]
            else: metadata["packages"][0][where] = secret
            with self.assertRaises(inventory.InventoryError) as caught:
                self.generate(metadata, root=secret if where == "name" else "mobile-ffi")
            self.assertNotIn(secret, str(caught.exception))

    def test_missing_reachable_node_blocks_but_dev_only_node_is_ignored(self):
        self.metadata["resolve"]["nodes"].pop(); self.generate()
        self.metadata["resolve"]["nodes"].pop()
        with self.assertRaisesRegex(inventory.InventoryError, "dependency node is missing"): self.generate()

    def test_missing_dependency_kind_does_not_silently_expand_graph(self):
        self.metadata["resolve"]["nodes"][0]["deps"][0].pop("dep_kinds")
        with self.assertRaisesRegex(inventory.InventoryError, "kinds are missing"): self.generate()

    def test_registry_checksum_required_and_source_archive_only(self):
        bad = self.lock.replace(b'checksum = "' + b"b" * 64 + b'"', b"")
        with self.assertRaisesRegex(inventory.InventoryError, "checksum is missing"): self.generate(lock_bytes=bad)
        document, scope = self.generate()
        p = next(p for p in document["packages"] if p["name"] == "shared")
        self.assertEqual(p["checksums"], [{"algorithm": "SHA256", "checksumValue": "b" * 64}])
        self.assertIn("source archive", p["sourceInfo"])
        self.assertNotEqual(scope["artifact_sha256"], "b" * 64)

    def test_unknown_custom_license_pending_and_optional_block(self):
        for value in (None, "", "LicenseRef-company", "Unrecognized-License-9.9"):
            self.metadata["packages"][1]["license"] = value
            document, scope = self.generate(); self.verify(document, scope)
            self.assertEqual(scope["license_review"]["status"], "pending")
            self.assertEqual(len(scope["license_review"]["unknown_packages"]), 1)
            with self.assertRaisesRegex(inventory.InventoryError, "unknown license policy"): self.generate(deny_unknown_license=True)

    def test_license_syntax_without_claiming_legal_approval(self):
        for value in ("MIT OR", "(MIT AND Apache-2.0", "MIT AND )Apache-2.0(", "MIT https://private.invalid"):
            self.metadata["packages"][1]["license"] = value
            with self.assertRaisesRegex(inventory.InventoryError, "invalid license expression"): self.generate()
        self.metadata["packages"][1]["license"] = "MIT/Apache-2.0"
        document, scope = self.generate()
        self.assertEqual(next(p for p in document["packages"] if p["name"] == "shared")["licenseDeclared"], "MIT OR Apache-2.0")
        self.assertEqual(scope["license_review"]["status"], "declarations_only_not_approved")

    def test_artifact_lock_tampering_rejected(self):
        document, scope = self.generate()
        for value in (b"tampered IPA", None):
            with self.assertRaisesRegex(inventory.InventoryError, "artifact integrity"): self.verify(document, scope, artifact_bytes=value)
        with self.assertRaisesRegex(inventory.InventoryError, "Cargo.lock integrity"): self.verify(document, scope, lock_bytes=self.lock + b"# changed\n")

    def test_external_target_root_commit_tag_expectations(self):
        document, scope = self.generate()
        for key, value in (("root", "screenbridge"), ("target", "x86_64-pc-windows-msvc"), ("commit", "d" * 40), ("tag", "ios-v0.2.0")):
            with self.assertRaisesRegex(inventory.InventoryError, "subject does not match"): self.verify(document, scope, **{key: value})

    def test_spdx_tampering_hash_and_graph_rejected(self):
        document, scope = self.generate(); document["packages"].pop()
        with self.assertRaisesRegex(inventory.InventoryError, "SPDX integrity"): self.verify(document, scope)
        scope["spdx_sha256"] = inventory.digest(inventory.encoded(document))
        with self.assertRaisesRegex(inventory.InventoryError, "SPDX graph"): self.verify(document, scope)

    def test_edges_must_reference_packages_and_root_reach_them(self):
        document, scope = self.generate(); scope["dependency_edges"][0]["dependency"] = "SPDXRef-Missing"
        with self.assertRaisesRegex(inventory.InventoryError, "dependency edge"): self.verify(document, scope)
        document, scope = self.generate(); scope["dependency_edges"] = []
        with self.assertRaisesRegex(inventory.InventoryError, "unreachable"): self.verify(document, scope)

    def test_cannot_promote_scope_to_full_binary_or_audit(self):
        document, scope = self.generate()
        for key, value in (("partial", False), ("binary_composition_verified", True), ("scope", "complete_sbom")):
            with self.assertRaisesRegex(inventory.InventoryError, "scope was altered"): self.verify(document, {**scope, key: value})

    def test_sidecar_path_injection_rejected(self):
        document, scope = self.generate(); scope["packages"][0]["manifest_path"] = "/Users/account-secret/Project"
        with self.assertRaisesRegex(inventory.InventoryError, "package record"): self.verify(document, scope)

    def test_collect_evidence_and_locked_offline_target_command(self):
        document, scope = self.generate(collected=True, cargo_toolchain="1.100.1"); self.verify(document, scope)
        self.assertEqual(scope["collection"]["target_filter_evidence"], "tool_collected")
        self.assertEqual(scope["collection"]["command"], ["cargo", "+1.100.1", "metadata", "--format-version", "1", "--locked", "--offline", "--filter-platform", "aarch64-apple-ios"])

    def test_internal_feature_names_starting_with_underscore_are_preserved(self):
        self.metadata["resolve"]["nodes"][0]["features"] = ["__internal", "_tls", "default"]
        document, scope = self.generate()
        self.verify(document, scope)
        self.assertEqual(next(p for p in scope["packages"] if p["name"] == "mobile-ffi")["features"], ["__internal", "_tls", "default"])

    def test_cli_offline_roundtrip_and_private_error_output(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); metadata = root / "metadata.json"; lock = root / "Cargo.lock"; spdx = root / "inventory.json"; scope = root / "scope.json"
            metadata.write_bytes(inventory.encoded(self.metadata)); lock.write_bytes(self.lock)
            common = ["--lockfile", str(lock), "--root", "mobile-ffi", "--target", "aarch64-apple-ios", "--commit", "c" * 40, "--tag", "ios-v0.1.0"]
            create = ["generate", "--metadata", str(metadata), "--output", str(spdx), "--scope-output", str(scope), "--toolchain", "rustup-1.100.1", *common]
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(inventory.main(create), 0)
                self.assertEqual(inventory.main(["verify", "--inventory", str(spdx), "--scope", str(scope), *common]), 0)
            stderr = io.StringIO(); metadata.write_text('{"not":"metadata"}')
            with contextlib.redirect_stderr(stderr): self.assertEqual(inventory.main(create), 1)
            self.assertNotIn(str(root), stderr.getvalue())

    def test_collect_failure_never_echoes_raw_cargo_stderr(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); (root / "Cargo.lock").write_bytes(self.lock)
            result = type("Result", (), {"returncode": 1, "stdout": b"", "stderr": b"private-token-secret"})()
            stderr = io.StringIO()
            with patch.object(inventory.subprocess, "run", return_value=result), contextlib.redirect_stderr(stderr):
                code = inventory.main(["generate", "--collect", "--lockfile", str(root / "Cargo.lock"), "--root", "mobile-ffi", "--target", "aarch64-apple-ios", "--commit", "c" * 40, "--tag", "ios-v0.1.0", "--toolchain", "rustup-1.100.1", "--output", str(root / "out"), "--scope-output", str(root / "scope")])
            self.assertEqual(code, 1); self.assertNotIn("private-token-secret", stderr.getvalue())

    def test_compilation_domain_cannot_silently_relabel_host_tools(self):
        document, scope = self.generate()
        next(p for p in scope["packages"] if p["name"] == "builder")["compilation_domains"] = ["target"]
        with self.assertRaisesRegex(inventory.InventoryError, "compilation boundary"):
            self.verify(document, scope)

    def test_invalid_or_unlocked_sources_fail_without_url_disclosure(self):
        for source in ("file:///Users/account-secret/private", "git+https://user:{{PASSWORD_u0euges4}}@private.invalid/repo#branch"):
            self.metadata["packages"][1]["source"] = source
            with self.assertRaises(inventory.InventoryError) as caught:
                self.generate()
            self.assertNotIn("private.invalid", str(caught.exception))
            self.assertNotIn("account-secret", str(caught.exception))

    def test_sidecar_source_checksum_must_match_bound_lock_entry(self):
        document, scope = self.generate()
        next(p for p in scope["packages"] if p["name"] == "shared")["source"]["archive_sha256"] = "d" * 64
        with self.assertRaisesRegex(inventory.InventoryError, "source archive checksum"):
            self.verify(document, scope)

    def test_spdx_unknown_license_not_falsely_approved(self):
        self.metadata["packages"][0]["license"] = "MIT WITH LLVM-exception"
        document, scope = self.generate()
        self.verify(document, scope)
        self.assertEqual(next(p for p in document["packages"] if p["name"] == "mobile-ffi")["licenseDeclared"], "MIT WITH LLVM-exception")
        self.assertFalse(scope["binary_composition_verified"])

    def test_generation_cannot_overwrite_metadata_lock_or_subject(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); metadata = root / "metadata.json"; lock = root / "Cargo.lock"
            metadata.write_bytes(inventory.encoded(self.metadata)); lock.write_bytes(self.lock)
            original = metadata.read_bytes()
            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                code = inventory.main(["generate", "--metadata", str(metadata), "--lockfile", str(lock), "--root", "mobile-ffi", "--target", "aarch64-apple-ios", "--commit", "c" * 40, "--tag", "ios-v0.1.0", "--toolchain", "rustup-1.100.1", "--output", str(metadata), "--scope-output", str(root / "scope")])
            self.assertEqual(code, 1)
            self.assertEqual(metadata.read_bytes(), original)


if __name__ == "__main__":
    unittest.main()
