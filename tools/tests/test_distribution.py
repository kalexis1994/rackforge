import hashlib
import io
import json
from pathlib import Path
import tarfile
import tempfile
import unittest
import zipfile

from tools.audit.distribution import (
    archived_packages, controller_report, embedded_packages, inventory, release_pins, verify_controller,
)


def fixture(parameter="level", include_resource=True, layout="instrument", tiers=(), capture=()):
    output = io.BytesIO()
    with zipfile.ZipFile(output, "w") as archive:
        archive.writestr("rackforge-plugin.toml", """
id = "test"
version = "1.0.0"
kind = "instrument"
api = { major = 1, minor = 0 }
resources = [{ id = "sample", required = true, package_path = "sample.bin" }]
[component]
abi = "wasm-v1"
runtime_descriptor = "runtime.json"
parameter_schema = "parameters.json"
preset_catalog = "presets.json"
""")
        archive.writestr("runtime.json", '{"id":"test","version":"1.0.0"}')
        archive.writestr("parameters.json", '{"parameters":[{"id":"level"}]}')
        archive.writestr("presets.json", '{"presets":[{"id":"first"}]}')
        archive.writestr("metadata/small.json", json.dumps({
            "home": {"layout": layout, "sections": [{"title": "Tone"}]},
            "actions": [{"id": "boost", "capture": capture, "cases": [{"target": {"parameter": parameter}}]}],
        }))
        for tier in tiers:
            archive.writestr(f"branding/symbol-{tier}.svg", "<svg/>")
        if include_resource:
            archive.writestr("sample.bin", b"test")
        archive.comment = b"fixture"
    data = output.getvalue()
    digest = hashlib.sha256(data).hexdigest()
    return data, {digest: {"plugin_id": "test", "version": "1.0.0",
                          "required": ["runtime.json"], "sha256": digest}}


class DistributionTests(unittest.TestCase):
    def test_archive_formats_produce_identical_package_bytes(self):
        data, _ = fixture()
        with tempfile.TemporaryDirectory() as directory:
            apk = Path(directory) / "app.apk"
            bundle = Path(directory) / "bundle.tar.gz"
            with zipfile.ZipFile(apk, "w") as archive:
                archive.writestr("assets/plugins/test.rfplugin", data)
            with tarfile.open(bundle, "w:gz") as archive:
                entry = tarfile.TarInfo("plugins/test.rfplugin")
                entry.size = len(data)
                archive.addfile(entry, io.BytesIO(data))
            for source in [apk, bundle]:
                self.assertEqual(list(archived_packages(source)), [data])

    def test_refuses_tar_links(self):
        with tempfile.TemporaryDirectory() as directory:
            bundle = Path(directory) / "bundle.tar.gz"
            with tarfile.open(bundle, "w:gz") as archive:
                entry = tarfile.TarInfo("test.rfplugin")
                entry.type = tarfile.SYMTYPE
                entry.linkname = "../other"
                archive.addfile(entry)
            with self.assertRaises(ValueError):
                list(archived_packages(bundle))

    def test_reads_exact_bytes_between_unrelated_signatures(self):
        data, pins = fixture()
        packages = embedded_packages(b"MZPK\x05\x06" + data + b"tailPK\x05\x06")
        records, _ = inventory(packages, pins)
        self.assertEqual(records[0]["sections"], ["Tone"])
        self.assertEqual(records[0]["programs"], ["first"])
        self.assertEqual(records[0]["actions"], ["boost"])

    def test_requires_every_package_exactly_once(self):
        data, pins = fixture()
        for contents in ([], [data, data], [data[:-1]], [data + b"extra"]):
            with self.subTest(length=len(contents)), self.assertRaises(ValueError):
                inventory(contents, pins)

    def test_rejects_unknown_nested_action_target_and_missing_resource(self):
        for data, pins in (
            fixture("absent"), fixture(include_resource=False), fixture(capture=["missing-stop"]),
        ):
            with self.assertRaisesRegex(ValueError, "unknown SMALL parameters|missing resource"):
                inventory([data], pins)

    def test_instrument_home_requirement_is_opt_in_and_checks_all_tiers(self):
        tiers = ("small", "medium", "large")
        for layout, available, message in (
            ("dashboard", tiers, "paged instrument Home"),
            ("instrument", tiers[:-1], "missing optical symbols.*large"),
        ):
            data, pins = fixture(layout=layout, tiers=available)
            inventory([data], pins)
            next(iter(pins.values()))["requires_instrument_home"] = True
            with self.assertRaisesRegex(ValueError, message):
                inventory([data], pins)
        data, pins = fixture(tiers=tiers)
        next(iter(pins.values()))["requires_instrument_home"] = True
        inventory([data], pins)

    def test_pin_source_is_never_executed(self):
        with self.assertRaises(ValueError):
            release_pins("OFFICIAL_PLUGINS = exit()")

    def test_controller_and_manifest_must_match_the_same_build(self):
        manifest = b'id="test"\nversion="1"\nruntime={kind="process-v1"}'
        driver = b"MZ" + manifest
        image = b"MZ" + driver
        verify_controller(image, driver, manifest)
        with self.assertRaises(ValueError):
            verify_controller(image, driver + b"changed", manifest)
        with self.assertRaises(ValueError):
            verify_controller(image, driver, manifest + b"changed")

    def test_reports_action_banks_and_layer_parameters_separately(self):
        data, pins = fixture()
        records, contracts = inventory([data], pins)
        manifest = b"""
id="controller"
version="1"
runtime={kind="process-v1"}
[[surfaces]]
[surfaces.display.mapping.actions.plugins]
test=["boost"]
[surfaces.display.mapping.actions.second_bank]
test=["other"]
[surfaces.display.mapping.layer.plugins]
test=["level","absent"]
"""
        self.assertEqual(controller_report(manifest, records, contracts)["binding_issues"], [
            {"plugin": "test", "group": "second_bank", "missing_actions": ["other"]},
            {"plugin": "test", "group": "plugins", "missing_parameters": ["absent"]},
        ])
