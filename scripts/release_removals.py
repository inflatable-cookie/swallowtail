#!/usr/bin/env python3
"""Reviewed removal list shared by the route, front-door and API gates.

A patch line keeps every route and package the previous release tagged. A
new pre-1.0 minor line may drop one only when
`release-baselines/removals-<current>.txt` lists it. The list must match the
actual drops exactly: an unlisted drop fails, and so does a stale entry.

Each non-comment line is tab-separated:
`<route|package>\t<name>\t<ruling date YYYY-MM-DD>\t<reason>`.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

KINDS = ("route", "package")
DATE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
VERSION = re.compile(r"^(\d+)\.(\d+)\.(\d+)$")


class RemovalError(Exception):
    """A removal list is malformed or disagrees with the actual drops."""


def removals_path(root: Path, version: str) -> Path:
    return root / "release-baselines" / f"removals-{version}.txt"


def parse_removals(text: str, source: str) -> dict[str, set[str]]:
    """Returns listed names per kind; rejects malformed or duplicate rows."""
    listed: dict[str, set[str]] = {kind: set() for kind in KINDS}
    for number, line in enumerate(text.splitlines(), start=1):
        if not line.strip() or line.startswith("#"):
            continue
        fields = line.split("\t")
        if len(fields) != 4 or not all(field.strip() for field in fields):
            raise RemovalError(
                f"{source}:{number}: expected kind, name, ruling date and reason"
            )
        kind, name, ruling, _reason = fields
        if kind not in KINDS:
            raise RemovalError(f"{source}:{number}: unknown kind {kind!r}")
        if not DATE.fullmatch(ruling):
            raise RemovalError(f"{source}:{number}: ruling date must be YYYY-MM-DD")
        if name in listed[kind]:
            raise RemovalError(f"{source}:{number}: duplicate {kind} {name}")
        listed[kind].add(name)
    return listed


def load_removals(root: Path, version: str) -> dict[str, set[str]]:
    path = removals_path(root, version)
    if not path.is_file():
        return {kind: set() for kind in KINDS}
    return parse_removals(path.read_text(encoding="utf-8"), str(path.relative_to(root)))


def minor_line(version: str) -> tuple[int, int]:
    match = VERSION.fullmatch(version)
    if match is None:
        raise RemovalError(f"not a numeric release version: {version}")
    return int(match.group(1)), int(match.group(2))


def check_drops(
    kind: str,
    previous: set[str],
    current: set[str],
    listed: set[str],
    previous_version: str,
    current_version: str,
) -> None:
    """Raises RemovalError unless the drops from previous obey the policy."""
    dropped = previous - current
    if minor_line(previous_version) == minor_line(current_version):
        if listed:
            raise RemovalError(
                f"patch v{current_version} may not list {kind} removals: {sorted(listed)}"
            )
        if dropped:
            raise RemovalError(
                f"patch v{current_version} drops tagged v{previous_version} "
                f"{kind}s: {sorted(dropped)}"
            )
        return
    unlisted = dropped - listed
    stale = listed - dropped
    if unlisted or stale:
        raise RemovalError(
            f"v{current_version} {kind} removals must match drops from "
            f"v{previous_version} exactly: unlisted={sorted(unlisted)}, "
            f"stale={sorted(stale)}"
        )


def read_set(path: Path) -> set[str]:
    return {line.strip() for line in path.read_text(encoding="utf-8").splitlines() if line.strip()}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("kind", choices=KINDS)
    parser.add_argument("previous_file", type=Path)
    parser.add_argument("current_file", type=Path)
    parser.add_argument("previous_version")
    parser.add_argument("current_version")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent)
    args = parser.parse_args()
    try:
        listed = load_removals(args.root, args.current_version)[args.kind]
        check_drops(
            args.kind,
            read_set(args.previous_file),
            read_set(args.current_file),
            listed,
            args.previous_version,
            args.current_version,
        )
    except RemovalError as error:
        print(f"release removal check failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
