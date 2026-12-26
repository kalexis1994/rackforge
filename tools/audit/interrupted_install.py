"""Stop an isolated Store child during extraction and retry with local packages."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import time
import zipfile

from distribution import ROOT, embedded_packages, inventory, release_pins


def verified_packages(packages, pins):
    records, _ = inventory(packages, pins)
    return {item["id"]: item for item in records}


def check_install(store, item, archive):
    identity, version = item["id"], item["version"]
    record = store / "records" / identity / f"{version}.json"
    if json.loads(record.read_bytes())["artifact_sha256"] != item["sha256"]:
        raise ValueError(f"record differs for {identity}")
    root = store / "packages" / identity / version
    with zipfile.ZipFile(archive) as package:
        for entry in package.infolist():
            if not entry.is_dir() and (root / entry.filename).read_bytes() != package.read(entry):
                raise ValueError(f"payload differs for {identity} {entry.filename}")


def interrupt(command, store):
    with subprocess.Popen(command, stdout=subprocess.DEVNULL) as child:
        try:
            deadline = time.monotonic() + 90
            while child.poll() is None and time.monotonic() < deadline:
                for stage in store.glob(f".install-local-{child.pid}-*"):
                    if any(path.is_file() for path in stage.rglob("*")):
                        child.kill()
                        child.wait(timeout=15)
                        if child.returncode:
                            return
                time.sleep(0.002)
            raise RuntimeError("no interruption observed during extraction")
        finally:
            if child.poll() is None:
                child.kill()


def rehearse(args, root):
    pins = release_pins((ROOT / "tools/fetch-official-plugins.py").read_bytes())
    old_pins = release_pins(args.previous_pins.read_bytes())
    previous = list(embedded_packages(args.previous_exe.read_bytes()))
    old = verified_packages(previous, old_pins)
    current = [p.read_bytes() for p in args.packages.rglob("*.rfplugin")]
    new = verified_packages(current, pins)
    if args.export_previous:
        args.export_previous.mkdir()
        for blob in previous:
            digest = hashlib.sha256(blob).hexdigest()
            (args.export_previous / f"{digest}.rfplugin").write_bytes(blob)
    store = root / "plugin-store"
    release = root / "release"
    candidate = root / "candidate"
    release.mkdir()
    candidate.mkdir()
    # The audit has already verified identity, digest, paths and resources.
    data = {hashlib.sha256(blob).hexdigest(): blob for blob in previous + current}
    sample = {"RF-Concert-Grand.rfplugin": "org.rackforge.concert-grand",
              "RF-Organ.rfplugin": "org.rackforge.organ"}
    for name, identity in sample.items():
        (release / name).write_bytes(data[old[identity]["sha256"]])
        (candidate / name).write_bytes(data[new[identity]["sha256"]])
    command = [args.store.resolve(), "install-bundle", release, root]
    subprocess.run(command, check=True)
    subprocess.run([command[0], "disable", "org.rackforge.organ", store], check=True)
    activation = (store / "activation.json").read_bytes()
    command[2] = candidate
    interrupt(command, store)
    for name, identity in sample.items():
        check_install(store, old[identity], release / name)
    subprocess.run(command, check=True)
    for name, identity in sample.items():
        check_install(store, new[identity], candidate / name)
    if (store / "activation.json").read_bytes() != activation:
        raise ValueError("activation changed during recovery")
    print("Previous packages survived interruption. Offline retry matched both candidates.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--export-previous", type=Path,
                        help="write verified archives into a new directory for Desktop tests")
    for arg in ("store", "previous-exe", "previous-pins", "packages"):
        parser.add_argument("--" + arg, type=Path, required=True)
    with tempfile.TemporaryDirectory(prefix="rackforge-rehearsal-") as directory:
        rehearse(parser.parse_args(), Path(directory))
