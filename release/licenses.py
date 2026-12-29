"""Collects the licenses of the Rust libraries that are compiled into the package.

Most of them ask that their text goes along with every copy. Run it after every change of
Cargo.lock:

    python release/licenses.py
"""

import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).parents[1]
TARGET = ROOT / "crates" / "python" / "THIRD-PARTY-LICENSES.txt"

# Every one of these may go into a package under the MIT license. A library with another license
# stops this script, and somebody has to read that license first.
ALLOWED = {"MIT", "BSD-2-Clause", "BSD-3-Clause", "Zlib", "Unicode-3.0"}

INTRODUCTION = """\
Claimgraph has its own license, in the file LICENSE. The compiled core and the pages that it writes
also contain the Rust libraries below. Many of them offer a choice of licenses. The one in brackets
is the one that this package uses. The file is written by release/licenses.py.
"""

STANDARD_LIBRARY = """\
Copyright (c) The Rust Project Contributors

The core also contains parts of the Rust standard library and of the libraries inside it. They can
be used under the MIT license, with the text above, or under the Apache License 2.0. All their
notices:
https://github.com/rust-lang/rust/blob/HEAD/COPYRIGHT
"""


def cargo(*arguments: str) -> str:
    command = ["cargo", *arguments, "--locked"]
    return subprocess.run(
        command, cwd=ROOT, check=True, capture_output=True, encoding="utf-8"
    ).stdout


def compiled_in() -> set[tuple[str, str]]:
    """Name and version of every library that ends up in a package, on any system."""
    tree = cargo(
        *("tree", "--package", "claimgraph-python", "--package", "claimgraph-browser"),
        *("--edges", "normal,no-proc-macro", "--target", "all", "--prefix", "none"),
        *("--format", "{p}"),
    )
    found = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    return {(name, version[1:]) for name, version in found if not name.startswith("claimgraph-")}


def chosen_license(name: str, expression: str) -> str:
    choices = [choice.strip(" ()") for choice in re.split(r" OR |/", expression)]
    allowed = [choice for choice in choices if choice in ALLOWED]
    if not allowed:
        raise SystemExit(f"{name} has the license '{expression}', which nobody has checked yet")
    return "MIT" if "MIT" in allowed else allowed[0]


def license_files(folder: Path, chosen: str) -> list[Path]:
    """The text of the chosen license, and notices that always belong to it."""
    files = sorted(
        path
        for path in folder.iterdir()
        if re.match(r"(un)?licen[cs]e|copying|copyright|notice", path.name, re.IGNORECASE)
    )
    named = [path for path in files if path.stem.upper() == f"LICENSE-{chosen.upper()}"]
    always = [path for path in files if re.search(r"unicode|copyright|notice", path.name, re.I)]
    if not (texts := named or [path for path in files if path not in always]):
        raise SystemExit(f"{folder.name} has no license text")
    return texts + always


def main() -> None:
    packages = {
        (package["name"], package["version"]): package
        for package in json.loads(cargo("metadata", "--format-version", "1"))["packages"]
    }
    # Libraries of the same makers often have the same text, which is then written once.
    owners: dict[str, list[str]] = {}
    for name, version in sorted(compiled_in()):
        package = packages[name, version]
        chosen = chosen_license(name, package["license"])
        for path in license_files(Path(package["manifest_path"]).parent, chosen):
            lines = [line.rstrip() for line in path.read_text(encoding="utf-8").splitlines()]
            owners.setdefault("\n".join(lines).strip(), []).append(f"{name} {version} ({chosen})")
    line = "=" * 100
    parts = [INTRODUCTION]
    for text, names in sorted(owners.items(), key=lambda item: item[1]):
        parts.append(f"{line}\n{'\n'.join(dict.fromkeys(names))}\n{line}\n\n{text}\n")
    own = (ROOT / "LICENSE").read_text(encoding="utf-8")
    permission = own[own.index("Permission is hereby granted") :]
    parts.append(
        f"{line}\nThe Rust standard library (MIT)\n{line}\n\n{permission}\n{STANDARD_LIBRARY}"
    )
    TARGET.write_text("\n".join(parts), encoding="utf-8", newline="\n")
    print(f"{TARGET.relative_to(ROOT)}: {len(compiled_in())} libraries, {len(owners)} texts")


if __name__ == "__main__":
    main()
