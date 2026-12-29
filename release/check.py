"""Checks finished packages, before anybody can install them:

python release/check.py dist/*
python release/check.py dist/* --tag v0.1.0
"""

import argparse
import re
import sys
import tarfile
import tomllib
import zipfile
from pathlib import Path

ROOT = Path(__file__).parents[1]

# The folder of a person, on Linux, macOS and Windows. It often holds their name.
PERSONAL_FOLDER = re.compile(
    rb"(?:/(?:home|Users|root)/|[A-Z]:[\\/]{1,2}Users[\\/])[\w.\\/-]{0,60}"
)

LICENSES = ("LICENSE", "OFL.txt", "THIRD-PARTY-LICENSES.txt")


def contents(package: Path) -> dict[str, bytes]:
    if package.suffix == ".whl":
        with zipfile.ZipFile(package) as archive:
            return {name: archive.read(name) for name in archive.namelist()}
    with tarfile.open(package) as archive:
        return {
            member.name: archive.extractfile(member).read() for member in archive if member.isfile()
        }


def problems(package: Path, version: str) -> list[str]:
    found = []
    if not re.match(
        rf"claimgraph-{re.escape(version)}(-cp312-abi3-.+\.whl|\.tar\.gz)$", package.name
    ):
        found.append(f"the name doesn't fit version {version} in Cargo.toml")
    files = contents(package)
    for name in LICENSES:
        if not any(Path(path).name == name for path in files):
            found.append(f"{name} is missing")
    for path, content in files.items():
        if path.endswith(".pyc"):
            found.append(f"{path} is a leftover of the computer that built it")
        if folder := PERSONAL_FOLDER.search(content):
            found.append(f"{path} names a folder: {folder[0].decode('ascii', 'replace')}")
    return found


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("packages", nargs="+", type=Path)
    parser.add_argument("--tag", help="the tag of the release, which has to fit the version")
    options = parser.parse_args()
    cargo = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    version = cargo["workspace"]["package"]["version"]
    failed = False
    if options.tag and options.tag != f"v{version}":
        print(f"The release has the tag {options.tag}, but Cargo.toml has version {version}.")
        failed = True
    for package in options.packages:
        found = problems(package, version)
        print(f"{package.name}: {'no problems' if not found else ''}")
        for problem in found:
            print(f"  - {problem}")
        failed = failed or bool(found)
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
