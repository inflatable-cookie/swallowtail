#!/usr/bin/env python3
"""Check the named files against the repository's declared text-layout rules.

The SDK startup-lookup format check used to run `eclint` with five explicit
EditorConfig rules. This script owns those rules instead, so the check runs on
the python3 every checkout already needs and never depends on a binary no
workflow, pin or bootstrap provides.

Rules, in the order a line is judged:
  * charset utf-8, with no byte-order mark;
  * end_of_line lf, with no carriage return;
  * trim_trailing_whitespace, no space or tab before a line end;
  * insert_final_newline, a non-empty file ends with a newline;
  * indent_style space and indent_size 2, so indentation is spaces in
    multiples of two.

Usage: check-editorconfig-format.py FILE...
Exit status: 0 clean, 1 violations found, 2 usage error or unreadable path.
"""

import sys
from pathlib import Path

INDENT_SIZE = 2
BYTE_ORDER_MARK = b"\xef\xbb\xbf"


def problems_in(data):
    """Return (line number, message) for every rule violation in one file."""
    problems = []
    if data.startswith(BYTE_ORDER_MARK):
        problems.append((1, "byte-order mark; charset is utf-8"))
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError as error:
        line = data.count(b"\n", 0, error.start) + 1
        problems.append((line, f"invalid utf-8 at byte {error.start}"))
        return problems

    lines = text.split("\n")
    if text.endswith("\n"):
        # The empty tail after the final newline is not a line of its own.
        lines.pop()
    elif text:
        problems.append((len(lines), "missing final newline"))

    for number, line in enumerate(lines, start=1):
        if "\r" in line:
            problems.append((number, "carriage return; end_of_line is lf"))
            line = line.replace("\r", "")
        content = line.rstrip(" \t")
        if content != line:
            problems.append((number, "trailing whitespace"))
        if not content:
            continue
        indent = len(content) - len(content.lstrip(" "))
        if content[indent : indent + 1] == "\t":
            problems.append((number, "tab in indentation; indent_style is space"))
        elif indent % INDENT_SIZE:
            problems.append(
                (
                    number,
                    f"indentation is {indent} spaces, not a multiple of {INDENT_SIZE}",
                )
            )
    return problems


def main(argv):
    paths = argv[1:]
    if not paths:
        print(
            "editorconfig format check requires one or more file paths",
            file=sys.stderr,
        )
        return 2
    for name in paths:
        if name.startswith("-"):
            print(
                f"editorconfig format check contains an unsupported option: {name}",
                file=sys.stderr,
            )
            return 2
        if not Path(name).is_file():
            print(
                f"editorconfig format check path is not a regular file: {name}",
                file=sys.stderr,
            )
            return 2

    failed = 0
    for name in paths:
        try:
            data = Path(name).read_bytes()
        except OSError as error:
            print(
                f"editorconfig format check cannot read {name}: {error}",
                file=sys.stderr,
            )
            return 2
        problems = problems_in(data)
        for number, message in problems:
            print(f"{name}:{number}: {message}", file=sys.stderr)
        failed += len(problems)

    if failed:
        print(
            f"editorconfig format check failed: {failed} violation(s) in "
            f"{len(paths)} file(s)",
            file=sys.stderr,
        )
        return 1
    print(f"editorconfig format check passed: {len(paths)} file(s)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
