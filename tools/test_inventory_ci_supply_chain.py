"""Tests for the sanitized CI action and container reference inventory."""

from __future__ import annotations

import hashlib
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from inventory_ci_supply_chain import InventoryError, build_inventory, fetch_upstream_license, parse_image_reference, verify_inventory_report


class CiSupplyChainInventoryTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        workflows = self.root / ".github/workflows"
        workflows.mkdir(parents=True)
        (workflows / "build.yml").write_text(
            """jobs:
  build:
    steps:
      - uses: actions/checkout@v7
      - uses: actions/checkout@v7
      - uses: vendor/tool/path@0123456789abcdef0123456789abcdef01234567
      - uses: ./tools/local-action
      - uses: docker://ghcr.io/vendor/tool:1.2.3
""",
            encoding="utf-8",
        )
        (self.root / "deploy/connectivity").mkdir(parents=True)
        (self.root / "deploy/connectivity/Dockerfile").write_text(
            "FROM --platform=linux/amd64 rust:1.91-bookworm AS build\nFROM debian:bookworm-slim\n",
            encoding="utf-8",
        )
        (self.root / "deploy/connectivity/compose.yml").write_text(
            """services:
  caddy:
    image: caddy:2.10-alpine
  coturn:
    image: !override coturn/coturn:4.6.3
  pinned:
    image: example/image@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
""",
            encoding="utf-8",
        )

    def test_inventory_distinguishes_mutable_refs_from_digest_or_commit_pins(self) -> None:
        report = build_inventory(self.root)
        self.assertEqual(4, report["summary"]["workflow_action_uses"])
        self.assertEqual(2, report["summary"]["unique_github_action_repositories"])
        self.assertEqual(1, report["summary"]["actions_pinned_to_commit_sha"])
        self.assertEqual(5, report["summary"]["container_image_references"])
        self.assertEqual(1, report["summary"]["container_images_pinned_by_digest"])
        checkout = [item for item in report["workflow_actions"] if item.get("repository") == "actions/checkout"]
        self.assertEqual(2, len(checkout))
        self.assertTrue(all(item["ref"] == "v7" and not item["immutable_reference"] for item in checkout))
        pinned_action = next(item for item in report["workflow_actions"] if item.get("repository") == "vendor/tool")
        self.assertTrue(pinned_action["immutable_reference"])
        self.assertEqual("./tools/local-action", next(item["reference"] for item in report["workflow_actions"] if item["kind"] == "local"))
        self.assertEqual("ghcr.io/vendor/tool:1.2.3", next(item["image"] for item in report["workflow_actions"] if item["kind"] == "docker"))

    def test_license_metadata_is_fetched_once_per_upstream_repo_and_never_approved(self) -> None:
        calls: list[tuple[str, str]] = []

        def fetcher(repository: str, ref: str) -> dict:
            calls.append((repository, ref))
            return {"status": "declared", "spdx_id": "MIT", "source": "github_repository_metadata"}

        report = build_inventory(self.root, resolve_licenses=True, license_fetcher=fetcher)
        self.assertEqual([("actions/checkout", "v7"), ("vendor/tool", "0123456789abcdef0123456789abcdef01234567")], calls)
        self.assertTrue(all(item["license"]["spdx_id"] == "MIT" for item in report["workflow_actions"] if item["kind"] == "github"))
        self.assertTrue(all(item["license"]["approved"] is False for item in report["workflow_actions"]))

    def test_image_digest_and_tag_are_reported_separately(self) -> None:
        pinned = parse_image_reference("example/image:release@sha256:" + "b" * 64)
        self.assertEqual("release", pinned["tag"])
        self.assertTrue(pinned["digest_pinned"])
        floating = parse_image_reference("debian:bookworm-slim")
        self.assertFalse(floating["digest_pinned"])
        self.assertEqual("bookworm-slim", floating["tag"])

    def test_malformed_or_dynamic_references_fail_without_echoing_values(self) -> None:
        for value in ("vendor/tool", "vendor/tool@${{ secrets.PRIVATE }}", "docker://image:$TOKEN"):
            with self.subTest(value=value):
                with self.assertRaises(InventoryError) as caught:
                    if value.startswith("docker://"):
                        parse_image_reference(value[len("docker://"):])
                    else:
                        from inventory_ci_supply_chain import _parse_uses
                        _parse_uses(value)
                self.assertNotIn("PRIVATE", str(caught.exception))
                self.assertNotIn("TOKEN", str(caught.exception))

    def test_license_fetch_hashes_the_file_at_the_declared_ref_and_reads_spdx_header(self) -> None:
        body = b"SPDX-License-Identifier: MIT\npublic license fixture\n"
        url = "https://raw.githubusercontent.com/actions/checkout/v7/LICENSE"

        class Response:
            headers = {"Content-Length": str(len(body))}

            def __enter__(self):
                return self

            def __exit__(self, *_args):
                return False

            def geturl(self):
                return url

            def read(self, _limit):
                return body

        class Opener:
            def open(self, request, timeout):
                self.request_url = request.full_url
                self.timeout = timeout
                return Response()

        opener = Opener()
        with patch("inventory_ci_supply_chain.urllib.request.build_opener", return_value=opener):
            result = fetch_upstream_license("actions/checkout", "v7")
        self.assertEqual(url, opener.request_url)
        self.assertEqual("spdx_identifier_found", result["status"])
        self.assertEqual("MIT", result["spdx_id"])
        self.assertEqual("LICENSE", result["file"])
        self.assertEqual(hashlib.sha256(body).hexdigest(), result["file_sha256"])
        self.assertNotIn("public license fixture", json.dumps(result))

    def test_verifier_binds_report_to_workflow_image_sources_and_generator(self) -> None:
        report = build_inventory(self.root)
        verify_inventory_report(report, self.root)
        (self.root / ".github/workflows/build.yml").write_text(
            "jobs:\n  build:\n    steps:\n      - uses: actions/checkout@v8\n", encoding="utf-8"
        )
        with self.assertRaises(InventoryError):
            verify_inventory_report(report, self.root)

    def test_require_immutable_fails_closed_on_mutable_action_or_image(self) -> None:
        with self.assertRaises(InventoryError):
            build_inventory(self.root, require_immutable=True)
        workflow = self.root / ".github/workflows/build.yml"
        workflow.write_text(workflow.read_text(encoding="utf-8").replace("actions/checkout@v7", "actions/checkout@0123456789abcdef0123456789abcdef01234567"), encoding="utf-8")
        compose = self.root / "deploy/connectivity/compose.yml"
        compose.write_text(compose.read_text(encoding="utf-8").replace("caddy:2.10-alpine", "caddy:2.10-alpine@sha256:" + "c" * 64).replace("coturn/coturn:4.6.3", "coturn/coturn:4.6.3@sha256:" + "d" * 64), encoding="utf-8")
        dockerfile = self.root / "deploy/connectivity/Dockerfile"
        dockerfile.write_text(dockerfile.read_text(encoding="utf-8").replace("rust:1.91-bookworm", "rust:1.91-bookworm@sha256:" + "e" * 64).replace("debian:bookworm-slim", "debian:bookworm-slim@sha256:" + "f" * 64), encoding="utf-8")
        with self.assertRaises(InventoryError):
            build_inventory(self.root, require_immutable=True)

    def test_gradle_setup_action_is_excluded_pending_vendor_license_review(self) -> None:
        workflow = self.root / ".github/workflows/build.yml"
        ref = "0123456789abcdef0123456789abcdef01234567"
        for provider in (None, "enhanced", "external", "basic"):
            step = f"      - uses: gradle/actions/setup-gradle@{ref}\n"
            if provider is not None:
                step += f"        with:\n          cache-provider: {provider}\n"
            workflow.write_text("jobs:\n  build:\n    steps:\n" + step, encoding="utf-8")
            with self.subTest(provider=provider), self.assertRaises(InventoryError):
                build_inventory(self.root)


if __name__ == "__main__":
    unittest.main()
