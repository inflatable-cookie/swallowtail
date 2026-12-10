#!/usr/bin/env python3
"""Validate source-install copy against the package and route inventories."""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

# Keep route-inventory imports from writing __pycache__ under scripts/.
sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
from provider_route_matrix.route_inventory import (  # noqa: E402
    production_routes as inventory_production_routes,
)
from release_removals import RemovalError, check_drops, load_removals  # noqa: E402

REPOSITORY = "https://github.com/inflatable-cookie/swallowtail"


def fail(message: str) -> None:
    print(f"consumer front-door check failed: {message}", file=sys.stderr)
    raise SystemExit(1)


def load_version_identity() -> tuple[str, str]:
    completed = subprocess.run(
        ["bash", str(ROOT / "scripts/release-version-identity.sh")],
        cwd=ROOT,
        check=False,
        capture_output=True,
        text=True,
    )
    if completed.returncode != 0:
        fail(completed.stderr.strip() or "release-version-identity.sh failed")
    values = {}
    for line in completed.stdout.splitlines():
        key, _, value = line.partition("=")
        if key and value:
            values[key] = value
    current = values.get("current")
    previous = values.get("previous")
    if not current or not previous:
        fail("release-version-identity.sh did not report current and previous")
    return current, previous


def load_removals_or_fail() -> dict[str, set[str]]:
    try:
        return load_removals(ROOT, current_version)
    except RemovalError as error:
        fail(str(error))
        raise


def read(relative: str) -> str:
    path = ROOT / relative
    if not path.is_file():
        fail(f"missing {relative}")
    return path.read_text(encoding="utf-8")


def section(document: str, start: str, end: str) -> str:
    pattern = rf"^{re.escape(start)}\n(?P<body>.*?)(?=^{re.escape(end)}\n)"
    match = re.search(pattern, document, re.MULTILINE | re.DOTALL)
    if match is None:
        fail(f"missing section boundary {start!r} -> {end!r}")
    return match.group("body")


current_version, previous_version = load_version_identity()
release_tag = f"v{current_version}"
previous_tag = f"v{previous_version}"
release_relative = f"docs/releases/{current_version}.md"
packages_relative = f"release-baselines/public-api-{current_version}/packages.txt"
routes_relative = f"release-baselines/production-routes-{current_version}.txt"

# An open line has bumped the workspace version but not yet prepared its
# release note. Its README keeps pinning the newest tag, and the release-note
# inventory checks wait for release prepare to write the note.
prepared = (ROOT / release_relative).is_file()
install_tag = release_tag if prepared else previous_tag

readme = read("README.md")
release = read(release_relative) if prepared else ""
changelog = read("CHANGELOG.md")
releases_index = read("docs/releases/README.md")

# The releases index is the deterministic tagged-version source in CI: fail
# the front door if the README calls any tagged version a candidate, and
# require it to name the current version as the current source tag once
# that version is tagged. Before a tag the current version is legitimately
# a candidate, so only already-tagged versions are constrained.
tagged_versions = set(re.findall(r"tagged `v(\d+\.\d+\.\d+)`", releases_index))
if current_version in tagged_versions:
    if f"`v{current_version}` is the current source tag" not in readme:
        fail(
            f"README.md does not state tagged v{current_version} as the "
            "current source tag"
        )
for tagged in sorted(tagged_versions):
    if re.search(rf"`v{re.escape(tagged)}`[^`]*?[Cc]andidate", readme):
        fail(f"README.md calls tagged v{tagged} a candidate")

for required in ("SECURITY.md", "SUPPORT.md", "CONTRIBUTING.md", "LICENSE"):
    read(required)

if len(readme.splitlines()) > 240:
    fail("README.md exceeds the 240-line consumer-front-door bound")

install_match = re.search(
    r"<!-- source-install:start -->\s*```toml\n(?P<toml>.*?)```\s*"
    r"<!-- source-install:end -->",
    readme,
    re.DOTALL,
)
if install_match is None:
    fail("README.md has no marked source-install TOML example")

expected_dependencies = {
    "swallowtail-core",
    "swallowtail-runtime",
    "swallowtail-host-local",
    "swallowtail-adapter-codex",
}
install_lines = [line for line in install_match.group("toml").splitlines() if line]
if not install_lines or install_lines.pop(0) != "[dependencies]":
    fail("source-install example does not start with a dependencies table")
dependency_pattern = re.compile(
    rf'^(swallowtail-[a-z0-9-]+) = \{{ git = "{re.escape(REPOSITORY)}", '
    rf'tag = "{re.escape(install_tag)}" \}}$'
)
dependencies = {}
for line in install_lines:
    match = dependency_pattern.fullmatch(line)
    if match is None:
        fail(f"source-install dependency is not an exact Git-tag pin: {line!r}")
    dependencies[match.group(1)] = line
if set(dependencies) != expected_dependencies:
    fail("source-install example does not contain the expected direct package set")

expected_packages = set(read(packages_relative).splitlines())
immutable_packages = set(
    read(f"release-baselines/public-api-{previous_version}/packages.txt").splitlines()
)
removals = load_removals_or_fail()
try:
    check_drops(
        "package",
        immutable_packages,
        expected_packages,
        removals["package"],
        previous_version,
        current_version,
    )
except RemovalError as error:
    fail(f"package inventory against tagged v{previous_version}: {error}")
if prepared:
    release_package_section = section(release, "## Package Set", "## Production Routes")
    documented_packages = set(re.findall(r"`(swallowtail-[a-z0-9-]+)`", release_package_section))
    if documented_packages != expected_packages:
        missing = sorted(expected_packages - documented_packages)
        extra = sorted(documented_packages - expected_packages)
        fail(f"release package inventory drifted; missing={missing}, extra={extra}")

current_routes = set(inventory_production_routes())
expected_routes = set(read(routes_relative).splitlines())
if current_routes != expected_routes:
    missing = sorted(expected_routes - current_routes)
    extra = sorted(current_routes - expected_routes)
    fail(f"current source route inventory drifted; missing={missing}, extra={extra}")
immutable_relative = f"release-baselines/production-routes-{previous_version}.txt"
immutable_routes = set(read(immutable_relative).splitlines())
try:
    check_drops(
        "route",
        immutable_routes,
        current_routes,
        removals["route"],
        previous_version,
        current_version,
    )
except RemovalError as error:
    fail(f"current source route inventory against tagged v{previous_version}: {error}")
if prepared:
    release_route_section = section(release, "## Production Routes", "## Highlights")
    documented_routes = set(re.findall(r"^- `([^`]+)`$", release_route_section, re.MULTILINE))
    if documented_routes != expected_routes:
        missing = sorted(expected_routes - documented_routes)
        extra = sorted(documented_routes - expected_routes)
        fail(f"current release route inventory drifted; missing={missing}, extra={extra}")

if REPOSITORY not in readme or install_tag not in readme:
    fail("README.md omits the canonical repository or exact install tag")
if prepared and (REPOSITORY not in release or release_tag not in release):
    fail(f"{release_relative} omits the canonical repository or exact release tag")

if prepared and release_relative not in changelog and not re.search(
    rf"^## \[{re.escape(current_version)}\](?: - .*)?$", changelog, re.MULTILINE
):
    fail(f"CHANGELOG.md does not reference the {current_version} release notes")
if "security/advisories/new" not in read("SECURITY.md"):
    fail("SECURITY.md does not name the private reporting path")

# The quickstart is part of the front door: it must carry the same single
# install identity as the README, state the current MSRV floor, declare
# every direct dependency its snippets import, and show the
# drain-and-close pattern that compiles (close resolves to CleanupOutcome,
# never a Result to unwrap). Guide, example, and external consumer share
# one enforced source: the section 6 drain_and_close text in the guide
# must match the quickstart example byte for byte, check:examples builds
# the example, and package:source-consumer compiles that example copied
# unchanged into an external crate with the documented dependencies.
quickstart = read("docs/guides/quickstart.md")
quickstart_install = re.findall(
    r'^swallowtail-[a-z0-9-]+ = \{ git = "https://github\.com/inflatable-cookie/swallowtail", '
    rf'tag = "{re.escape(install_tag)}" \}}$',
    quickstart,
    re.MULTILINE,
)
if len(quickstart_install) != len(expected_dependencies):
    fail("quickstart.md does not pin the README install identity for every dependency")

pins = read("config/pins.env")
msrv_match = re.search(r"^SWALLOWTAIL_MSRV=(\S+)$", pins, re.MULTILINE)
if msrv_match is None:
    fail("config/pins.env does not state SWALLOWTAIL_MSRV")
if f"Rust `{msrv_match.group(1)}` or newer" not in quickstart:
    fail("quickstart.md does not state the current Rust floor")
if "close().await.expect" in quickstart:
    fail("quickstart.md calls Result-style cleanup on close(); it returns CleanupOutcome")
if "CleanupOutcome" not in quickstart:
    fail("quickstart.md drain example does not retain the CleanupOutcome")
# The drain snippet imports futures_util directly; Cargo does not expose
# transitive dependencies, so the guide must declare it as a direct
# dependency and show the StreamExt import the snippet relies on.
if not re.search(r'^futures-util = "0.3"$', quickstart, re.MULTILINE):
    fail("quickstart.md does not declare the direct futures-util dependency")
if "use futures_util::StreamExt as _;" not in quickstart:
    fail("quickstart.md drain example does not show the StreamExt import")

quickstart_example = read("crates/swallowtail-adapter-codex/examples/quickstart.rs")


def drain_block(document: str) -> str:
    match = re.search(
        r"^async fn drain_and_close\(.*?^\}$",
        document,
        re.MULTILINE | re.DOTALL,
    )
    if match is None:
        fail("drain_and_close not found")
    return match.group(0)


if drain_block(quickstart) != drain_block(quickstart_example):
    fail(
        "quickstart.md section 6 drain_and_close drifted from "
        "crates/swallowtail-adapter-codex/examples/quickstart.rs"
    )
for required in ("events.next().await", "handle.close().await"):
    if required not in quickstart_example:
        fail(f"quickstart example no longer exercises {required!r}")

print(
    "consumer front door passed: "
    f"{len(expected_packages)} release packages, {len(expected_routes)} release routes, "
    f"exact source tag {install_tag}"
    + ("" if prepared else f"; open v{current_version} line awaits its release note")
)
