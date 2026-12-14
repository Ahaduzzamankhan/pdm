#!/usr/bin/env bash
# Version consistency check: every manifest that carries the product version
# must agree with the workspace version, and a release tag must match it.
#
# This script only reads files. It never compiles anything, so it is safe to
# run locally and it is what CI uses before build and release jobs.
#
# Usage: tools/check-versions.sh [expected-version]
#   expected-version defaults to $GITHUB_REF_NAME when that looks like a tag.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

expected="${1:-}"
if [ -z "$expected" ] && [ -n "${GITHUB_REF_NAME:-}" ]; then
    case "$GITHUB_REF_NAME" in
        v*) expected="${GITHUB_REF_NAME#v}" ;;
    esac
fi

exec python3 - "$expected" <<'PY'
import json
import pathlib
import sys
import tomllib

expected = sys.argv[1] if len(sys.argv) > 1 else ""
root = pathlib.Path(".")
failures = []


def load_toml(path):
    with path.open("rb") as handle:
        return tomllib.load(handle)


def check(label, version):
    if not version:
        failures.append(f"{label}: version missing")
    return version


def compare(label, version, reference):
    if version != reference:
        failures.append(f"{label}: {version} != {reference}")


workspace = check("Cargo.toml [workspace.package]", load_toml(root / "Cargo.toml")["workspace"]["package"]["version"])
ui = check("crates/pdm-ui/Cargo.toml", load_toml(root / "crates/pdm-ui/Cargo.toml")["package"]["version"])
website = check("website/package.json", json.loads((root / "website/package.json").read_text(encoding="utf-8"))["version"])

compare("crates/pdm-ui/Cargo.toml", ui, workspace)
compare("website/package.json", website, workspace)

lockfile = root / "Cargo.lock"
if lockfile.exists():
    text = lockfile.read_text(encoding="utf-8")
    marker = f'name = "pdm-ui"\nversion = "'
    if marker in text:
        locked = text.split(marker, 1)[1].split('"', 1)[0]
        compare("Cargo.lock pdm-ui", locked, workspace)

if expected:
    if expected.startswith("v"):
        expected = expected[1:]
    compare(f"release tag v{expected}", expected, workspace)

if failures:
    print("Version mismatch:", file=sys.stderr)
    for item in failures:
        print(f"  - {item}", file=sys.stderr)
    sys.exit(1)

suffix = f" (tag v{expected})" if expected else ""
print(f"Versions consistent: {workspace}{suffix}")
PY
