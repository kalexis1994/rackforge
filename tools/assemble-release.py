"""Assemble a RackForge release from the artifacts of one 'Build main artifacts' run.

    python tools/assemble-release.py <run-id> <tag> <notes.md> [--notes-header] [--publish]

Downloads every artifact of the run, renames them to the asset names the
previous releases used, zips the VST3 bundles, writes SHA256SUMS.txt, copies
THIRD_PARTY_NOTICES.md, and (with --publish) creates the GitHub release.

With --notes-header, <notes.md> carries only what changed in this release and
the opening — commit, editions, and the bundled package list with versions —
is written from the pins and checked against the artifact being published.

Everything above happens in main(); importing this file does nothing, so the
checks it performs can be tested without a run to download.
"""
import hashlib
import importlib.util
import io
import os
import re
import shutil
import subprocess
import sys
import tarfile
import zipfile
import tempfile
from pathlib import Path

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def release_work_directory(tag: str, temporary_root: str) -> str:
    if not re.fullmatch(r"v(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)", tag):
        raise ValueError("Release tags must be stable semantic versions such as v0.1.40")
    base = Path(temporary_root).resolve()
    work = (base / f"rf-release-{tag}").resolve()
    if work.parent != base or work.name != f"rf-release-{tag}":
        raise ValueError("Release staging escaped its temporary directory")
    return str(work)


def zip_dir(source: str, target: str, extra: dict[str, str]) -> None:
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED) as z:
        for root, _dirs, files in os.walk(source):
            for file in files:
                path = os.path.join(root, file)
                z.write(path, os.path.relpath(path, source))
        present = set(z.namelist())
        for arcname, path in extra.items():
            if arcname not in present:
                z.write(path, arcname)


def official_pins() -> tuple:
    """The packages the build was told to carry, read from the pins themselves."""
    path = os.path.join(REPO, "tools", "fetch-official-plugins.py")
    spec = importlib.util.spec_from_file_location("rackforge_official_pins", path)
    if spec is None or spec.loader is None:
        raise SystemExit(f"cannot read the official plugin pins at {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.OFFICIAL_PLUGINS


def upstream_repository(url: str) -> str:
    match = re.match(r"(https://github\.com/[^/]+/[^/]+)/releases/download/", url)
    if not match:
        raise SystemExit(f"cannot read a repository from {url}")
    return match.group(1)


def packaged_plugins(archive: str) -> dict[str, str]:
    """Every .rfplugin inside a release archive, and the version it declares."""
    found = {}
    with tarfile.open(archive, "r:gz") as tar:
        for member in tar.getmembers():
            if not member.name.endswith(".rfplugin"):
                continue
            source = tar.extractfile(member)
            if source is None:
                continue
            with zipfile.ZipFile(io.BytesIO(source.read())) as package:
                manifest = package.read("rackforge-plugin.toml").decode("utf-8")
            declared = re.search(r'^\s*version\s*=\s*"([^"]+)"\s*$', manifest, re.MULTILINE)
            if not declared:
                raise SystemExit(f"{member.name} declares no version")
            found[os.path.basename(member.name)] = declared.group(1)
    return found


def check_pins_against_artifact(pins: tuple, assets: str) -> None:
    """Refuses to describe a release as carrying something it does not carry.

    The opening of these notes is a list of versions, and until now it was
    copied in by hand from one release to the next. A version list is the
    kind of claim nobody re-reads: it is believed, and it is what a player
    checks their install against. So it is written from the pins and then
    read back out of the package the build actually produced.

    Linux carries the portable set. The Pi archive also contains the native
    bundle shared with Windows Desktop. CI checks the names in each artifact.
    """
    portable = tuple(
        dict(p, filename=p["portable_asset"]) if "portable_asset" in p else p
        for p in pins if "native_binaries" not in p or "portable_asset" in p
    )
    check_archive_versions(portable, assets, "Linux-x86_64")
    if any("native_binaries" in p for p in pins):
        check_archive_versions(pins, assets, "RaspberryPi-arm64")


def check_archive_versions(pins: tuple, assets: str, platform: str) -> None:
    archive = os.path.join(assets, f"RackForge-{platform}.tar.gz")
    if not os.path.isfile(archive):
        raise SystemExit(f"--notes-header needs the Standard {platform.split('-')[0]} archive to check against")
    packaged = packaged_plugins(archive)
    for plugin in pins:
        name, pinned = str(plugin["filename"]), str(plugin["version"])
        if name not in packaged:
            raise SystemExit(f"the Standard archive is missing {name}, which the pins carry")
        if packaged[name] != pinned:
            raise SystemExit(
                f"{name} is {packaged[name]} in the archive and {pinned} in the pins"
            )
    unexpected = sorted(
        set(packaged) - {str(p["filename"]) for p in pins}
    )
    if unexpected:
        raise SystemExit("the Standard archive carries unpinned packages: " + ", ".join(unexpected))


def run_commit(run_id: str) -> str:
    """The commit the artifacts were built from, according to the run itself."""
    return subprocess.run(
        ["gh", "run", "view", run_id, "--json", "headSha", "-q", ".headSha"],
        check=True,
        capture_output=True,
        text=True,
        cwd=REPO,
    ).stdout.strip()


def notes_header(pins: tuple, tag: str, commit: str) -> str:
    def link(plugin):
        return (f"[{str(plugin['filename']).removesuffix('.rfplugin')} {plugin['version']}]"
                f"({upstream_repository(str(plugin['url']))})")

    bundled = [link(p) for p in pins if "native_binaries" not in p or "portable_asset" in p]
    native = [link(p) for p in pins if "native_binaries" in p and "portable_asset" not in p]
    return "\n".join(
        [
            f"RackForge {tag} Preview, built and verified by GitHub Actions from commit `{commit}`.",
            "",
            "See `docs/RELEASE_EDITIONS.md` for platform support.",
            "",
            "Bundled in every Standard build: "
            + ", ".join(bundled[:-1])
            + f" and {bundled[-1]}."
            " Each is pinned by version, URL and SHA-256 and verified inside the generated"
            " Android, Linux and Raspberry Pi distributions.",
            *(["", "Windows Desktop and Raspberry Pi also include " + ", ".join(native) + "."]
              if native else []),
            "",
        ]
    )


def main() -> None:
    run_id, tag, notes = sys.argv[1], sys.argv[2], sys.argv[3]
    publish = "--publish" in sys.argv
    generate_header = "--notes-header" in sys.argv
    update_key = os.environ.get("RACKFORGE_UPDATE_SIGNING_KEY")
    if publish and (not update_key or not os.path.isfile(update_key)):
        raise SystemExit("Publishing requires RACKFORGE_UPDATE_SIGNING_KEY pointing to the private host-update key outside the checkout.")
    work = release_work_directory(tag, os.environ.get("TEMP", tempfile.gettempdir()))
    if update_key and (Path(update_key).resolve().is_relative_to(Path(REPO).resolve()) or Path(update_key).resolve().is_relative_to(Path(work))):
        raise SystemExit("The private update key must be outside the checkout and release staging directory.")
    downloads = os.path.join(work, "artifacts")
    assets = os.path.join(work, "assets")
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(downloads)
    os.makedirs(assets)

    # The same run also uploads diagnostic update-test receipts. Only signed
    # distribution candidates belong in release assembly.
    subprocess.run(["gh", "run", "download", run_id, "--pattern", "RackForge-*", "-D", downloads], check=True, cwd=REPO)

    notices = os.path.join(REPO, "THIRD_PARTY_NOTICES.md")
    expected = {
        "RackForge-VST3-Windows-x86_64",
        "RackForge-Windows-x86_64",
        "RackForge-Linux-x86_64",
        "RackForge-Linux-x86_64-Flatpak",
        "RackForge-RaspberryPi-arm64",
        "RackForge-Android-arm64",
    }
    seen = set()
    for artifact in sorted(os.listdir(downloads)):
        folder = os.path.join(downloads, artifact)
        kind = artifact.rsplit("-", 1)[0]
        if kind not in expected or kind in seen:
            raise SystemExit(f"unexpected or duplicate release artifact: {artifact}")
        seen.add(kind)
        if kind == "RackForge-VST3-Windows-x86_64":
            # The bundle directory plus the loose files, with the notices, as before.
            zip_dir(folder, os.path.join(assets, "RackForge-VST3-Windows-x86_64.zip"), {"THIRD_PARTY_NOTICES.md": notices})
        elif kind == "RackForge-Windows-x86_64":
            shutil.copy2(os.path.join(folder, "rackforge.exe"), os.path.join(assets, "RackForge-Windows-x86_64.exe"))
        elif kind == "RackForge-Linux-x86_64":
            shutil.copy2(os.path.join(folder, "RackForge-Linux-x86_64.tar.gz"), os.path.join(assets, "RackForge-Linux-x86_64.tar.gz"))
        elif kind == "RackForge-Linux-x86_64-Flatpak":
            shutil.copy2(os.path.join(folder, "RackForge-Linux-x86_64.flatpak"), os.path.join(assets, "RackForge-Linux-x86_64.flatpak"))
        elif kind == "RackForge-RaspberryPi-arm64":
            shutil.copy2(os.path.join(folder, "RackForge-RaspberryPi-arm64.tar.gz"), os.path.join(assets, "RackForge-RaspberryPi-arm64.tar.gz"))
        elif kind == "RackForge-Android-arm64":
            shutil.copy2(os.path.join(folder, "RackForge-debug.apk"), os.path.join(assets, "RackForge-Android-arm64.apk"))
    if seen != expected:
        raise SystemExit("missing release artifacts: " + ", ".join(sorted(expected - seen)))

    shutil.copy2(notices, os.path.join(assets, "THIRD_PARTY_NOTICES.md"))
    if update_key:
        signer_path = os.path.join(REPO, "tools", "sign-host-update.py")
        spec = importlib.util.spec_from_file_location("rackforge_sign_host_update", signer_path)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        module.sign(Path(assets), tag, Path(notes).read_text(encoding="utf-8"), Path(update_key).resolve(),
                    ["cargo", "run", "--locked", "--quiet", "-p", "rackforge-updater", "--"])
    with open(os.path.join(assets, "SHA256SUMS.txt"), "w", newline="\n") as sums:
        for name in sorted(os.listdir(assets)):
            if name in ("SHA256SUMS.txt", "THIRD_PARTY_NOTICES.md"):
                continue
            digest = hashlib.sha256(open(os.path.join(assets, name), "rb").read()).hexdigest()
            sums.write(f"{digest} {name}\n")

    for name in sorted(os.listdir(assets)):
        print(f"{os.path.getsize(os.path.join(assets, name)):>12} {name}")

    if generate_header:
        pins = official_pins()
        check_pins_against_artifact(pins, assets)
        composed = os.path.join(work, f"release-notes-{tag}.md")
        with open(composed, "w", encoding="utf-8", newline="\n") as file:
            file.write(notes_header(pins, tag, run_commit(run_id)[:7]))
            file.write("\n" + open(notes, encoding="utf-8").read().lstrip("\n"))
        notes = composed
        print("notes written to", notes)

    if publish:
        files = [os.path.join(assets, n) for n in sorted(os.listdir(assets))]
        subprocess.run(["gh", "release", "create", tag, "--target", run_commit(run_id), "--title", f"RackForge {tag} Preview", "--notes-file", notes, *files], check=True, cwd=REPO)
        print("published", tag)
    else:
        print("assets ready in", assets, "(no --publish)")


if __name__ == "__main__":
    main()
