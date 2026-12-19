from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import certificate_rotation as rotation


def completed(argv, *, stdout=b"", returncode=0):
    return subprocess.CompletedProcess(argv, returncode, stdout=stdout, stderr=b"")


class CertificateRotationBoundaryTests(unittest.TestCase):
    def test_safe_status_accepts_only_expected_service_names_and_fields(self) -> None:
        rows = [
            {
                "Service": "coturn",
                "ID": "c" * 64,
                "State": "exited",
                "Name": "private-container-name",
                "Ports": "private-port-mapping",
            }
        ]
        result = rotation._safe_status(completed([], stdout=json.dumps(rows).encode()))
        self.assertEqual([{"service": "coturn", "id": "c" * 64, "state": "exited"}], result)
        self.assertNotIn("private-container-name", json.dumps(result))
        self.assertNotIn("private-port-mapping", json.dumps(result))

    def test_safe_status_rejects_unknown_services_malformed_ids_and_failed_queries(self) -> None:
        for rows, code in (
            ([{"Service": "database", "ID": "d" * 64, "State": "running"}], 0),
            ([{"Service": "caddy", "ID": "", "State": "running"}], 0),
            ({"Service": "caddy"}, 0),
            ([], 1),
        ):
            with self.subTest(rows=rows, code=code):
                with self.assertRaises(rotation.CertificateRotationError):
                    rotation._safe_status(
                        completed([], stdout=json.dumps(rows).encode(), returncode=code)
                    )

    def test_safe_status_accepts_compose_json_lines(self) -> None:
        rows = [
            {"Service": "caddy", "ID": "a" * 64, "State": "running"},
            {"Service": "coturn", "ID": "b" * 64, "State": "running"},
        ]
        encoded = "\n".join(json.dumps(row) for row in rows).encode()
        observed = rotation._safe_status(completed([], stdout=encoded))
        self.assertEqual(["caddy", "coturn"], [item["service"] for item in observed])

    def test_startup_snapshot_returns_only_allowlisted_service_state_and_exit_code(self) -> None:
        rows = [
            {"Service": "caddy", "ID": "a" * 64, "State": "exited", "Labels": "private"},
            {"Service": "coturn", "ID": "b" * 64, "State": "running", "Ports": "private"},
        ]
        with mock.patch.object(
            rotation,
            "_compose",
            return_value=completed([], stdout=json.dumps(rows).encode()),
        ), mock.patch.object(
            rotation,
            "_run",
            side_effect=[
                completed([], stdout=b"exited 1"),
                completed([], stdout=b"running 0"),
            ],
        ):
            statuses = rotation._startup_service_statuses(
                "docker", "test-project", None, None, {}
            )
        self.assertEqual(
            [
                {"service": "caddy", "state": "exited", "exit_code": 1},
                {"service": "coturn", "state": "running", "exit_code": 0},
            ],
            statuses,
        )
        rendered = json.dumps(statuses)
        self.assertNotIn("private", rendered)
        self.assertNotIn("a" * 64, rendered)

    def test_startup_snapshot_omits_untrusted_inspect_text(self) -> None:
        rows = [{"Service": "caddy", "ID": "a" * 64, "State": "exited"}]
        with mock.patch.object(
            rotation,
            "_compose",
            return_value=completed([], stdout=json.dumps(rows).encode()),
        ), mock.patch.object(
            rotation,
            "_run",
            return_value=completed([], stdout=b"exited error=/private/path secret=do-not-print"),
        ):
            statuses = rotation._startup_service_statuses(
                "docker", "test-project", None, None, {}
            )
        self.assertEqual([], statuses)

    def test_internal_stack_rejects_published_ports_noninternal_network_and_root_service(self) -> None:
        valid = {
            "services": {
                "signaling": {"user": "10001:10001"},
                "caddy": {"user": "501:20"},
                "coturn": {"user": "501:20"},
                "probe": {"user": "501:20"},
            },
            "networks": {"isolated": {"internal": True}},
        }
        cases = []
        cases.append(json.loads(json.dumps(valid)))
        cases[-1]["services"]["caddy"]["ports"] = [{"target": 8443}]
        cases.append(json.loads(json.dumps(valid)))
        cases[-1]["networks"]["isolated"]["internal"] = False
        cases.append(json.loads(json.dumps(valid)))
        cases[-1]["services"]["coturn"]["user"] = "0:0"
        for invalid in cases:
            with self.subTest(invalid=invalid):
                with mock.patch.object(
                    rotation,
                    "_compose",
                    return_value=completed([], stdout=json.dumps(invalid).encode()),
                ):
                    with self.assertRaises(rotation.CertificateRotationError):
                        rotation._compose_config_check(
                            "docker", "test-project", None, None, {}
                        )

    def test_internal_stack_accepts_isolated_unpublished_nonroot_services(self) -> None:
        valid = {
            "services": {
                "signaling": {"user": "10001:10001"},
                "caddy": {"user": "501:20"},
                "coturn": {"user": "501:20", "read_only": True},
                "probe": {"user": "501:20"},
            },
            "networks": {"isolated": {"internal": True}},
        }
        with mock.patch.object(
            rotation,
            "_compose",
            return_value=completed([], stdout=json.dumps(valid).encode()),
        ):
            rotation._compose_config_check("docker", "test-project", None, None, {})

    def test_shallow_probe_import_does_not_require_three_parent_directories(self) -> None:
        source = Path(rotation.__file__).read_text(encoding="utf-8")
        namespace = {"__file__": "/probe/certificate_rotation.py", "__name__": "imported_fixture"}
        exec(compile(source, "/probe/certificate_rotation.py", "exec"), namespace)
        self.assertEqual(Path("/"), namespace["ROOT"])

    def test_generated_coturn_uses_configuration_and_private_readonly_mounts(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            files = rotation._write_stack_files(root, "test-only-secret-never-in-output-123456")
            text = files["compose"].read_text(encoding="utf-8")
            coturn = text.split("  coturn:\n", 1)[1].split("  probe:\n", 1)[0]
            caddy = text.split("  caddy:\n", 1)[1].split("  coturn:\n", 1)[0]
            self.assertIn("command: [-c, /etc/coturn/turnserver.conf]", coturn)
            self.assertNotIn("[-n", coturn)
            self.assertNotIn("cap_drop", coturn)
            self.assertNotIn("cap_drop", caddy)
            self.assertIn("read_only: true", coturn)
            self.assertIn("no-new-privileges", coturn)
            self.assertIn(":ro", coturn)
            self.assertNotIn("ports:", text)
            self.assertIn("internal: true", text)
            self.assertEqual(0o600, files["turn_config"].stat().st_mode & 0o777)
            self.assertEqual(0o600, (root / "start-signal.sh").stat().st_mode & 0o777)

    def test_cleanup_attempts_all_checks_when_down_raises(self) -> None:
        with mock.patch.object(
            rotation, "_compose_run", side_effect=rotation.CertificateRotationError("local_stack_command_failed")
        ) as down, mock.patch.object(
            rotation, "_run", side_effect=[completed([], stdout=b""), completed([], stdout=b"")]
        ) as inspect:
            result = rotation._cleanup_project("docker", "test-project", None, None, {}, attempted_start=True)
        self.assertFalse(result)
        self.assertEqual(1, down.call_count)
        self.assertEqual(2, inspect.call_count)

    def test_context_files_are_removed_if_binary_validation_fails(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            config = Path(directory) / "docker"
            config.mkdir()
            (config / "config.json").write_text("{}")
            with mock.patch.object(rotation, "_docker_context", return_value=("docker", {"DOCKER_CONFIG": str(config)})), mock.patch.object(
                rotation, "_run_rotation_with_context", side_effect=rotation.CertificateRotationError("current_linux_signaling_binary_missing")
            ):
                with self.assertRaises(rotation.CertificateRotationError):
                    rotation.run_rotation(Path("/missing/binary"))
            self.assertFalse(config.exists())


if __name__ == "__main__":
    unittest.main()
