#!/usr/bin/env python3
"""Print whether the PR needs the complete macOS process suite."""

import os
import re
import subprocess
import sys
from pathlib import PurePosixPath

# Shared platform implementations plus the production and test inputs of the
# five ci-process binaries. Keep their supporting fixture directories here when
# adding a binary to .config/nextest.toml.
PLATFORM_PREFIXES = (
    ".github/",
    ".cargo/",
    ".config/",
    "scripts/",
    "crates/swallowtail-host-local/",
    "crates/swallowtail-testkit/src/",
    "crates/swallowtail-adapter-claude-agent/sidecar/",
    "crates/swallowtail-adapter-claude-agent/src/sdk.",
    "crates/swallowtail-adapter-claude-agent/src/sdk/",
    "crates/swallowtail-adapter-claude-agent/tests/claude_agent_sdk_driver",
    "crates/swallowtail-adapter-claude-agent/tests/claude_agent_sdk_sidecar_asset",
    "crates/swallowtail-adapter-claude-agent/tests/sdk_support/",
    "crates/swallowtail-adapter-claude-agent/tests/sidecar_asset_support/",
    "crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk/",
    "crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-",
    "crates/swallowtail-adapter-pi/evidence/",
    "crates/swallowtail-adapter-pi/sidecar/",
    "crates/swallowtail-adapter-pi/src/driver",
    "crates/swallowtail-adapter-pi/src/sidecar",
    "crates/swallowtail-adapter-pi/tests/sidecar_driver",
    "crates/swallowtail-adapter-pi/tests/support/",
    "crates/swallowtail-adapter-pi/tests/fixtures/",
    "crates/swallowtail-adapter-opencode/src/managed/",
)
RUNTIME_PREFIXES = (
    "attachment/materialization",
    "bounded_teardown",
    "cancellation",
    "guarded_",
    "host_",
    "installed_",
    "line_pump",
    "ndjson",
    "process_",
    "reap_guardian",
    "registered_tool",
    "resource",
    "session_cleanup",
    "watcher",
    "working_",
)
RUNTIME_SRC = "crates/swallowtail-runtime/src/"
BUILD_FILES = {
    ".gitmodules",
    "Cargo.lock",
    "Cargo.toml",
    "build.rs",
    "clippy.toml",
    "effigy.toml",
    "rust-toolchain",
    "rust-toolchain.toml",
    "package.json",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lock",
    "bun.lockb",
}
PLATFORM_COMPONENT = re.compile(
    r"(?:^|[_-])(?:macos|darwin|unix|linux|windows|sandbox|launch|spawn|"
    r"process|teardown|cleanup|courier|supervision)(?:$|[._-])"
)
# Check both snapshots of changed source files for platform code whose filename
# is generic. grep's patterns are POSIX EREs.
PLATFORM_CODE = (
    r"cfg[!(].*(unix|windows|target_(os|family|arch|vendor))|"
    r"os::(unix|windows|fd)::|"
    r"(libc|nix|rustix)::|std::process::Command|tokio::process|"
    r"HostProcess|ProcessLaunch|HostExecutable|sandbox-exec|node:child_process|process\.platform"
)
SOURCE_SUFFIXES = {".rs", ".js", ".cjs", ".mjs", ".ts", ".c", ".h", ".cc", ".swift"}
NATIVE_SUFFIXES = {
    ".c",
    ".h",
    ".cc",
    ".cpp",
    ".m",
    ".mm",
    ".swift",
    ".node",
    ".dylib",
    ".so",
}


def platform_path(path):
    if path.suffix in {".md", ".rst", ".adoc"}:
        return False
    name = path.as_posix()
    return (
        name == "config/pins.env"
        or path.name in BUILD_FILES
        or path.suffix in NATIVE_SUFFIXES
        or name.startswith(PLATFORM_PREFIXES)
        or (
            name.startswith(RUNTIME_SRC)
            and name[len(RUNTIME_SRC) :].startswith(RUNTIME_PREFIXES)
        )
        or (
            path.parts[0] == "crates"
            and any(map(PLATFORM_COMPONENT.search, path.parts[2:]))
        )
    )


def git(*args, check=True):
    return subprocess.run(
        ["git", "--no-replace-objects", "--literal-pathspecs", *args],
        check=check,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )


def requires_macos(base, head):
    if not all(re.fullmatch(r"[0-9a-f]{40}", ref) for ref in (base, head)):
        raise ValueError("missing or invalid PR commit SHA")
    if git("rev-parse", "--is-shallow-repository").stdout != b"false\n":
        raise ValueError("shallow repository")
    merge_bases = git("merge-base", "--all", base, head).stdout.splitlines()
    if len(merge_bases) != 1:
        raise ValueError("PR diff needs a unique merge base")

    ancestor = merge_bases[0].decode("ascii")
    # Disabling rename detection exposes both names and handles deletions.
    # NUL delimiters preserve spaces, newlines and non-UTF-8 path bytes.
    diff = git(
        "diff",
        "--name-only",
        "-z",
        "--no-renames",
        "--no-relative",
        "--no-ext-diff",
        "--ignore-submodules=none",
        ancestor,
        head,
        "--",
    ).stdout
    if diff and not diff.endswith(b"\0"):
        raise ValueError("incomplete PR path list")

    changed = [os.fsdecode(name) for name in diff.split(b"\0")[:-1]]
    paths = [PurePosixPath(name) for name in changed]
    if any(map(platform_path, paths)):
        return True

    sources = [
        name for name, path in zip(changed, paths) if path.suffix in SOURCE_SUFFIXES
    ]
    if sources:
        for revision in (ancestor, head):
            match = git(
                "grep",
                "-q",
                "-I",
                "-E",
                PLATFORM_CODE,
                revision,
                "--",
                *sources,
                check=False,
            )
            if match.returncode not in (0, 1):
                raise ValueError("could not inspect changed sources")
            if match.returncode == 0:
                return True
    return False


def main():
    try:
        if len(sys.argv) != 3:
            raise ValueError("expected base and head SHAs")
        required = requires_macos(*sys.argv[1:])
    except (ValueError, OSError, subprocess.CalledProcessError):
        # An unavailable or incomplete diff takes the full-coverage path.
        print(
            "PR diff unavailable or incomplete. Running full macOS coverage.",
            file=sys.stderr,
        )
        required = True
    print("true" if required else "false")


if __name__ == "__main__":
    main()
