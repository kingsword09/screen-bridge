from __future__ import annotations

import tempfile
import unittest
from pathlib import Path
from unittest import mock

import inventory_android_runtime as inventory


class AndroidRuntimeInventoryTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)

    def tearDown(self) -> None:
        self.temp.cleanup()

    @staticmethod
    def result_line(rows: list[dict]) -> str:
        import json

        result = {
            "gradleVersion": "9.9.2",
            "configurations": list(inventory.CONFIGURATIONS),
            "artifactCount": len(rows),
            "artifacts": rows,
        }
        return inventory.MARKER + json.dumps(result)

    def valid_row(self) -> dict:
        return {
            "configuration": inventory.CONFIGURATIONS[0],
            "group": "example.group",
            "name": "library",
            "version": "1.2.3",
            "artifact": "library-1.2.3.aar",
            "bytes": 42,
            "sha256": "a" * 64,
        }

    def test_gradle_marker_is_strict_and_excludes_filesystem_paths(self) -> None:
        parsed = inventory.parse_gradle_marker("gradle log\n" + self.result_line([self.valid_row()]))
        self.assertEqual(1, parsed["artifactCount"])
        self.assertEqual("library-1.2.3.aar", parsed["artifacts"][0]["artifact"])
        bad = self.valid_row()
        bad["artifact"] = "/private/build/cache/library.aar"
        with self.assertRaises(inventory.InventoryError):
            inventory.parse_gradle_marker(self.result_line([bad]))

    def test_gradle_marker_rejects_bad_digest_variant_and_duplicate_result(self) -> None:
        bad = self.valid_row()
        bad["sha256"] = "not-a-hash"
        with self.assertRaises(inventory.InventoryError):
            inventory.parse_gradle_marker(self.result_line([bad]))
        bad = self.valid_row()
        bad["configuration"] = "debugRuntimeClasspath"
        with self.assertRaises(inventory.InventoryError):
            inventory.parse_gradle_marker(self.result_line([bad]))
        with self.assertRaises(inventory.InventoryError):
            inventory.parse_gradle_marker(self.result_line([]) + "\n" + self.result_line([]))

    def test_duplicate_gradle_resolution_edges_do_not_duplicate_artifact_file_rows(self) -> None:
        row = self.valid_row()
        self.assertEqual([row], inventory.unique_artifacts([row, row.copy()]))

    def test_pom_license_metadata_preserves_publisher_names_without_spdx_claim(self) -> None:
        pom = b"""<project xmlns="http://maven.apache.org/POM/4.0.0"><licenses>
          <license><name>Example License</name><url>https://example.invalid/license</url></license>
        </licenses></project>"""
        licenses, status = inventory._license_values(pom)
        self.assertEqual("declared", status)
        self.assertEqual([{"name": "Example License", "url": "https://example.invalid/license"}], licenses)
        self.assertNotIn("spdx", status.lower())
        self.assertEqual(([], "no_license_declared"), inventory._license_values(b"<project/>"))
        self.assertEqual(([], "pom_parse_failed"), inventory._license_values(b"<project>"))

    def test_cached_pom_is_hashed_and_network_is_not_needed(self) -> None:
        pom = b"<project xmlns=\"http://maven.apache.org/POM/4.0.0\"><licenses><license><name>Cached License</name></license></licenses></project>"
        path = self.root / "example.group" / "library" / "1.2.3" / "cache-key" / "library-1.2.3.pom"
        path.parent.mkdir(parents=True)
        path.write_bytes(pom)

        def unexpected_fetch(_: str) -> bytes | None:
            raise AssertionError("cached metadata must not trigger a network request")

        result = inventory.license_metadata("example.group", "library", "1.2.3", self.root, unexpected_fetch)
        self.assertEqual("local_gradle_metadata_cache", result["metadata_source"])
        self.assertEqual(inventory.sha256_bytes(pom), result["pom_sha256"])
        self.assertEqual("Cached License", result["licenses"][0]["name"])

    def test_missing_license_metadata_stays_pending_and_public_lookup_is_labeled(self) -> None:
        missing = inventory.license_metadata(
            "unavailable.group", "library", "1.2.3", self.root,
            fetcher=lambda _: None,
            allow_network=False,
        )
        self.assertEqual("pom_metadata_unavailable", missing["status"])
        attempted: list[str] = []

        def fetch(url: str) -> bytes | None:
            attempted.append(url)
            return (
                b"<project xmlns=\"http://maven.apache.org/POM/4.0.0\"><licenses><license><name>Remote declaration</name></license></licenses></project>",
                "dl.google.com",
            )

        fetched = inventory.license_metadata("unavailable.group", "library", "1.2.3", self.root, fetch)
        self.assertEqual("public_pom_lookup", fetched["metadata_source"])
        self.assertEqual(1, len(attempted))
        self.assertTrue(attempted[0].startswith(inventory.PUBLIC_POM_REPOSITORIES[0] + "/"))
        self.assertEqual("Remote declaration", fetched["licenses"][0]["name"])
        self.assertEqual("dl.google.com", fetched["metadata_repository"])

    def test_inherits_license_from_cached_parent_pom_and_binds_both_pom_hashes(self) -> None:
        child = b"""<project xmlns="http://maven.apache.org/POM/4.0.0">
          <parent><groupId>com.google.guava</groupId><artifactId>guava-parent</artifactId><version>26.0-android</version></parent>
          <artifactId>listenablefuture</artifactId><version>1.0</version>
        </project>"""
        parent = b"""<project xmlns="http://maven.apache.org/POM/4.0.0"><licenses>
          <license><name>The Apache Software License, Version 2.0</name><url>https://www.apache.org/licenses/LICENSE-2.0.txt</url></license>
        </licenses></project>"""
        child_path = self.root / "com.google.guava" / "listenablefuture" / "1.0" / "artifact" / "listenablefuture-1.0.pom"
        parent_path = self.root / "com.google.guava" / "guava-parent" / "26.0-android" / "artifact" / "guava-parent-26.0-android.pom"
        child_path.parent.mkdir(parents=True)
        parent_path.parent.mkdir(parents=True)
        child_path.write_bytes(child)
        parent_path.write_bytes(parent)

        def unexpected_fetch(_: str) -> bytes | None:
            raise AssertionError("cached component and parent POMs must not trigger network access")

        result = inventory.license_metadata(
            "com.google.guava", "listenablefuture", "1.0", self.root,
            fetcher=unexpected_fetch, allow_network=False,
        )
        self.assertEqual(result["status"], "declared")
        self.assertEqual(result["license_origin"], "parent_pom")
        self.assertEqual(result["licenses"][0]["name"], "The Apache Software License, Version 2.0")
        self.assertEqual(result["pom_sha256"], inventory.sha256_bytes(child))
        self.assertEqual(result["license_parent"]["coordinate"], "com.google.guava:guava-parent:26.0-android")
        self.assertEqual(result["license_parent"]["pom_sha256"], inventory.sha256_bytes(parent))
        self.assertEqual(result["license_parent"]["metadata_source"], "local_gradle_metadata_cache")

    def test_parent_without_license_or_cached_metadata_remains_pending(self) -> None:
        child = b"""<project xmlns="http://maven.apache.org/POM/4.0.0">
          <parent><groupId>example.group</groupId><artifactId>parent</artifactId><version>2</version></parent>
        </project>"""
        path = self.root / "example.group" / "child" / "1" / "artifact" / "child-1.pom"
        path.parent.mkdir(parents=True)
        path.write_bytes(child)
        result = inventory.license_metadata(
            "example.group", "child", "1", self.root,
            fetcher=lambda _: None, allow_network=False,
        )
        self.assertEqual(result["status"], "no_license_declared")
        self.assertEqual(result["license_origin"], "parent_pom_unavailable")
        self.assertEqual(result["parent_coordinate"], "example.group:parent:2")

    def test_parent_coordinate_rejects_path_segments(self) -> None:
        pom = b"""<project xmlns="http://maven.apache.org/POM/4.0.0">
          <parent><groupId>../private</groupId><artifactId>parent</artifactId><version>1</version></parent>
        </project>"""
        self.assertIsNone(inventory._pom_parent_coordinate(pom))

    def test_gradle_environment_is_allowlisted_and_omits_signing_or_provider_secrets(self) -> None:
        environment = {
            "PATH": "/usr/bin",
            "HOME": "/home/reviewer",
            "JAVA_HOME": "/jdk",
            "ANDROID_HOME": "/sdk",
            "ANDROID_KEYSTORE_PASSWORD": "private",
            "AWS_SECRET_ACCESS_KEY": "private",
            "HTTP_PROXY": "http://proxy.invalid",
            "DYLD_INSERT_LIBRARIES": "/tmp/inject.dylib",
        }
        with mock.patch.dict("os.environ", environment, clear=True):
            filtered = inventory._gradle_environment()
        self.assertEqual({"PATH", "HOME", "JAVA_HOME", "ANDROID_HOME"}, set(filtered))

    def test_public_pom_fetcher_disallows_redirects(self) -> None:
        handler = inventory._NoCrossHostRedirect()
        self.assertIsNone(handler.redirect_request(None, None, 302, "Found", {}, "https://127.0.0.1/private"))

    def test_input_hashes_bind_dependency_locks_and_verification_metadata(self) -> None:
        inputs = inventory._input_hashes()
        for relative in (
            "mobile/android/app/gradle.lockfile",
            "mobile/android/settings-gradle.lockfile",
            "mobile/android/gradle/verification-metadata.xml",
        ):
            self.assertIn(relative, inputs)
            self.assertRegex(inputs[relative], r"^[0-9a-f]{64}$")


if __name__ == "__main__":
    unittest.main()
