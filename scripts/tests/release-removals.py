#!/usr/bin/env python3
"""Hermetic tests for the reviewed release removal list."""

from __future__ import annotations

import subprocess
import sys
import tempfile
from pathlib import Path

sys.dont_write_bytecode = True
SCRIPTS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(SCRIPTS))
from release_removals import (  # noqa: E402
    RemovalError,
    check_drops,
    parse_removals,
)

PREVIOUS = {"a.route", "b.route", "c.route"}
FAILURES: list[str] = []


def expect_pass(label: str, *args) -> None:
    try:
        check_drops(*args)
    except RemovalError as error:
        FAILURES.append(f"{label}: unexpected failure: {error}")


def expect_fail(label: str, needle: str, *args) -> None:
    try:
        check_drops(*args)
    except RemovalError as error:
        if needle not in str(error):
            FAILURES.append(f"{label}: wrong failure: {error}")
        return
    FAILURES.append(f"{label}: accepted")


# Patch lines keep every tagged route or package.
expect_pass("patch superset", "route", PREVIOUS, PREVIOUS | {"d.route"}, set(), "0.7.1", "0.7.2")
expect_fail("patch drop", "drops tagged", "route", PREVIOUS, {"a.route"}, set(), "0.7.1", "0.7.2")
expect_fail(
    "patch listed drop", "may not list", "route", PREVIOUS, {"a.route", "b.route"},
    {"c.route"}, "0.7.1", "0.7.2",
)

# A new minor line drops exactly what the list names.
expect_pass("minor no drops", "package", PREVIOUS, PREVIOUS, set(), "0.7.1", "0.8.0")
expect_pass(
    "minor listed drops", "route", PREVIOUS, {"a.route"}, {"b.route", "c.route"},
    "0.7.1", "0.8.0",
)
expect_fail(
    "minor unlisted drop", "unlisted=['c.route']", "route", PREVIOUS,
    {"a.route"}, {"b.route"}, "0.7.1", "0.8.0",
)
expect_fail(
    "minor stale entry", "stale=['c.route']", "route", PREVIOUS,
    PREVIOUS, {"c.route"}, "0.7.1", "0.8.0",
)
expect_pass("major line listed drop", "route", PREVIOUS, {"a.route", "b.route"}, {"c.route"}, "0.9.0", "1.0.0")

# Row format.
GOOD = "# comment\nroute\ta.route\t2026-12-07\tOperator ruling\npackage\tp\t2026-12-07\tRuling\n"
listed = parse_removals(GOOD, "fixture")
if listed != {"route": {"a.route"}, "package": {"p"}}:
    FAILURES.append(f"parse: unexpected {listed}")
for label, text in {
    "three fields": "route\ta.route\t2026-12-07\n",
    "unknown kind": "crate\ta\t2026-12-07\treason\n",
    "bad date": "route\ta.route\tDec 7\treason\n",
    "duplicate": "route\ta\t2026-12-07\tx\nroute\ta\t2026-12-07\ty\n",
}.items():
    try:
        parse_removals(text, "fixture")
    except RemovalError:
        continue
    FAILURES.append(f"parse {label}: accepted")

# The CLI that package:api calls reads removals-<current>.txt from --root.
with tempfile.TemporaryDirectory() as scratch:
    root = Path(scratch)
    (root / "release-baselines").mkdir()
    previous_file = root / "previous.txt"
    current_file = root / "current.txt"
    previous_file.write_text("pkg-a\npkg-b\n")
    current_file.write_text("pkg-a\n")

    def cli(current_version: str) -> int:
        return subprocess.run(
            [sys.executable, str(SCRIPTS / "release_removals.py"), "package",
             str(previous_file), str(current_file), "0.7.1", current_version,
             "--root", str(root)],
            capture_output=True, text=True, check=False,
        ).returncode

    if cli("0.8.0") == 0:
        FAILURES.append("cli: minor unlisted package drop accepted")
    (root / "release-baselines/removals-0.8.0.txt").write_text(
        "package\tpkg-b\t2026-12-07\tOperator ruling\n"
    )
    if cli("0.8.0") != 0:
        FAILURES.append("cli: minor listed package drop rejected")
    if cli("0.7.2") == 0:
        FAILURES.append("cli: patch package drop accepted")

if FAILURES:
    print("\n".join(FAILURES), file=sys.stderr)
    sys.exit(1)
print("release removal list tests passed")
