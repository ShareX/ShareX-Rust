#!/usr/bin/env python3
"""Print the `cargo test` package arguments a pull request needs.

Usage: affected-packages.py <base-commit> <head-commit>

Prints `--workspace` when a change can reach every package (the root Cargo.toml or Cargo.lock, the toolchain or cargo
config, or the CI files). A file in legacy/ counts for the packages that build from it: the RESX catalogs for
sharex-l10n, the OCR models for sharex-ocr, and a file a package's source names (`include_bytes!`, `include_str!`).
Other files outside a package (docs) are ignored. Otherwise prints `-p <name>` for each package that changed plus every
workspace package that depends on one of them, directly or not (normal, dev and build dependencies). Prints nothing
when no package changed.
"""

import json
import subprocess
import sys
from pathlib import Path


# Changes here can affect every package.
GLOBAL_FILES = {"Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml", ".github/workflows/rust.yml"}
GLOBAL_DIRS = (".cargo/", ".github/scripts/")
# Folders of legacy/ a package's build script reads.
LEGACY_DIRS = {"legacy/ShareX.OCR/Models/": "sharex-ocr"}


def run(*args: str) -> str:
    return subprocess.run(args, check=True, capture_output=True, text=True).stdout


def main() -> int:
    base, head = sys.argv[1], sys.argv[2]
    changed = [line for line in run("git", "diff", "--name-only", base, head).splitlines() if line]

    root = Path(run("git", "rev-parse", "--show-toplevel").strip())
    meta = json.loads(run("cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"))
    members = set(meta["workspace_members"])
    packages = [p for p in meta["packages"] if p["id"] in members]
    # `as_posix`: git names files with `/`, also on Windows.
    dirs = {Path(p["manifest_path"]).parent.resolve().relative_to(root.resolve()).as_posix(): p["name"] for p in packages}
    sources: dict[str, str] = {}

    def source_of(d: str) -> str:
        if d not in sources:
            sources[d] = "\n".join(f.read_text(encoding="utf-8", errors="replace") for f in (root / d).rglob("*.rs"))
        return sources[d]

    touched: set[str] = set()
    for path in changed:
        if path in GLOBAL_FILES or path.startswith(GLOBAL_DIRS):
            print("--workspace")
            return 0
        if path.startswith("legacy/"):
            if path.endswith(".resx"):
                touched.add("sharex-l10n")
            touched.update(name for prefix, name in LEGACY_DIRS.items() if path.startswith(prefix))
            touched.update(name for d, name in dirs.items() if path in source_of(d))
            continue
        owner = next((name for d, name in dirs.items() if path.startswith(d + "/")), None)
        if owner is not None:
            touched.add(owner)

    # Reverse dependencies among workspace packages (path dependencies only, which is how the workspace links).
    dependants: dict[str, set[str]] = {p["name"]: set() for p in packages}
    for p in packages:
        for dep in p["dependencies"]:
            if dep.get("path") and dep["name"] in dependants:
                dependants[dep["name"]].add(p["name"])

    affected = set(touched)
    queue = list(touched)
    while queue:
        for user in dependants.get(queue.pop(), ()):
            if user not in affected:
                affected.add(user)
                queue.append(user)

    print(" ".join(f"-p {name}" for name in sorted(affected)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
