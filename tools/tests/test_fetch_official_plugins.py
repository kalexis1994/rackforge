import importlib.util
import io
import json
import tempfile
import unittest
import zipfile
from unittest import mock
from pathlib import Path
from urllib.error import HTTPError


SCRIPT = Path(__file__).resolve().parents[1] / "fetch-official-plugins.py"
SPEC = importlib.util.spec_from_file_location("fetch_official_plugins", SCRIPT)
MODULE = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(MODULE)

PINS = '''OFFICIAL_PLUGINS = (
    {
        "filename": "RF-106.rfplugin",
        "plugin_id": "org.rackforge.rf-106",
        "version": "0.2.19",
        "url": (
            "https://github.com/kalexis1994/rackforge-plugin-rf-106/"
            "releases/download/v0.2.19/RF-106.rfplugin"
        ),
        "sha256": "aaaa",
    },
    {
        "filename": "RF-7.rfplugin",
        "plugin_id": "org.rackforge.rf7",
        "version": "0.5.1",
        "url": "https://github.com/kalexis1994/RF-7/releases/download/v0.5.1/RF-7.rfplugin",
        "sha256": "bbbb",
    },
)
'''


class DownloadTests(unittest.TestCase):
    def test_gateway_failure_downloads_the_exact_asset_through_the_api(self) -> None:
        releases = "https://api.github.com/repos/rackforge/piano/releases"
        url = "https://github.com/rackforge/piano/releases/download/v1.2.3/Piano.rfplugin"
        asset = {"id": 42, "browser_download_url": url}
        metadata = io.BytesIO(json.dumps({"assets": [asset]}).encode())
        archive = io.BytesIO(b"package bytes")
        archive.headers = {}
        errors = [HTTPError(url, 504, "Gateway Time-out", None, None) for _ in range(3)]
        with tempfile.TemporaryDirectory() as directory, \
             mock.patch.object(MODULE.time, "sleep"), \
             mock.patch.object(MODULE.urllib.request, "urlopen", side_effect=[*errors, metadata, archive]) as fetch:
            destination = Path(directory) / "Piano.rfplugin"
            MODULE.download(url, destination)
            self.assertEqual(destination.read_bytes(), b"package bytes")
            requests = [call.args[0] for call in fetch.call_args_list]
            self.assertEqual([request.full_url for request in requests], [
                url, url, url, f"{releases}/tags/v1.2.3", f"{releases}/assets/42",
            ])
            self.assertEqual(requests[-1].get_header("Accept"), "application/octet-stream")


class RewritePinTests(unittest.TestCase):
    def rewrite(self, plugin_id: str, version: str, url: str, digest: str) -> str:
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "pins.py"
            source.write_text(PINS, encoding="utf-8")
            MODULE.rewrite_pin(source, {"plugin_id": plugin_id}, version, url, digest)
            return source.read_text(encoding="utf-8")

    def test_a_wrapped_url_moves_with_its_version(self) -> None:
        text = self.rewrite(
            "org.rackforge.rf-106",
            "0.2.20",
            "https://github.com/kalexis1994/rackforge-plugin-rf-106/releases/download/v0.2.20/RF-106.rfplugin",
            "cccc",
        )
        self.assertIn('"releases/download/v0.2.20/RF-106.rfplugin"', text)
        self.assertNotIn("v0.2.19", text)
        self.assertIn('"sha256": "cccc"', text)
        # The other pin is left alone.
        self.assertIn('"sha256": "bbbb"', text)

    def test_a_url_on_one_line_moves_too(self) -> None:
        # RF-7's pin was written on one line; the version and digest moved
        # and the URL stayed on the old release.
        text = self.rewrite(
            "org.rackforge.rf7",
            "0.5.2",
            "https://github.com/kalexis1994/RF-7/releases/download/v0.5.2/RF-7.rfplugin",
            "dddd",
        )
        self.assertIn('"version": "0.5.2"', text)
        self.assertIn('"releases/download/v0.5.2/RF-7.rfplugin"', text)
        self.assertNotIn("v0.5.1", text)
        self.assertIn('"sha256": "dddd"', text)
        self.assertIn('"sha256": "aaaa"', text)


class ReleaseAssetTests(unittest.TestCase):
    def test_native_and_portable_checksums_move_together(self):
        pin = next(p for p in MODULE.OFFICIAL_PLUGINS if p.get("portable_asset"))
        repo = pin["url"].split("/releases/")[0]
        base = repo + "/releases/download/v9.8.7/"
        assets = [{"name": name, "browser_download_url": base + name}
                  for name in (pin["filename"], pin["portable_asset"])]
        release = {"tag_name": "v9.8.7", "assets": assets}
        with (
            tempfile.TemporaryDirectory() as folder,
            mock.patch.object(MODULE, "OFFICIAL_PLUGINS", (pin,)),
            mock.patch.object(MODULE, "latest_release", return_value=release),
            mock.patch.object(MODULE, "download"),
            mock.patch.object(MODULE, "validate_contents") as validate,
            mock.patch.object(MODULE, "sha256", side_effect=["native", "wasm"]),
        ):
            source = Path(folder) / "test.py"
            source.write_bytes(SCRIPT.read_bytes())
            MODULE.update_pins(source)
            text = source.read_text(encoding="utf-8")
            self.assertIn('"portable_sha256": "wasm"', text)
            self.assertIn('"sha256": "native"', text)
            self.assertIn("releases/download/v9.8.7/" + pin["filename"], text)
            self.assertNotIn("native_binaries", validate.call_args.args[1])
            self.assertIn("component.wasm", validate.call_args.args[1]["required"])

    def test_native_release_needs_both_declared_binaries(self):
        binaries = {"windows-x86_64": "lib/test.dll", "linux-aarch64": "lib/test.so"}
        plugin = {"plugin_id": "test", "native_binaries": binaries, "required": ()}
        with tempfile.TemporaryDirectory() as directory:
            package = Path(directory) / "Test.rfplugin"
            with zipfile.ZipFile(package, "w") as archive:
                archive.writestr("rackforge-plugin.toml", (
                    'id = "test"\nversion = "1.0"\n[binaries]\n'
                    'windows-x86_64 = "lib/test.dll"\nlinux-aarch64 = "lib/test.so"\n'
                ))
                archive.writestr("metadata/runtime.json", '{"id":"test","version":"1.0"}')
                archive.writestr("lib/test.dll", b"Windows")
            with self.assertRaisesRegex(RuntimeError, "missing lib/test.so"):
                MODULE.validate_contents(package, plugin, "1.0")
            with zipfile.ZipFile(package, "a") as archive:
                archive.writestr("lib/test.so", b"Linux")
            MODULE.validate_contents(package, plugin, "1.0")

    def test_versioned_download_keeps_a_stable_bundle_name(self):
        plugin = {
            "plugin_id": "org.rackforge.example",
            "filename": "Example.rfplugin",
            "release_asset": "Example-{version}.rfplugin",
            "version": "1.0.0",
            "url": "https://github.com/example/synth/releases/download/v1.0.0/Example-1.0.0.rfplugin",
        }
        url = "https://github.com/example/synth/releases/download/v1.1.0/Example-1.1.0.rfplugin"
        release = {
            "tag_name": "v1.1.0",
            "assets": [
                {"name": "Example-1.0.0.rfplugin", "browser_download_url": plugin["url"]},
                {"name": "Example-1.1.0.rfplugin", "browser_download_url": url},
            ],
        }
        with (
            mock.patch.object(MODULE, "OFFICIAL_PLUGINS", (plugin,)),
            mock.patch.object(MODULE, "latest_release", return_value=release),
            mock.patch.object(MODULE, "download") as download,
            mock.patch.object(MODULE, "validate_contents") as validate,
            mock.patch.object(MODULE, "sha256", return_value="digest"),
            mock.patch.object(MODULE, "rewrite_pin") as rewrite,
        ):
            MODULE.update_pins(SCRIPT)
        download.assert_called_once_with(url, mock.ANY)
        staged = download.call_args.args[1]
        self.assertEqual(staged.name, "Example.rfplugin")
        validate.assert_called_once_with(staged, plugin, "1.1.0")
        rewrite.assert_called_once_with(SCRIPT, plugin, "1.1.0", url, "digest")


class DefaultPackageRoutingTests(unittest.TestCase):
    def test_native_package_does_not_reach_portable_builds_or_the_browser(self):
        for flags, expected in [
            ([], False),
            (["--target", "windows-x86_64"], True),
            (["--target", "linux-aarch64"], True),
            (["--browser-demo", "--target", "windows-x86_64"], False),
        ]:
            with self.subTest(flags=flags), tempfile.TemporaryDirectory() as directory:
                args = ["fetch", "--output-directory", directory, *flags]
                with mock.patch.object(MODULE, "fetch") as fetch, mock.patch("sys.argv", args):
                    MODULE.main()
                names = [call.args[1]["filename"] for call in fetch.call_args_list]
                self.assertEqual(names.count("RF-FM1.rfplugin"), int(expected))
                self.assertEqual(names.count("RF-FM1-Portable.rfplugin"), int(not expected))
                self.assertEqual(names.count("RF-8.rfplugin"), 1)

    def test_default_is_carried_once_outside_the_other_packages(self):
        default = {"filename": "Piano.rfplugin", "plugin_id": "piano", "default": True}
        other = {"filename": "Other.rfplugin", "plugin_id": "other", "browser_demo": False}
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "official"
            extracted = Path(directory) / "plugins"
            with mock.patch.object(MODULE, "OFFICIAL_PLUGINS", (default, other)), \
                 mock.patch.object(MODULE, "fetch") as fetch, \
                 mock.patch.object(MODULE, "extract") as extract, \
                 mock.patch("sys.argv", ["fetch", "--output-directory", str(output),
                                         "--extract-directory", str(extracted)]):
                MODULE.main()
            self.assertEqual(fetch.call_args_list, [mock.call(output.parent, default), mock.call(output, other)])
            self.assertEqual(extract.call_args_list, [mock.call(output.parent, extracted, default), mock.call(output, extracted, other)])

    def test_browser_demo_skips_packages_installed_separately(self):
        default = {"filename": "Piano.rfplugin", "plugin_id": "piano", "default": True}
        other = {"filename": "Other.rfplugin", "plugin_id": "other"}
        soundfont = {"filename": "SoundFont.rfplugin", "plugin_id": "soundfont", "browser_demo": False}
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "official"
            with mock.patch.object(MODULE, "OFFICIAL_PLUGINS", (default, other, soundfont)), \
                 mock.patch.object(MODULE, "fetch") as fetch, \
                 mock.patch("sys.argv", ["fetch", "--output-directory", str(output), "--browser-demo"]):
                MODULE.main()
            self.assertEqual(fetch.call_args_list, [mock.call(output.parent, default), mock.call(output, other)])

    def test_a_single_plugin_can_be_fetched_for_host_contract_tests(self):
        selected = {"filename": "Selected.rfplugin", "plugin_id": "selected"}
        other = {"filename": "Other.rfplugin", "plugin_id": "other"}
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "official"
            with mock.patch.object(MODULE, "OFFICIAL_PLUGINS", (selected, other)), \
                 mock.patch.object(MODULE, "fetch") as fetch, \
                 mock.patch("sys.argv", ["fetch", "--output-directory", str(output), "--plugin-id", "selected"]):
                MODULE.main()
            fetch.assert_called_once_with(output, selected)


if __name__ == "__main__":
    unittest.main()
