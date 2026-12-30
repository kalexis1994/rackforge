"""Inspect Standard distribution packages offline without executing the host."""

import argparse
import ast
import hashlib
import io
import json
from pathlib import Path
import re
import struct
import subprocess
import sys
import tarfile
import tomllib
import zipfile


ROOT = Path(__file__).resolve().parents[2]
ACTION_GROUPS = ("plugins", "second_bank", "alternate_plugins")
TIERS = ("small", "medium", "large")
MAX_PACKAGE_BYTES = 512 * 1024 * 1024


def release_pins(source, target="windows-x86_64"):
    """Read even historical pin tables without executing the build script."""
    table = next((node.value for node in ast.parse(source).body
                  if isinstance(node, ast.Assign)
                  and getattr(node.targets[0], "id", None) == "OFFICIAL_PLUGINS"), None)
    if table is None:
        raise ValueError("missing OFFICIAL_PLUGINS")
    entries = ast.literal_eval(table)
    pins = {entry["sha256"]: entry for entry in entries}
    if not pins or len(pins) != len(entries) or len({p["plugin_id"] for p in entries}) != len(entries):
        raise ValueError("empty or duplicate release pins")
    selected = {}
    for digest, pin in pins.items():
        if "native_binaries" not in pin or target in pin["native_binaries"]:
            selected[digest] = pin
        elif "portable_asset" in pin:
            variant = dict(pin, sha256=pin["portable_sha256"], filename=pin["portable_asset"],
                           required=(*pin["required"], "component.wasm"))
            del variant["native_binaries"]
            if variant["sha256"] in pins or variant["sha256"] in selected:
                raise ValueError("duplicate portable checksum")
            selected[variant["sha256"]] = variant
    return selected


def embedded_packages(image):
    """Locate complete, ordinary ZIPs embedded by include_bytes!, ignoring incidental signatures."""
    for match in re.finditer(b"PK\x05\x06", image):
        pos = match.start()
        if pos + 22 > len(image):
            continue
        size, offset, comment = struct.unpack_from("<IIH", image, pos + 12)
        start, end = pos - size - offset, pos + 22 + comment
        if start < 0 or end > len(image) or image[start:start+4] != b"PK\x03\x04":
            continue
        if image[pos-size:pos-size+4] != b"PK\x01\x02":
            continue
        content = image[start:end]
        with zipfile.ZipFile(io.BytesIO(content)) as archive:
            if "rackforge-plugin.toml" in archive.namelist():
                yield content


def archived_packages(path):
    """Read the installed package set without extracting executables or following links."""
    if path.suffix == ".apk":
        with zipfile.ZipFile(path) as archive:
            for entry in archive.infolist():
                if entry.filename.lower().endswith(".rfplugin"):
                    if entry.file_size > MAX_PACKAGE_BYTES:
                        raise ValueError(f"oversize package: {entry.filename}")
                    yield archive.read(entry)
    else:
        with tarfile.open(path, "r|gz") as archive:
            for entry in archive:
                if entry.name.lower().endswith(".rfplugin"):
                    if not entry.isfile() or not 0 < entry.size <= MAX_PACKAGE_BYTES:
                        raise ValueError(f"invalid package entry: {entry.name}")
                    with archive.extractfile(entry) as stream:
                        yield stream.read()


def parameter_references(value):
    if isinstance(value, list):
        for item in value:
            yield from parameter_references(item)
    elif isinstance(value, dict):
        for key, item in value.items():
            if key in ("parameter", "selector") and isinstance(item, str):
                yield item
            if key == "capture" and isinstance(item, list):
                yield from (target for target in item if isinstance(target, str))
            yield from parameter_references(item)


def read_text(archive, name, limit=4 * 1024 * 1024):
    if archive.getinfo(name).file_size > limit:
        raise ValueError(f"oversize metadata: {name}")
    return archive.read(name).decode("utf-8")


def inspect_package(archive, pin):
    names = set(archive.namelist())
    if len(names) != len(archive.infolist()):
        raise ValueError("duplicate ZIP entry")
    missing = set(pin["required"]) - names
    if missing:
        raise ValueError(f"missing files: {sorted(missing)}")
    manifest = tomllib.loads(read_text(archive, "rackforge-plugin.toml"))
    if binaries := pin.get("native_binaries"):
        if manifest.get("binaries") != binaries or not set(binaries.values()) <= names:
            raise ValueError(f"{pin['plugin_id']}: unexpected native binaries")
        # Native builds publish offline copies of the ABI metadata for inspection.
        component = {
            "abi": "native",
            "runtime_descriptor": "metadata/runtime.json",
            "parameter_schema": "metadata/parameters.json",
            "preset_catalog": "metadata/presets.json",
        }
    else:
        component = manifest["component"]
    runtime = json.loads(read_text(archive, component["runtime_descriptor"]))
    plugin_id = pin["plugin_id"]
    for identity in (manifest, runtime):
        if identity["id"] != plugin_id or identity["version"] != pin["version"]:
            raise ValueError(f"unexpected identity for {plugin_id}")
    required = [r for r in manifest.get("resources", []) if r.get("required")]
    for resource in required:
        if resource.get("package_path") and resource["package_path"] not in names:
            raise ValueError(f"{plugin_id}: missing resource {resource['id']}")
    parameters = json.loads(read_text(archive, component["parameter_schema"]))
    programs = json.loads(read_text(archive, component["preset_catalog"]))
    interface = (read_text(archive, "metadata/small.json", 65536)
                 if "metadata/small.json" in names else None)
    small = json.loads(interface) if interface is not None else {}
    refs = set(parameter_references(small)) | set(small.get("live_parameters", []))
    unknown = refs - {item["id"] for item in parameters.get("parameters", [])}
    if unknown:
        raise ValueError(f"{plugin_id}: unknown SMALL parameters {sorted(unknown)}")
    symbols = {}
    for tier in TIERS:
        name = f"branding/symbol-{tier}.svg"
        if name in names:
            symbols[tier] = read_text(archive, name, 65536)
    api = [manifest["api"]["major"], manifest["api"]["minor"]]
    home = small.get("home", {})
    if pin.get("requires_instrument_home"):
        if home.get("layout") != "instrument" or not home.get("sections"):
            raise ValueError(f"{plugin_id}: expected a paged instrument Home")
        missing_tiers = [tier for tier in TIERS if not symbols.get(tier, "").strip()]
        if missing_tiers:
            raise ValueError(f"{plugin_id}: missing optical symbols {missing_tiers}")
    record = {
        "id": plugin_id, "version": pin["version"], "sha256": pin["sha256"],
        "api": api, "kind": manifest["kind"], "component": component["abi"],
        "native_files": sorted(binaries.values()) if binaries else sorted(
            n for n in names if n.startswith("native/") and not n.endswith("/")),
        "required_resources": required,
        "programs": [item["id"] for item in programs.get("presets", [])],
        "home": home.get("layout"), "sections": [s["title"] for s in home.get("sections", [])],
        "actions": [a["id"] for a in small.get("actions", [])], "symbols": list(symbols),
    }
    contract = {
        "id": plugin_id, "api": api, "parameters": parameters, "programs": programs,
        "symbols": [symbols.get(t) for t in TIERS], "interface": interface,
    }
    return record, contract


def inventory(packages, pins):
    remaining = pins.copy()
    records, contracts = [], []
    for content in packages:
        digest = hashlib.sha256(content).hexdigest()
        pin = remaining.pop(digest, None)
        if pin is None:
            raise ValueError(f"unexpected or duplicate package: {digest}")
        with zipfile.ZipFile(io.BytesIO(content)) as archive:
            record, contract = inspect_package(archive, pin)
        records.append(record)
        contracts.append(contract)
    if remaining:
        raise ValueError(f"missing packages: {sorted(p['plugin_id'] for p in remaining.values())}")
    return sorted(records, key=lambda r: r["id"]), contracts


def verify_controller(image, driver, manifest):
    if not driver.startswith(b"MZ") or driver not in image:
        raise ValueError("built controller driver missing from Desktop")
    if manifest not in driver:
        raise ValueError("controller manifest differs from the embedded driver")


def controller_report(manifest, records, contracts):
    package = tomllib.loads(manifest.decode())
    plugins = {entry["id"]: entry for entry in records}
    parameters = {entry["id"]: {p["id"] for p in entry["parameters"].get("parameters", [])}
                  for entry in contracts}
    issues = []
    for surface in package["surfaces"]:
        mapping = surface.get("display", {}).get("mapping", {})
        actions = mapping.get("actions", {})
        layer = mapping.get("layer", {})
        for group in ACTION_GROUPS:
            for plugin, bindings in actions.get(group, {}).items():
                if plugin not in plugins:
                    continue
                missing = sorted(set(bindings) - set(plugins[plugin]["actions"]))
                if missing:
                    issues.append({"plugin": plugin, "group": group, "missing_actions": missing})
        for group in ("base_fallbacks", "plugins"):
            for plugin, bindings in layer.get(group, {}).items():
                if plugin not in parameters:
                    continue
                targets = {b if isinstance(b, str) else b["parameter"] for b in bindings}
                missing = sorted(targets - parameters[plugin])
                if missing:
                    issues.append({"plugin": plugin, "group": group, "missing_parameters": missing})
    return {
        "id": package["id"], "version": package["version"],
        "runtime": package["runtime"]["kind"],
        "manifest_sha256": hashlib.sha256(manifest).hexdigest(),
        "binding_issues": issues,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--exe", type=Path)
    source.add_argument("--packages", type=Path)
    source.add_argument("--archive", type=Path, help="Standard APK or tar.gz bundle")
    parser.add_argument("--target", choices=("portable", "windows-x86_64", "linux-aarch64"),
                        help="override the target inferred from the distribution file")
    parser.add_argument("--driver", type=Path)
    parser.add_argument("--controller-manifest", type=Path)
    parser.add_argument("--strict-bindings", action="store_true")
    parser.add_argument("--pins", type=Path, default=ROOT / "tools/fetch-official-plugins.py")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.driver and not (args.exe and args.controller_manifest):
        parser.error("controller verification needs --exe, --driver and --controller-manifest")
    if args.strict_bindings and not args.controller_manifest:
        parser.error("--strict-bindings needs --controller-manifest")
    target = "windows-x86_64" if args.exe else "portable"
    if args.archive and args.archive.name == "RackForge-RaspberryPi-arm64.tar.gz":
        target = "linux-aarch64"
    pins = release_pins(args.pins.read_bytes(), args.target or target)
    report = {"schema": 1, "edition": "standard", "pins_sha256": hashlib.sha256(args.pins.read_bytes()).hexdigest()}
    if args.exe:
        image = args.exe.read_bytes()
        if not image.startswith(b"MZ"):
            raise ValueError("expected Windows executable")
        report.update(source="embedded", exe_sha256=hashlib.sha256(image).hexdigest())
        packages = embedded_packages(image)
    elif args.archive:
        with args.archive.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        report.update(source="archive", archive=args.archive.name, archive_sha256=digest)
        packages = archived_packages(args.archive)
    else:
        report.update(source="staged")
        packages = (p.read_bytes() for p in sorted(args.packages.rglob("*.rfplugin")))
    report["plugins"], contracts = inventory(packages, pins)
    if args.controller_manifest:
        manifest = args.controller_manifest.read_bytes()
        controller = controller_report(manifest, report["plugins"], contracts)
        if args.driver:
            driver = args.driver.read_bytes()
            verify_controller(image, driver, manifest)
            controller["driver_sha256"] = hashlib.sha256(driver).hexdigest()
        report["controller"] = controller
        if args.strict_bindings and not controller["binding_issues"]:
            for surface in tomllib.loads(manifest.decode())["surfaces"]:
                layout = surface.get("display", {}).get("mapping", {}).get("actions", {})
                for contract in contracts:
                    if any(contract["id"] in layout.get(group, {}) for group in ACTION_GROUPS):
                        contract.setdefault("layouts", []).append(layout)
    subprocess.run(
        ["cargo", "run", "--offline", "--locked", "--quiet", "-p", "rackforge-surface-runtime",
         "--example", "check_distribution_metadata"],
        input=json.dumps(contracts).encode(), cwd=ROOT, check=True,
    )
    args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    issues = report.get("controller", {}).get("binding_issues", [])
    for issue in issues:
        print("Controller mapping mismatch:", issue, file=sys.stderr)
    if issues and args.strict_bindings:
        raise ValueError(f"{len(issues)} incompatible controller binding groups")
    print(f"Verified {len(contracts)} {report['source']} packages. Report: {args.output}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, tarfile.TarError, zipfile.BadZipFile, subprocess.CalledProcessError) as error:
        sys.exit(f"Distribution audit failed: {error}")
