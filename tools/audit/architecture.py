"""Inventory HEAD source concentration and declared Cargo relationships as JSON."""
import json
import subprocess
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def run(*args):
    return subprocess.check_output(args, cwd=ROOT).decode("utf-8")


def inventory():
    rev = run("git", "rev-parse", "HEAD").strip()
    metadata = json.loads(run("cargo", "metadata", "--locked", "--no-deps", "--format-version=1"))
    packages = {p["name"]: p for p in metadata["packages"] if p["id"] in metadata["workspace_members"]}
    paths = {key: Path(p["manifest_path"]).parent.relative_to(ROOT).as_posix()
             for key, p in packages.items()}
    for path in ["Cargo.toml", "Cargo.lock", *(f"{p}/Cargo.toml" for p in paths.values())]:
        if run("git", "diff", "--name-only", rev, "--", path):
            raise SystemExit(f"Use a checkout matching HEAD for {path}")
    edges = {key: sorted({d["name"] for d in p["dependencies"]
                          if d["kind"] is None and d["name"] in packages})
             for key, p in packages.items()}
    incoming = Counter(name for targets in edges.values() for name in targets)
    changes = Counter(run("git", "log", "-100", "--no-merges", "--format=", "--name-only",
                          "--no-renames", rev).splitlines())
    files = {}
    tree = run("git", "ls-tree", "-r", "--name-only", rev).splitlines()
    sources = sorted(p for p in tree if p.endswith((".rs", ".ts", ".tsx"))
                     and p.startswith(("apps/", "crates/", "hardware/", "plugins/", "web/src/")))
    # Read committed blobs without modifying the working tree or relying on its line endings.
    result = subprocess.run(["git", "cat-file", "--batch"], cwd=ROOT,
                            input="".join(f"{rev}:{p}\n" for p in sources).encode(),
                            stdout=subprocess.PIPE, check=True).stdout
    offset = 0
    for path in sources:
        end = result.index(b"\n", offset)
        size = int(result[offset:end].split()[2])
        data = result[end + 1:end + 1 + size]
        offset = end + size + 2
        files[path] = {"lines": len(data.splitlines()), "touches": changes[path]}
    modules = {}
    for name in sorted(packages):
        prefix = paths[name] + "/"
        owned = [p for p in files if p.startswith(prefix)
                 and not any(p.startswith(v + "/") for v in paths.values() if v.startswith(prefix))]
        modules[name] = {"path": paths[name], "dependencies": edges[name], "incoming": incoming[name],
                         "lines": sum(files[p]["lines"] for p in owned)}
    return {"revision": rev,
            "scope": "Tracked Rust and TS/TSX under apps, crates, hardware, plugins and web/src. "
                     "Physical lines include tests and comments. Touches count the last 100 non-merge "
                     "commits without rename tracking. Local normal dependency declarations include "
                     "optional and target-specific edges. This is not the activated build graph.",
            "members": modules, "files": files}


if __name__ == "__main__":
    print(json.dumps(inventory(), indent=2))
