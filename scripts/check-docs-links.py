#!/usr/bin/env python3
"""Check front-door Markdown links plus knowledge, guide and research bodies.

Release notes are front-door surfaces, so `docs/releases/*.md` is read from
the directory rather than maintained by hand; a new note is checked on
arrival. The check stays quiet by default: the resolved-path list only
prints with `--verbose` (`effigy qa:docs:links --verbose`), and a failure
finishes with a short per-link summary. The whole-repository link and
anchor check is `effigy skill run northstar/cut -- check-links`.
"""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parent.parent

FRONT_DOOR = [
    "README.md",
    "AGENTS.md",
    "CHANGELOG.md",
    "CONTRIBUTING.md",
    "SECURITY.md",
    "SUPPORT.md",
    "docs/README.md",
]

# Every release note is a front-door surface, so the list is read from the
# directory rather than maintained by hand; a new note is checked on arrival.
RELEASE_DIR = ROOT / "docs/releases"

CORPUS_DIRS = (
    ROOT / "docs/knowledge",
    ROOT / "docs/guides",
    ROOT / "docs/research",
)

BROKEN_LINK = re.compile(r"broken link:\s+(.*?)\s+->\s+(.*?)\s+\((.*)\)\s*$")


def fail(message: str) -> None:
    print(f"docs link check failed: {message}", file=sys.stderr)
    raise SystemExit(1)


def release_markdown() -> list[str]:
    if not RELEASE_DIR.is_dir():
        fail(f"missing release directory {RELEASE_DIR.relative_to(ROOT)}")
    files = [path for path in RELEASE_DIR.glob("*.md") if path.is_file()]
    return sorted(path.relative_to(ROOT).as_posix() for path in files)


def corpus_markdown() -> list[str]:
    files: list[Path] = []
    for directory in CORPUS_DIRS:
        if not directory.is_dir():
            fail(f"missing corpus directory {directory.relative_to(ROOT)}")
        files.extend(path for path in directory.rglob("*.md") if path.is_file())
    return sorted(path.relative_to(ROOT).as_posix() for path in files)


def shorten(text: str) -> str:
    """Rewrite absolute checkout paths as repo-relative for short output."""
    root = ROOT.as_posix()
    return text.replace(root + "/", "").replace(root, ".")


def parse_broken(lines: list[str]) -> list[tuple[str, str, str]]:
    """Collect (file, target, reason) triples from link-checker output."""
    broken: list[tuple[str, str, str]] = []
    for line in lines:
        match = BROKEN_LINK.search(line)
        if match is None:
            continue
        source, target, reason = (shorten(part) for part in match.groups())
        if (source, target, reason) not in broken:
            broken.append((source, target, reason))
    return broken


# Lines that open a fresh diagnostic section. Anything else that follows a
# `resolved paths:` opener is a wrapped continuation of the path list.
DIAGNOSTIC_STARTS = (
    "[error]",
    "[warning]",
    "[info]",
    "cause:",
    "link check",
    "next:",
    "resolved paths:",
)


def without_resolved_paths(lines: list[str]) -> list[str]:
    """Drop the resolved-path list, including its wrapped continuations."""
    kept: list[str] = []
    in_paths = False
    for line in lines:
        stripped = line.strip()
        if stripped.startswith("resolved paths:"):
            in_paths = True
            continue
        if in_paths:
            if stripped and not stripped.startswith(DIAGNOSTIC_STARTS):
                continue
            in_paths = False
        kept.append(line)
    return kept


def print_summary(broken: list[tuple[str, str, str]]) -> None:
    files = sorted({source for source, _, _ in broken})
    print(
        f"docs link check failed: {len(broken)} broken link(s) "
        f"in {len(files)} file(s):",
        file=sys.stderr,
    )
    for source, target, reason in broken:
        print(f"  {source} -> {target} ({reason})", file=sys.stderr)


def report(returncode: int, stdout: str, stderr: str, verbose: bool) -> int:
    out_lines = stdout.splitlines()
    err_lines = stderr.splitlines()
    if verbose:
        if out_lines:
            print(shorten("\n".join(out_lines)))
        if err_lines:
            print(shorten("\n".join(err_lines)), file=sys.stderr)
    else:
        for line in without_resolved_paths(out_lines):
            print(shorten(line))
        sys.stdout.flush()
        for line in without_resolved_paths(err_lines):
            print(shorten(line), file=sys.stderr)
    if returncode != 0:
        broken = parse_broken([*out_lines, *err_lines])
        if broken:
            print_summary(broken)
        else:
            print(
                "docs link check failed: unparsed failure output above",
                file=sys.stderr,
            )
    return returncode


def main(argv: list[str] | None = None) -> None:
    args = list(sys.argv[1:] if argv is None else argv)
    verbose = False
    if "--verbose" in args:
        verbose = True
        args.remove("--verbose")
    if args:
        fail(f"unknown argument: {' '.join(args)} (only --verbose is supported)")
    front_door = [*FRONT_DOOR, *release_markdown()]
    ordered: list[str] = []
    seen: set[str] = set()
    for relative in [*front_door, *corpus_markdown()]:
        if relative in seen:
            continue
        path = ROOT / relative
        if not path.is_file():
            fail(f"missing {relative}")
        seen.add(relative)
        ordered.append(relative)

    front_door_count = sum(1 for path in front_door if path in seen)
    corpus_count = len(ordered) - front_door_count
    print(
        f"docs link check: {front_door_count} front-door + "
        f"{corpus_count} corpus Markdown files",
        flush=True,
    )
    try:
        proc = subprocess.run(
            ["effigy", "docs", "check", "links", *ordered],
            cwd=ROOT,
            check=False,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
    except FileNotFoundError:
        fail("effigy is not on PATH")
    raise SystemExit(report(proc.returncode, proc.stdout, proc.stderr, verbose))


if __name__ == "__main__":
    main()
