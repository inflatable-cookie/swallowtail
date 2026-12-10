#!/usr/bin/env python3
"""Hermetic tests for check-editorconfig-format.py.

Fixtures live in one TemporaryDirectory, so the test never writes into the
checkout. The last case runs the checker on the two repository files the SDK
startup-lookup format selector checks.
"""

import subprocess
import sys
import tempfile
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent.parent
CHECKER = SCRIPTS / "check-editorconfig-format.py"
REAL_FILES = [
    SCRIPTS / "claude-agent-sdk-startup-lookup.mjs",
    SCRIPTS / "tests" / "fixtures" / "sdk-startup-probes.mjs",
]
FAILURES = []


def check(*paths):
    return subprocess.run(
        [sys.executable, str(CHECKER), *map(str, paths)],
        capture_output=True,
        text=True,
    )


def expect_pass(label, paths):
    result = check(*paths)
    if result.returncode != 0:
        FAILURES.append(
            f"{label}: exit {result.returncode}, expected 0: {result.stderr.strip()}"
        )
    elif f"passed: {len(paths)} file(s)" not in result.stdout:
        FAILURES.append(f"{label}: unexpected stdout: {result.stdout.strip()!r}")


def expect_failure(label, paths, needle, status=1):
    result = check(*paths)
    if result.returncode != status:
        FAILURES.append(
            f"{label}: exit {result.returncode}, expected {status}: "
            f"{result.stderr.strip()}"
        )
    elif needle not in result.stderr:
        FAILURES.append(f"{label}: {needle!r} missing from {result.stderr.strip()!r}")


def write(directory, name, data):
    path = Path(directory) / name
    path.write_bytes(data)
    return path


def main():
    with tempfile.TemporaryDirectory(prefix="editorconfig-format-") as work:
        clean = write(work, "clean.mjs", b"if (ready) {\n  run();\n}\n")
        empty = write(work, "empty.mjs", b"")
        trailing = write(work, "trailing.mjs", b"run();  \n")
        carriage = write(work, "carriage.mjs", b"run();\r\n")
        no_final = write(work, "no-final.mjs", b"run();")
        odd_indent = write(work, "odd-indent.mjs", b"if (ready) {\n   run();\n}\n")
        tab_indent = write(work, "tab-indent.mjs", b"if (ready) {\n\trun();\n}\n")
        mark = write(work, "mark.mjs", b"\xef\xbb\xbfrun();\n")
        invalid = write(work, "invalid.mjs", b"run();\n\xff\n")

        expect_pass("clean file", [clean])
        expect_pass("empty file", [empty])
        expect_pass("several clean files", [clean, empty])
        expect_failure("trailing whitespace", [trailing], "trailing whitespace")
        expect_failure("carriage return", [carriage], "carriage return")
        expect_failure("missing final newline", [no_final], "missing final newline")
        expect_failure("odd indentation", [odd_indent], "not a multiple of 2")
        expect_failure("tab indentation", [tab_indent], "tab in indentation")
        expect_failure("byte-order mark", [mark], "byte-order mark")
        expect_failure("invalid utf-8", [invalid], "invalid utf-8 at byte 7")

        mixed = check(clean, trailing)
        if mixed.returncode != 1:
            FAILURES.append(f"mixed files: exit {mixed.returncode}, expected 1")
        elif f"{trailing}:1: trailing whitespace" not in mixed.stderr:
            FAILURES.append(f"mixed files: wrong report: {mixed.stderr.strip()!r}")
        elif f"{clean}:" in mixed.stderr:
            FAILURES.append(
                f"mixed files: clean file was reported: {mixed.stderr.strip()!r}"
            )

        usage = [
            ("no paths", (), 2, "requires one or more file paths"),
            ("option", ("--fix", clean), 2, "unsupported option: --fix"),
            (
                "missing file",
                (Path(work) / "absent.mjs",),
                2,
                "not a regular file",
            ),
        ]
        for label, paths, status, needle in usage:
            expect_failure(label, paths, needle, status)

    expect_pass("repository startup-lookup files", REAL_FILES)

    if FAILURES:
        for failure in FAILURES:
            print(f"editorconfig format test failed: {failure}", file=sys.stderr)
        return 1
    print("editorconfig format checker tests passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
