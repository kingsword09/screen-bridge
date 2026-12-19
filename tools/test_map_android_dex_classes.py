from __future__ import annotations

import hashlib
import json
import struct
import tempfile
import unittest
import zipfile
from io import BytesIO
from pathlib import Path

import map_android_dex_classes as mapper


def _uleb(value: int) -> bytes:
    result = bytearray()
    while True:
        byte = value & 0x7F
        value >>= 7
        result.append(byte | (0x80 if value else 0))
        if not value:
            return bytes(result)


def _mutf8(text: str) -> bytes:
    units = text.encode("utf-16le", errors="surrogatepass")
    result = bytearray()
    for offset in range(0, len(units), 2):
        unit = struct.unpack_from("<H", units, offset)[0]
        if 0 < unit < 0x80:
            result.append(unit)
        elif unit < 0x800:
            result.extend((0xC0 | (unit >> 6), 0x80 | (unit & 0x3F)))
        else:
            result.extend((0xE0 | (unit >> 12), 0x80 | ((unit >> 6) & 0x3F), 0x80 | (unit & 0x3F)))
    return bytes(result)


def _dex(classes: list[str], extra_strings: list[str] | None = None, version: bytes = b"039") -> bytes:
    strings = sorted(set(classes + (extra_strings or [])))
    string_index = {value: index for index, value in enumerate(strings)}
    string_offset = 112
    type_offset = string_offset + len(strings) * 4
    class_offset = type_offset + len(classes) * 4
    data_offset = class_offset + len(classes) * 32
    output = bytearray(data_offset)
    string_data_offsets = []
    for value in strings:
        string_data_offsets.append(len(output))
        text = _mutf8(value)
        utf16_length = len(value.encode("utf-16le", errors="surrogatepass")) // 2
        output.extend(_uleb(utf16_length) + text + b"\0")
    file_size = len(output)
    output[:8] = b"dex\n" + version + b"\0"
    struct.pack_into("<III", output, 32, file_size, 112, 0x12345678)
    struct.pack_into("<II", output, 56, len(strings), string_offset)
    struct.pack_into("<II", output, 64, len(classes), type_offset)
    struct.pack_into("<II", output, 96, len(classes), class_offset)
    struct.pack_into("<II", output, 104, file_size - data_offset, data_offset)
    for index, offset in enumerate(string_data_offsets):
        struct.pack_into("<I", output, string_offset + index * 4, offset)
    for index, class_name in enumerate(classes):
        struct.pack_into("<I", output, type_offset + index * 4, string_index[class_name])
        struct.pack_into("<IIIIIIII", output, class_offset + index * 32, index, 1, 0xFFFFFFFF, 0, 0xFFFFFFFF, 0, 0, 0)
    return bytes(output)


def _zip_bytes(entries: dict[str, bytes]) -> bytes:
    output = BytesIO()
    with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, content in entries.items():
            archive.writestr(name, content)
    return output.getvalue()


def _class_file(internal_name: str, source_file: str) -> bytes:
    def utf8(value: str) -> bytes:
        content = value.encode("utf-8")
        return b"\x01" + struct.pack(">H", len(content)) + content

    constant_pool = b"".join((
        utf8(internal_name),
        b"\x07" + struct.pack(">H", 1),
        utf8("SourceFile"),
        utf8(source_file),
    ))
    return (
        b"\xCA\xFE\xBA\xBE" + struct.pack(">HHH", 0, 52, 5) + constant_pool
        + struct.pack(">HHHH", 0x0021, 2, 0, 0)
        + struct.pack(">HH", 0, 0)
        + struct.pack(">HHIH", 1, 3, 2, 4)
    )


class DexParserTests(unittest.TestCase):
    def test_reads_multibyte_descriptors_and_modified_utf8_strings(self) -> None:
        decoded, units = mapper._decode_mutf8(_mutf8("embedded\0null") + b"\0")
        self.assertEqual(decoded, "embedded\0null")
        self.assertEqual(units, len("embedded\0null".encode("utf-16le")) // 2)
        data = _dex(["Lpkg/猫/😀;"])
        self.assertEqual(mapper.parse_dex_classes(data), ["Lpkg/猫/😀;"])

    def test_rejects_unknown_version_and_truncated_tables(self) -> None:
        with self.assertRaisesRegex(mapper.InventoryError, "dex_version_unsupported"):
            mapper.parse_dex_classes(_dex(["Lpkg/A;"], version=b"041"))
        data = bytearray(_dex(["Lpkg/A;"]))
        struct.pack_into("<I", data, 60, len(data) - 2)
        with self.assertRaisesRegex(mapper.InventoryError, "dex_string_table_invalid"):
            mapper.parse_dex_classes(bytes(data))

    def test_rejects_bad_descriptor_and_duplicate_class_definition(self) -> None:
        with self.assertRaisesRegex(mapper.InventoryError, "dex_class_descriptor_invalid"):
            mapper.parse_dex_classes(_dex(["Ljava//lang/String;"]))
        data = bytearray(_dex(["Lpkg/A;", "Lpkg/B;"]))
        class_offset = struct.unpack_from("<I", data, 100)[0]
        struct.pack_into("<I", data, class_offset + 32, 0)
        with self.assertRaisesRegex(mapper.InventoryError, "dex_class_descriptor_duplicate"):
            mapper.parse_dex_classes(bytes(data))

    def test_reads_classfile_name_and_sourcefile_attribute(self) -> None:
        self.assertEqual(
            mapper._class_file_info(_class_file("app/Main", "MainScreen.kt")),
            ("Lapp/Main;", "MainScreen.kt"),
        )
        self.assertEqual(mapper._class_file_info(_class_file("app/Private", "../private.kt")), ("Lapp/Private;", None))
        with self.assertRaisesRegex(mapper.InventoryError, "project_class_file_invalid"):
            mapper._class_file_info(b"not a Java class")


class AttributionTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temporary = tempfile.TemporaryDirectory()
        self.root = Path(self.temporary.name)
        self.cache = self.root / "cache"
        self.output = self.root / "apk"
        self.inventory_path = self.root / "runtime.json"
        self.project_build_dir = self.root / "empty-app-build"
        self.output.mkdir()
        self.cache.mkdir()
        self.project_build_dir.mkdir()

    def tearDown(self) -> None:
        self.temporary.cleanup()

    def _write_inventory(self, artifact: bytes, artifact_name: str = "sample-1.0.0.aar") -> Path:
        coordinate = "org.example:sample:1.0.0"
        digest = hashlib.sha256(artifact).hexdigest()
        artifact_path = self.cache / "org.example" / "sample" / "1.0.0" / "abc123" / artifact_name
        artifact_path.parent.mkdir(parents=True, exist_ok=True)
        artifact_path.write_bytes(artifact)
        payload = {
            "schema": "screenbridge.android-gradle-runtime-dependency-inventory",
            "resolution_inputs_sha256": {
                relative: hashlib.sha256((mapper.ROOT / relative).read_bytes()).hexdigest()
                for relative in mapper.ANDROID_INPUTS
            },
            "scope": {"configurations": ["controllerReleaseRuntimeClasspath", "agentReleaseRuntimeClasspath"]},
            "components": [{"group": "org.example", "name": "sample", "version": "1.0.0", "license_metadata": {"status": "declared"}}],
            "artifacts": [{
                "configuration": "controllerReleaseRuntimeClasspath",
                "group": "org.example", "name": "sample", "version": "1.0.0",
                "artifact": artifact_name, "bytes": len(artifact), "sha256": digest,
            }],
        }
        self.inventory_path.write_text(json.dumps(payload), encoding="utf-8")
        return artifact_path

    def _write_apk(self, entries: dict[str, bytes]) -> Path:
        path = self.output / "controller.apk"
        path.write_bytes(_zip_bytes(entries))
        return path

    def _create_report(self, role: str, build_type: str, apk: Path) -> dict:
        return mapper.create_report(role, build_type, apk, self.inventory_path, self.cache, self.project_build_dir)

    def _write_project_class(self, role: str, build_type: str, compiler: str, relative: str, source_file: str) -> Path:
        variant = role + build_type.title()
        task_variant = role.title() + build_type.title()
        if compiler == "kotlin":
            root = self.project_build_dir / "intermediates" / "built_in_kotlinc" / variant / f"compile{task_variant}Kotlin" / "classes"
        else:
            root = self.project_build_dir / "intermediates" / "javac" / variant / f"compile{task_variant}JavaWithJavac" / "classes"
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(_class_file(relative[:-6], source_file))
        return path

    def test_maps_gradle_and_project_classes_and_leaves_unknown_class_unattributed(self) -> None:
        jar = _zip_bytes({"org/example/Library.class": b"compiled-class-placeholder"})
        aar = _zip_bytes({"classes.jar": jar, "AndroidManifest.xml": b"<manifest/>"})
        self._write_inventory(aar)
        project_class = self._write_project_class("controller", "release", "kotlin", "app/Main.class", "MainScreen.kt")
        apk = self._write_apk({"classes.dex": _dex(["Lorg/example/Library;", "Lapp/Main;", "Lapp/Generated;"])})
        report = self._create_report("controller", "release", apk)
        self.assertEqual(report["class_counts"], {
            "defined_classes": 3,
            "unique_gradle_class_name_matches": 1,
            "unique_project_compile_class_name_matches": 1,
            "ambiguous_class_name_matches": 0,
            "unattributed": 1,
        })
        self.assertEqual(report["gradle_artifact_cache"]["sha256_verified_against_inventory"], 1)
        self.assertEqual(report["matched_components"][0]["coordinate"], "org.example:sample:1.0.0")
        project_attribution = next(row for row in report["class_attributions"] if row["descriptor"] == "Lapp/Main;")
        self.assertEqual(project_attribution["source_file"], "MainScreen.kt")
        self.assertEqual(project_attribution["class_file_sha256"], hashlib.sha256(project_class.read_bytes()).hexdigest())
        self.assertEqual(report["project_compile_outputs"][0]["matched_dex_class_count"], 1)
        self.assertFalse(report["scope"]["bytecode_or_source_equivalence_verified"])
        self.assertEqual(report["build_type"], "release")

    def test_reads_multidex_and_jar_runtime_artifact(self) -> None:
        jar = _zip_bytes({"org/example/JarClass.class": b"class"})
        self._write_inventory(jar, "sample-1.0.0.jar")
        apk = self._write_apk({
            "classes.dex": _dex(["Lorg/example/JarClass;"]),
            "classes2.dex": _dex(["Lapp/Extra;"]),
        })
        report = self._create_report("controller", "debug", apk)
        self.assertEqual([row["path"] for row in report["dex_files"]], ["classes.dex", "classes2.dex"])
        self.assertEqual(report["class_counts"]["unique_gradle_class_name_matches"], 1)

    def test_rejects_duplicate_class_across_dex_files(self) -> None:
        self._write_inventory(_zip_bytes({"classes.jar": _zip_bytes({"A.class": b"A"})}))
        apk = self._write_apk({"classes.dex": _dex(["LA;"]), "classes2.dex": _dex(["LA;"])})
        with self.assertRaisesRegex(mapper.InventoryError, "apk_dex_duplicate_class"):
            self._create_report("controller", "release", apk)

    def test_rejects_archive_path_traversal_in_dependency(self) -> None:
        jar = _zip_bytes({"../escape.class": b"bad"})
        self._write_inventory(jar, "sample-1.0.0.jar")
        apk = self._write_apk({"classes.dex": _dex(["Lapp/Main;"])})
        with self.assertRaisesRegex(mapper.InventoryError, "dependency_archive_path_invalid"):
            self._create_report("controller", "release", apk)

    def test_hash_mismatched_cache_artifact_is_not_attributed(self) -> None:
        self._write_inventory(_zip_bytes({"classes.jar": _zip_bytes({"org/example/Library.class": b"expected"})}))
        cached = next(self.cache.rglob("sample-1.0.0.aar"))
        cached.write_bytes(_zip_bytes({"classes.jar": _zip_bytes({"org/example/Library.class": b"tampered"})}))
        apk = self._write_apk({"classes.dex": _dex(["Lorg/example/Library;"])})
        report = self._create_report("controller", "release", apk)
        self.assertEqual(report["gradle_artifact_cache"]["not_found_or_hash_mismatched"], 1)
        self.assertEqual(report["class_counts"]["unattributed"], 1)

    def test_rejects_stale_runtime_resolution_inputs(self) -> None:
        artifact = _zip_bytes({"classes.jar": _zip_bytes({"org/example/Library.class": b"class"})})
        self._write_inventory(artifact)
        payload = json.loads(self.inventory_path.read_text(encoding="utf-8"))
        payload["resolution_inputs_sha256"]["Cargo.lock"] = "0" * 64
        self.inventory_path.write_text(json.dumps(payload), encoding="utf-8")
        apk = self._write_apk({"classes.dex": _dex(["Lorg/example/Library;"])})
        with self.assertRaisesRegex(mapper.InventoryError, "runtime_inventory_inputs_changed"):
            self._create_report("controller", "release", apk)

    def test_rejects_conflicting_artifacts_for_one_component_identity(self) -> None:
        self._write_inventory(_zip_bytes({"classes.jar": _zip_bytes({"First.class": b"first"})}))
        second = _zip_bytes({"classes.jar": _zip_bytes({"Second.class": b"second"})})
        second_path = self.cache / "org.example" / "sample" / "1.0.0" / "other" / "sample-alt-1.0.0.aar"
        second_path.parent.mkdir(parents=True)
        second_path.write_bytes(second)
        payload = json.loads(self.inventory_path.read_text(encoding="utf-8"))
        payload["artifacts"].append({
            "configuration": "controllerReleaseRuntimeClasspath",
            "group": "org.example", "name": "sample", "version": "1.0.0",
            "artifact": "sample-alt-1.0.0.aar", "bytes": len(second),
            "sha256": hashlib.sha256(second).hexdigest(),
        })
        self.inventory_path.write_text(json.dumps(payload), encoding="utf-8")
        apk = self._write_apk({"classes.dex": _dex(["LFirst;"])})
        with self.assertRaisesRegex(mapper.InventoryError, "runtime_inventory_component_has_multiple_artifacts"):
            self._create_report("controller", "release", apk)


if __name__ == "__main__":
    unittest.main()
