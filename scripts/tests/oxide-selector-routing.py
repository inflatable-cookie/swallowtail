#!/usr/bin/env python3
"""Inventory and routing guard for Swallowtail's maintained Rust routes.

Run: `effigy validate:oxide-routing`.

Every maintained local Rust route uses Oxide. Tom's 2026-10-25 ruling, relayed
by the Oxide Supervisor, removed the per-selector `:cargo` escape selectors and
the project-specific runner escape: this guard fails on either coming back.
docs/guides/validation-tiers.md owns the rules. This guard classifies every
maintained selector and script that reaches Cargo:

* switched - the selector runs `bash scripts/oxide-rust.sh <same arguments>`,
  or runs a maintained script that routes its own Cargo commands through the
  helper on the same arguments;
* script - the selector runs one maintained script that owns its route
  (`SCRIPT_CLASSES`), including the private-target and temporary-workspace
  drivers that enter once through the helper's `--host-tool` mode;
* wrapper - the test-environment provisioner a selector may run before its
  helper route or maintained script; it never reaches Cargo itself, and the
  token after it must be the helper or a maintained routed script;
* delegated - a maintained script that reaches Cargo only by running another
  routed script;
* genuine - hosted CI, a route whose subject is the pinned original
  invocation, or a review/test of a Cargo invocation itself.

Anything else that spells Cargo is a routing defect, as is a `:cargo` escape
selector, the retired runner escape, a selector that passes `--host-tool`
itself instead of letting the tool own its one lease, a script that disagrees
with its classification, a drifted digest for a route that this guard freezes,
a private target without its ownership and cleanup, a foreign-workspace driver
without its own build directory, or a changed release include, workflow,
target ignore rule or agent block. It reads maintained files only, so it
proves wiring and classification, not that every routed route was executed.

Usage:
  oxide-selector-routing.py             check (nonzero on a defect), print the
                                        receipt
  oxide-selector-routing.py --inventory also print one row per classified
                                        selector or script
"""

import hashlib
import os
import re
import shlex
import subprocess
import sys
import tempfile
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError:
    tomllib = None

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "effigy.toml"
RELEASE_INCLUDE = ROOT / "config" / "release.toml"
GITIGNORE = ROOT / ".gitignore"
AGENTS = ROOT / "AGENTS.md"
WORKFLOWS = ROOT / ".github" / "workflows"
ACTIONS = ROOT / ".github" / "actions"
# The shell-syntax selector is one driver over these globs; they are the only
# list of shell scripts, so the coverage check reads them from the driver.
SHELL_LINT_DRIVER = ROOT / "scripts" / "check-script-lint.sh"
SHELL_SYNTAX_COMMAND = ["bash", "scripts/check-script-lint.sh", "shell-syntax"]
SHELL_GLOB_PATTERNS = ("scripts/*.sh", "scripts/*/*.sh", "scripts/git-hooks/*")

# The routed workspace test recipe the release include documents.
RELEASE_TEST_RECIPE = (
    '# test = "nice -n 5 bash scripts/oxide-rust.sh nextest run '
    '--workspace --all-features --locked"'
)

# The retired escape forms. Both are checked by name so the guard names what
# came back rather than only that something did.
RETIRED_SIBLING_SUFFIX = ":cargo"
RETIRED_RUNNER_ESCAPE = "SWALLOWTAIL_RUST_RUNNER"
EFFIGY_ESCAPE = "EFFIGY_OXIDE_ESCAPE"

HELPER = "scripts/oxide-rust.sh"
# A test-environment provisioner a selector may run before its helper route.
# It only puts the pinned runtime on PATH and then execs its arguments, so it
# cannot hide a Cargo call: the helper tail behind it is still fully
# validated, and the wrapper itself is classified below as reaching no Cargo.
PINNED_NODE_WRAPPER = "scripts/ensure-pinned-node.sh"
PINNED_NODE_PREFIX = "bash scripts/ensure-pinned-node.sh --"
ALLOWED_VERBS = (
    "check",
    "clippy",
    "nextest",
    "test",
    "build",
    "fmt",
    "deny",
    "machete",
    "doc",
    "metadata",
    "public-api",
)
# Environment assignments a selector may put before its route. `nice` similarly
# runs the whole route at reduced priority.
SELECTOR_ENV = re.compile(r"""^[A-Za-z_][A-Za-z0-9_]*=(?:"[^"]*"|'[^']*'|[^\s]+)$""")
SELECTOR_ENV_NAMES = ("RUSTUP_TOOLCHAIN", "SWALLOWTAIL_LIVE_", "RUSTDOCFLAGS")

# Selectors whose subject is the pinned original invocation, or which a review
# keeps on plain Cargo on purpose.
GENUINE = {
    "validate:format-selectors:test": (
        "scripts/tests/format-selectors.sh",
        "its subject is the exact `cargo fmt` argument list, so it takes "
        "Effigy's one-run escape and asserts the plain-Cargo argv rather than "
        "a routed one",
    ),
}

# Selectors that run a maintained proof of the routing itself, with the reason
# each is not a product route.
PROOF_SELECTORS = {
    "validate:oxide-routing": "the hermetic routing proof of the shared helper",
}

# Maintained scripts that reach Cargo, with the class each must keep.
SCRIPT_CLASSES = {
    HELPER: "helper",
    "scripts/check-msrv.sh": "switched",
    "scripts/check-package-metadata.sh": "switched",
    "scripts/check-release-floor.sh": "switched",
    "scripts/format-packages.sh": "switched",
    "scripts/generate-public-api-baseline.sh": "switched",
    "scripts/validate-focused-packages.sh": "switched",
    "scripts/validation/package-scope.sh": "switched",
    "scripts/check-public-api.sh": "delegated",
    "scripts/run-claude-agent-sdk-trusted-native.sh": "switched",
    "scripts/run-stress.sh": "switched",
    "scripts/run-with-owned-cargo-target.sh": "private-build",
    "scripts/verify-affected-packages.sh": "foreign-workspace",
    "scripts/verify-lease-api-fixture.sh": "foreign-workspace",
    "scripts/verify-source-consumer.sh": "foreign-workspace",
    "scripts/verify-consumers.sh": "foreign-workspace",
    "scripts/ensure-pinned-node.sh": "wrapper",
    "scripts/tests/format-selectors.sh": "genuine",
    "scripts/tests/oxide-rust-routing.sh": "fake-proof",
    "scripts/tests/validation-selectors.sh": "switched",
}

SCRIPT_REASONS = {
    "helper": (
        "the shared routing helper: the only place that spells plain Cargo, "
        "and the owner of Effigy's escape and the CI branch"
    ),
    "switched": "routes its Cargo commands through scripts/oxide-rust.sh",
    "delegated": "reaches Cargo only by running another routed script",
    "host-tool": (
        "Cargo-running tool: re-executes itself once through the helper's "
        "host-tool mode, so it holds one `oxide exec --` lease"
    ),
    "foreign-workspace": (
        "private-target or temporary-workspace proof: one `oxide exec --` "
        "lease, its own target and its own build directory for workspaces "
        "outside this checkout"
    ),
    "private-build": (
        "private run-owned target and build directory: a shared build "
        "directory keeps a stale compiled `CARGO_BIN_EXE_*` path from an "
        "earlier run's target (Oxide dogfood finding)"
    ),
    "genuine": (
        "its subject is the Cargo invocation or a pinned original entry, so it "
        "keeps plain Cargo"
    ),
    "fake-proof": "hermetic proof of the helper with fake tools only",
    "wrapper": (
        "test-environment provisioner: puts the pinned runtime on PATH and "
        "then execs its arguments; it never reaches Cargo itself"
    ),
}

# Routes whose arguments and scope were frozen when they moved to Oxide:
# selector -> sha256 of its command list. A deliberate change updates the
# digest in the same commit, so an edited filter, package list, profile or test
# binary cannot pass as a routing-only change.
FROZEN_ROUTES = {
    "check:lease-api-fixture": "c6fdb7bbbb927e11739933b34e77139bd7692efc9e6514ed28ab9a7195fc724c",
    "check:sdk-courier-timeout": "ba9f90cf3dd74e199741424b90bb59f2f9aad70804770ccd3b72b1333b56a7ed",
    "package:release-floor": "0cb71d915a9fe88738d5aaa5ce1e2ca84e50aedc931de4c77d409c5afcd50aea",
    "package:source-consumer": "ba60e274b11fcd880914c93f8a9668d54dc3c5755e694cccd8748aa226abc123",
    "package:verify-affected": "7bf8687e2b046979607f0f126b3d9b18a811ed4d4db0fd9cdbefde747a890d27",
    "test:rust": "8ecf3bd5e7ba968f949c568622c5deabc10c772f1a486aebad22d9e65e7f0d01",
    "validate:current-claude-agent-sdk-node": "0ff825985b102418cf7c853a18984a6575aae5d437ac6a43f30d8ec7380b7bf5",
    "validate:focused": "c14780de9a78c0e78c9badd6ff76fee8910471c2067691a5fd51c27ac5d7571b",
    "validate:sdk-courier-idle": "e4bdf483c42adbfe9e4ebbc4a61d75b1535ad8f48eadcfb17f6bcce372bd8b7c",
    "validate:sdk-courier-timeout": "bdc01d22055401265f45652d6312a7a8ee05ca974d027a6ff7d8108ebd3e53a1",
    "validate:sdk-registered-lifetime": "0f4230e46fdbc58de4812bf77075977036521e72e79edec2d1059da28174e354",
    "validate:sdk-unsolicited-close": "0a0ee775a6fcb39fd05435acdb97ec5da39a322df26ef6c39c6a78ed59c1d210",
}

CARGO_WORD = "cargo"
SAFE_PRECEDING = {"nice", "env", "time", "timeout", "exec", "sudo"}
ENV_ASSIGNMENT = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*=")
HELPER_INVOCATION = re.compile(r"(?<![A-Za-z0-9_./-])bash scripts/oxide-rust\.sh ")
ENV_TOKENS = re.compile(r"""[A-Za-z_][A-Za-z0-9_]*=(?:"[^"]*"|'[^']*'|[^\s]+)""")
SCRIPT_REFERENCE = re.compile(r"(?<![A-Za-z0-9_./-])(scripts/[A-Za-z0-9_./-]+\.sh)")


class RoutingDefect(Exception):
    pass


def fail(message):
    raise RoutingDefect(message)


def unquote(text):
    """Decode one TOML basic string, including its backslash escapes."""
    if len(text) < 2 or not text.startswith('"') or not text.endswith('"'):
        fail("unsupported TOML string shape: %r" % text)
    body = text[1:-1]
    decoded = []
    index = 0
    escapes = {
        '"': '"',
        "\\": "\\",
        "n": "\n",
        "t": "\t",
        "r": "\r",
        "b": "\b",
        "f": "\f",
    }
    while index < len(body):
        character = body[index]
        if character != "\\":
            decoded.append(character)
            index += 1
            continue
        index += 1
        if index >= len(body):
            fail("truncated escape in %r" % text)
        escape = body[index]
        if escape in escapes:
            decoded.append(escapes[escape])
            index += 1
            continue
        if escape in ("u", "U"):
            width = 4 if escape == "u" else 8
            digits = body[index + 1 : index + 1 + width]
            if len(digits) != width:
                fail("short unicode escape in %r" % text)
            decoded.append(chr(int(digits, 16)))
            index += 1 + width
            continue
        fail("unsupported escape \\%s in %r" % (escape, text))
    return "".join(decoded)


def parse_array(lines, index):
    elements = []
    cursor = index + 1
    while cursor < len(lines):
        stripped = lines[cursor].strip()
        if stripped == "]":
            return elements, cursor
        if stripped.startswith("{"):
            if stripped.endswith(","):
                stripped = stripped[:-1]
            if not stripped.endswith("}"):
                fail("unsupported multi-line inline table: %r" % lines[cursor])
            elements.append(None)
        elif stripped.startswith('"'):
            if stripped.endswith(","):
                stripped = stripped[:-1]
            elements.append(unquote(stripped))
        else:
            fail("unsupported array line in [tasks]: %r" % lines[cursor])
        cursor += 1
    fail("unterminated array in [tasks]")


def parse_tasks_tomllib(path):
    data = tomllib.loads(path.read_text(encoding="utf-8"))
    raw_tasks = data.get("tasks", {})
    if not isinstance(raw_tasks, dict):
        fail("[tasks] must be a TOML table")
    tasks = {}
    for name, value in raw_tasks.items():
        if isinstance(value, dict):
            # A [tasks."name"] table carries its command in `run`; its other
            # keys (platform, group, description, visibility) hold no route.
            value = value.get("run")
            if value is None:
                tasks[name] = [None]
                continue
        if isinstance(value, str):
            tasks[name] = [value]
        elif isinstance(value, list):
            elements = []
            for item in value:
                if isinstance(item, str):
                    elements.append(item)
                elif isinstance(item, dict):
                    elements.append(None)
                else:
                    fail("unsupported array element for %s: %r" % (name, item))
            tasks[name] = elements
        elif isinstance(value, dict):
            tasks[name] = [None]
        else:
            fail("unsupported value for %s: %r" % (name, value))
    return tasks


def parse_task_table(lines, index, name, tasks):
    """Read the `run` of one [tasks."name"] table; other keys hold no route."""
    if name in tasks:
        fail("duplicate selector: %s" % name)
    tasks[name] = [None]
    while index < len(lines) and not lines[index].startswith("["):
        match = re.match(r"^run = (.+)$", lines[index])
        if match:
            rest = match.group(1)
            if rest.startswith('"'):
                tasks[name] = [unquote(rest)]
            elif rest.strip() == "[":
                tasks[name], index = parse_array(lines, index)
            else:
                fail("unsupported run value for %s: %r" % (name, rest))
        index += 1
    return index


def parse_tasks_fallback(path):
    lines = path.read_text().splitlines()
    tasks = {}
    in_tasks = False
    index = 0
    while index < len(lines):
        line = lines[index]
        if line.startswith("["):
            in_tasks = line.strip() == "[tasks]"
            table = re.match(r'^\[tasks\."([^"]+)"\]$', line.strip())
            if table:
                index = parse_task_table(lines, index + 1, table.group(1), tasks)
                continue
            index += 1
            continue
        if not in_tasks:
            index += 1
            continue
        if not line.strip() or line.lstrip().startswith("#"):
            index += 1
            continue
        match = re.match(r'^"([^"]+)" = (.+)$', line)
        if not match:
            fail("unparsed [tasks] line: %r" % line)
        name, rest = match.group(1), match.group(2)
        if name in tasks:
            fail("duplicate selector: %s" % name)
        if rest.startswith('"'):
            tasks[name] = [unquote(rest)]
            index += 1
        elif rest.strip() == "[":
            tasks[name], index = parse_array(lines, index)
            index += 1
        elif rest.strip().startswith("{") and rest.strip().endswith("}"):
            tasks[name] = [None]
            index += 1
        else:
            fail("unsupported value for %s: %r" % (name, rest))
    return tasks


def parse_tasks(path):
    if tomllib is not None:
        return parse_tasks_tomllib(path)
    return parse_tasks_fallback(path)


def command_word(command):
    words = shlex.split(command)
    for position, word in enumerate(words):
        if position == 0 and ENV_ASSIGNMENT.match(word):
            continue
        return word
    return None


def spells_cargo(command):
    return command_word(command) == CARGO_WORD


def helper_prefix_and_tail(command):
    """Split one helper invocation into its env prefix and its arguments."""
    match = HELPER_INVOCATION.search(command)
    if match is None:
        return None
    prefix = command[: match.start()]
    tail = command[match.end() :]
    residue = ENV_TOKENS.sub("", prefix).strip()
    if residue and residue != PINNED_NODE_PREFIX:
        fail("unsupported prefix before the helper: %r" % command)
    for assignment in ENV_TOKENS.findall(prefix):
        name = assignment.split("=", 1)[0]
        allowed = any(
            name == prefix_name or name.startswith(prefix_name)
            for prefix_name in SELECTOR_ENV_NAMES
        )
        if not allowed:
            fail(
                "selector routes through the helper with an unlisted environment "
                "assignment %s: %r" % (name, command)
            )
    return tail


def check_helper_command(command):
    """One selector's helper route: verb, no `+toolchain`, no second lease."""
    tail = helper_prefix_and_tail(command)
    if tail is None:
        fail("not a helper invocation: %r" % command)
    if "--host-tool" in tail.split():
        fail(
            "selector passes --host-tool itself; a Cargo-running tool owns its "
            "one lease inside the tool, so the selector is not the place for it: "
            "%r" % command
        )
    verb = tail.split(" ", 1)[0]
    if verb not in ALLOWED_VERBS:
        fail("switched command routes an unsupported verb: %r" % command)
    if tail.split(" ", 1)[1:2] and tail.split(" ")[1].startswith("+"):
        fail(
            "helper route carries a leading `+toolchain`; a pin travels as "
            "RUSTUP_TOOLCHAIN=<name> for this route: %r" % command
        )


def script_path(command):
    """The maintained script one selector runs, if any."""
    words = shlex.split(command)
    position = 0
    while position < len(words) and ENV_ASSIGNMENT.match(words[position]):
        position += 1
    if position < len(words) and words[position] in ("nice",):
        position += 1
        while position < len(words) and words[position].startswith("-"):
            position += 2
    if position < len(words) and words[position] == "env":
        position += 1
        while position < len(words) and ENV_ASSIGNMENT.match(words[position]):
            position += 1
    while (
        position + 2 < len(words)
        and words[position] in ("bash", "sh")
        and words[position + 1] == PINNED_NODE_WRAPPER
        and words[position + 2] == "--"
    ):
        # A test-environment provisioner precedes the routed script; the
        # helper invocation behind it is still validated where present.
        position += 3
    if position + 1 >= len(words):
        return None
    if words[position] not in ("bash", "sh"):
        return None
    candidate = words[position + 1]
    if not candidate.endswith(".sh"):
        return None
    return candidate


def wrapper_tail(command):
    """The argument words after a leading provisioning-wrapper invocation.

    Returns None when the selector does not start with the wrapper (after
    any environment assignments), so checks scoped to the wrapper leave
    every other selector alone.
    """
    try:
        words = shlex.split(command)
    except ValueError:
        return None
    position = 0
    while position < len(words) and ENV_ASSIGNMENT.match(words[position]):
        position += 1
    if (
        position + 3 <= len(words)
        and words[position] in ("bash", "sh")
        and words[position + 1] == PINNED_NODE_WRAPPER
        and words[position + 2] == "--"
    ):
        return words[position + 3 :]
    return None


def script_cargo_lines(path):
    """Lines in a shell script that run `cargo` as a command word."""
    found = []
    for number, line in enumerate(path.read_text().splitlines(), 1):
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        try:
            words = shlex.split(stripped, comments=True)
        except ValueError:
            words = stripped.split()
        for position, word in enumerate(words):
            if word != CARGO_WORD:
                continue
            preceding = words[:position]
            if all(
                item in SAFE_PRECEDING
                or item.isdigit()
                or item.startswith("-")
                or (ENV_ASSIGNMENT.match(item) and not item.startswith("="))
                for item in preceding
            ):
                found.append((number, " ".join(words[position : position + 3])))
            break
    return found


def check_no_retired_escapes(tasks):
    text = MANIFEST.read_text()
    if RETIRED_RUNNER_ESCAPE in text:
        fail(
            "the retired project escape %s is back in effigy.toml; Effigy's "
            "%s=cargo is the only local escape" % (RETIRED_RUNNER_ESCAPE, EFFIGY_ESCAPE)
        )
    if EFFIGY_ESCAPE in text:
        fail(
            "%s must not be persisted in effigy.toml; it is a one-run "
            "environment escape" % EFFIGY_ESCAPE
        )
    for name in tasks:
        if name.endswith(RETIRED_SIBLING_SUFFIX):
            fail(
                "%s is a plain-Cargo escape selector; those were removed, so "
                "route the selector through Oxide or delete it" % name
            )


def check_frozen_routes(tasks):
    for name, digest in FROZEN_ROUTES.items():
        if name not in tasks:
            fail("frozen route %s no longer exists" % name)
        commands = [command for command in tasks[name] if command is not None]
        actual = hashlib.sha256("\x00".join(commands).encode("utf-8")).hexdigest()
        if actual != digest:
            fail(
                "frozen route %s changed its command list; review the scope, "
                "filter, profile and package list, then refresh its digest "
                "deliberately (actual %s)" % (name, actual)
            )


def classify_selectors(tasks):
    observed = {}
    for name, commands in tasks.items():
        strings = [command for command in commands if command is not None]
        helpers = [command for command in strings if HELPER_INVOCATION.search(command)]
        cargo = [command for command in strings if spells_cargo(command)]
        scripts = [command for command in strings if script_path(command)]

        if name in GENUINE:
            script, genuine_reason = GENUINE[name]
            words = shlex.split(strings[0]) if strings else []
            if len(strings) != 1 or words[:2] != ["bash", script]:
                fail("genuine route %s no longer runs %s" % (name, script))
            if cargo or helpers:
                fail("genuine route %s must stay on plain Cargo" % name)
            observed[name] = ("genuine", genuine_reason)
            continue

        if cargo:
            fail(
                "selector %s spells a Cargo command but is neither routed nor a "
                "documented genuine exception" % name
            )

        for command in strings:
            if "--host-tool" in shlex.split(command):
                fail(
                    "selector %s passes --host-tool itself; the tool owns its "
                    "one lease inside the tool" % name
                )

        for command in strings:
            tail = wrapper_tail(command)
            if tail is None:
                continue
            if tail[:2] == ["bash", HELPER]:
                continue
            if (
                len(tail) >= 2
                and tail[0] in ("bash", "sh")
                and SCRIPT_CLASSES.get(tail[1])
                in (
                    "switched",
                    "delegated",
                    "host-tool",
                    "private-build",
                    "foreign-workspace",
                )
            ):
                continue
            if tail[:1] == [CARGO_WORD]:
                fail(
                    "selector %s hides a Cargo command behind the "
                    "provisioning wrapper without a helper invocation or a "
                    "maintained routed script: %r" % (name, command)
                )
            fail(
                "selector %s runs the provisioning wrapper without a helper "
                "invocation or a maintained routed script behind it: %r"
                % (name, command)
            )

        if helpers:
            for command in helpers:
                check_helper_command(command)
            observed[name] = ("switched", "ordinary local Rust route")
            continue

        if scripts:
            routed = []
            for command in scripts:
                path = script_path(command)
                kind = SCRIPT_CLASSES.get(path)
                if kind is None:
                    continue
                if kind == "wrapper":
                    fail(
                        "selector %s runs %s without a routed script behind "
                        "it; the wrapper only provisions the test environment, "
                        "so it must precede a helper invocation or a maintained "
                        "routed script" % (name, path)
                    )
                if kind == "genuine":
                    fail(
                        "selector %s runs %s, which stays a genuine plain-Cargo "
                        "route; record the selector in GENUINE with its reason"
                        % (name, path)
                    )
                if kind in ("fake-proof", "helper"):
                    if name not in PROOF_SELECTORS:
                        fail(
                            "selector %s runs %s, which is not a product route"
                            % (name, path)
                        )
                    routed.append((path, "proof"))
                    continue
                routed.append((path, kind))
            if routed:
                kinds = {kind for _path, kind in routed}
                if kinds == {"proof"}:
                    observed[name] = (
                        "proof",
                        PROOF_SELECTORS[name],
                    )
                    continue
                observed[name] = (
                    "script",
                    "maintained script owns the route: "
                    + ", ".join(path for path, kind in routed if kind != "proof"),
                )
                continue
        # Any other selector runs no maintained Cargo route.

    return observed


def executable_lines(text):
    """The script's lines with comments and blanks removed."""
    return [
        line
        for line in text.splitlines()
        if line.strip() and not line.lstrip().startswith("#")
    ]


def check_scripts(referenced_scripts):
    observed = {}
    for path in sorted((ROOT / "scripts").rglob("*.sh")):
        relative = str(path.relative_to(ROOT))
        text = path.read_text()
        executable = "\n".join(executable_lines(text))
        has_helper = HELPER in executable
        has_exec = "oxide exec --" in executable
        cargo_lines = script_cargo_lines(path)
        expected = SCRIPT_CLASSES.get(relative)
        if expected == "wrapper":
            if has_helper or has_exec or cargo_lines:
                fail(
                    "%s provisions the test environment before a route, so "
                    "it must never reach Cargo itself" % relative
                )
            observed[relative] = (expected, SCRIPT_REASONS[expected])
            continue
        if not has_helper and not has_exec and not cargo_lines:
            continue
        if expected is None:
            fail(
                "maintained script reaches Cargo without a classification: %s"
                % relative
            )
        observed[relative] = (expected, SCRIPT_REASONS[expected])

        if RETIRED_RUNNER_ESCAPE in text:
            fail(
                "%s still names the retired %s escape"
                % (relative, RETIRED_RUNNER_ESCAPE)
            )

        if expected == "helper":
            if relative != HELPER:
                fail("only %s is the shared helper, not %s" % (HELPER, relative))
            for required in (
                EFFIGY_ESCAPE,
                "GITHUB_ACTIONS",
                "oxide exec --",
                "is not on PATH",
            ):
                if required not in text:
                    fail("%s lost %r from its routing contract" % (relative, required))
            if "cargo" not in text:
                fail("%s no longer names the plain-Cargo branch" % relative)
            continue

        if expected == "switched":
            if not has_helper:
                fail("%s is classified switched but never calls the helper" % relative)
            if cargo_lines:
                fail("%s still runs plain Cargo: %r" % (relative, cargo_lines))
            continue

        if expected == "delegated":
            if has_helper or has_exec or cargo_lines:
                fail("%s is classified delegated but reaches Cargo itself" % relative)
            delegated = [
                referenced
                for referenced in SCRIPT_REFERENCE.findall(text)
                if SCRIPT_CLASSES.get(referenced) in ("switched", "host-tool")
            ]
            if not delegated:
                fail("%s no longer runs a routed script" % relative)
            continue

        if expected in ("host-tool", "private-build", "foreign-workspace"):
            if not has_helper or "--host-tool" not in text:
                fail(
                    "%s must re-execute itself through the helper's --host-tool "
                    "mode for one lease" % relative
                )
            if has_exec:
                fail("%s bypasses the shared host-tool routing" % relative)
            if text.count(HELPER) != executable.count(HELPER):
                fail("%s mentions the helper only in comments" % relative)
            if executable.count(HELPER) != 1:
                fail(
                    "%s names the helper %d times; one tool takes exactly one "
                    "lease" % (relative, executable.count(HELPER))
                )
            if "SWALLOWTAIL_OXIDE_EXEC_CHILD" not in executable:
                fail("%s lost its re-exec guard, so it would lease twice" % relative)
            if "mktemp -d" not in text:
                fail("%s no longer creates its own scratch root" % relative)
            if "rm -rf" not in text and "task-owned fixture root" not in text:
                fail(
                    "%s neither removes its own scratch root nor reports it as "
                    "retained evidence" % relative
                )
            if expected == "private-build":
                for required in ("CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"):
                    if required not in text:
                        fail(
                            "%s needs its own %s: a per-run private target "
                            "cannot be honoured from a shared build directory"
                            % (relative, required)
                        )
            elif expected == "foreign-workspace":
                for required in ("CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"):
                    if required not in text:
                        fail(
                            "%s builds a workspace outside this checkout, so it "
                            "must keep its own %s inside its scratch root instead "
                            "of using this project's target or slot"
                            % (relative, required)
                        )
            if expected in ("private-build", "foreign-workspace"):
                # The installed `oxide exec` replaces an inherited
                # CARGO_TARGET_DIR with `<workspace>/target` before the tool
                # starts, so a private target only counts when the tool assigns
                # it after its own lease: an assignment before the re-exec guard
                # would be overwritten, and an assignment that never happens
                # leaves the checkout target in place.
                code = "\n".join(executable_lines(text))
                lease_at = code.find("SWALLOWTAIL_OXIDE_EXEC_CHILD")
                for variable in ("CARGO_TARGET_DIR=", "CARGO_BUILD_BUILD_DIR="):
                    assign_at = code.find(variable)
                    if assign_at == -1 or assign_at < lease_at:
                        fail(
                            "%s must assign its own %s inside the executed "
                            "route, after its re-exec guard: `oxide exec` "
                            "overwrites an inherited target before the tool "
                            "starts" % (relative, variable.rstrip("="))
                        )
            elif "CARGO_BUILD_BUILD_DIR" in text:
                fail(
                    "%s runs this checkout's own builds, so it keeps the held "
                    "slot's build directory" % relative
                )
            if relative == "scripts/run-with-owned-cargo-target.sh":
                for required in (
                    "swallowtail-sdk-courier.",
                    ".swallowtail-run-owned",
                    'export CARGO_TARGET_DIR="$target"',
                    'rm -rf -- "$target"',
                ):
                    if required not in text:
                        fail(
                            "%s lost its private-target custody: %r"
                            % (relative, required)
                        )
            if relative == "scripts/verify-source-consumer.sh":
                # The consumer fetches this repository back through `file://`
                # Git sources; a shared Cargo home keeps a stale copy of each.
                code = "\n".join(executable_lines(text))
                lease_at = code.find("SWALLOWTAIL_OXIDE_EXEC_CHILD")
                home_at = code.find('export CARGO_HOME="$release_tmp/')
                if home_at == -1 or home_at < lease_at:
                    fail(
                        "%s must export a CARGO_HOME inside its run-owned "
                        "root after its re-exec guard, so local Git fetches "
                        "never reach the shared Cargo Git cache" % relative
                    )
            continue

        if expected == "genuine":
            if has_helper:
                fail("%s must keep plain Cargo" % relative)
            continue

        if expected == "fake-proof":
            if cargo_lines:
                fail("%s invokes real Cargo instead of fake tools" % relative)
            if "mktemp -d" not in text:
                fail("%s no longer keeps its fakes in its own scratch root" % relative)
            continue

        fail("unknown script class %s for %s" % (expected, relative))

    for relative in SCRIPT_CLASSES:
        if relative in observed:
            continue
        if relative in referenced_scripts:
            observed[relative] = (
                SCRIPT_CLASSES[relative],
                SCRIPT_REASONS[SCRIPT_CLASSES[relative]],
            )
            continue
        fail(
            "stale script classification: %s is neither reached nor classified"
            % relative
        )
    return observed


def check_syntax_selector(tasks):
    """The routing syntax selector must reach every maintained shell script.

    The selector runs one driver over a glob, so the test checks the glob
    against the tree rather than a hand-kept list of scripts.
    """
    commands = [
        command
        for command in tasks.get("check:oxide-routing", [])
        if command is not None
    ]
    if not commands:
        fail("check:oxide-routing no longer exists")
    if not any(shlex.split(command) == SHELL_SYNTAX_COMMAND for command in commands):
        fail("check:oxide-routing no longer runs the shell-syntax glob driver")
    driver_text = SHELL_LINT_DRIVER.read_text()
    for pattern in SHELL_GLOB_PATTERNS:
        if pattern not in driver_text:
            fail(
                "%s no longer carries the shell glob %s"
                % (SHELL_LINT_DRIVER.name, pattern)
            )
    covered = set()
    for pattern in SHELL_GLOB_PATTERNS:
        covered |= {str(path.relative_to(ROOT)) for path in ROOT.glob(pattern)}
    every_shell_script = {
        str(path.relative_to(ROOT)) for path in (ROOT / "scripts").rglob("*.sh")
    }
    required = set(SCRIPT_CLASSES) | every_shell_script | {"scripts/git-hooks/pre-push"}
    missing = sorted(required - covered)
    if missing:
        fail(
            "the shell-syntax glob does not reach every maintained script: %s"
            % ", ".join(missing)
        )


def check_release_include():
    text = RELEASE_INCLUDE.read_text()
    if RELEASE_TEST_RECIPE not in text:
        fail("release include lost its routed workspace test recipe")
    for line in text.splitlines():
        stripped = line.strip().lstrip("#").strip()
        if re.match(r"^(?:nice -n 5\s+)?(?:env\s+\S+\s+)?cargo\s", stripped):
            fail(
                "release include keeps a plain-Cargo gate: %r; route it through "
                "the helper" % line.strip()
            )
    if 'fmt = "bash scripts/oxide-rust.sh fmt --all -- --check"' not in text:
        fail("release include lost its routed format gate")
    if 'metadata = "effigy package:metadata"' not in text:
        fail("release include lost its accepted gate shape")


def check_trusted_workflow_failures(text):
    guard = "if: ${{ always() && env.SDK240_TRUSTED_WORK != '' }}"
    if text.count(guard) != 2:
        fail("trusted SDK evidence steps must both guard missing setup")
    retry = text.split("          for attempt in 1 2 3; do\n", 1)[1].split(
        '          test "$(shasum', 1
    )[0]
    retry = "for attempt in 1 2 3; do\n" + retry
    collector = text.split("          import os,pathlib,json,shutil\n", 1)[1].split(
        "          PY", 1
    )[0]
    collector = "import os,pathlib,json,shutil\n" + "\n".join(
        line[10:] for line in collector.splitlines()
    )
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        fake = root / "curl"
        fake.write_text(
            "#!/bin/bash\n"
            'n=$(cat "$COUNT" 2>/dev/null || echo 0)\n'
            'n=$((n+1)); echo "$n" > "$COUNT"\n'
            'test ! -e "$archive" || exit 99\n'
            'echo partial > "$archive"\n'
            'if (( n < SUCCESS )); then exit "$FAILURE"; fi\n'
        )
        fake.chmod(0o755)
        env = dict(
            os.environ,
            PATH=str(root) + os.pathsep + os.environ["PATH"],
            archive=str(root / "archive"),
            COUNT=str(root / "count"),
            SWALLOWTAIL_EFFIGY_COMMIT="pinned",
        )
        for failure, success, expected, attempts in (
            (28, 3, 0, 3),
            (28, 4, 28, 3),
            (22, 4, 22, 1),
        ):
            (root / "count").unlink(missing_ok=True)
            (root / "archive").unlink(missing_ok=True)
            result = subprocess.run(
                ["bash", "-c", retry],
                env=dict(env, FAILURE=str(failure), SUCCESS=str(success)),
                capture_output=True,
                check=False,
            )
            if (
                result.returncode != expected
                or int((root / "count").read_text()) != attempts
            ):
                fail(
                    "trusted SDK archive retry did not preserve bounded transport failures"
                )
        (root / "result.json").write_text("later failure evidence")
        subprocess.run(
            [sys.executable, "-c", collector],
            check=True,
            env=dict(os.environ, SDK240_TRUSTED_WORK=str(root)),
        )
        if (root / "evidence" / "result.json").read_text() != "later failure evidence":
            fail("trusted SDK evidence was lost after a later failure")


def check_workflows():
    workflows = sorted(WORKFLOWS.glob("*.yml"))
    if not workflows:
        fail("no hosted workflow is checked; .github/workflows owns the CI route")
    for path in [*workflows, *sorted(ACTIONS.glob("*/action.yml"))]:
        workflow_bytes = path.read_bytes()
        text = workflow_bytes.decode()
        relative = str(path.relative_to(ROOT))
        if path.name == "sdk240-trusted-native.yml":
            check_trusted_workflow_failures(text)
            # Decision1ec44a26 v2: ordinary PR-triggered frozen original tests,
            # through the narrow Effigy selector, on disposable trusted hosts.
            # Effigy is built from its checksum-pinned source archive because
            # the released binary predates task platform support.
            # swallowtail#320 keeps an explicit workflow_dispatch for manual
            # re-runs while the pull_request filter stays narrowed to SDK paths.
            concurrency = (
                "concurrency:\n"
                "  group: sdk240-trusted-native-${{ github.event_name }}-${{ github.event.pull_request.number || github.run_id }}\n"
                "  cancel-in-progress: true\n"
            )
            if concurrency not in text:
                fail(
                    "trusted SDK workflow lost PR-scoped concurrency or dispatch isolation"
                )
            pins_path = ROOT / "config" / "pins.env"
            if not pins_path.is_file():
                fail("config/pins.env is missing")
            pins_text = pins_path.read_text()
            for key in (
                "SWALLOWTAIL_EFFIGY_COMMIT=",
                "SWALLOWTAIL_EFFIGY_ARCHIVE_DIGEST=",
                "SWALLOWTAIL_CURRENT_STABLE=",
                "SWALLOWTAIL_MSRV=",
            ):
                if key not in pins_text:
                    fail("config/pins.env lost required pin %s" % key)
            required = (
                "pull_request:",
                "- 'config/pins.env'",
                "contents: read",
                "persist-credentials: false",
                "timeout-minutes: 20",
                "effigy validate:claude-agent-sdk-trusted-native",
                "source config/pins.env",
                'archive="$tools/effigy-$SWALLOWTAIL_EFFIGY_COMMIT.tar.gz"',
                'test "$(shasum -a 256 "$archive" | cut -d\' \' -f1)" = "$SWALLOWTAIL_EFFIGY_ARCHIVE_DIGEST"',
            )
            effigy_install = (
                'cargo "+$SWALLOWTAIL_CURRENT_STABLE" install --debug --locked '
                '--path "$source" --root "$install_root"'
            )
            if text.count(effigy_install) != 1 or any(
                token not in text for token in required
            ):
                fail("trusted SDK original job lost the pinned Effigy installer")
            scrubbed = text.replace(effigy_install, "")
            if any(token in scrubbed for token in ("secrets:", "cargo ")):
                fail("trusted SDK original job routing/authority changed")
            continue
        scrubbed = text.replace("scripts/tests/oxide-selector-routing.py", "").replace(
            "scripts/tests/oxide-rust-routing.sh", ""
        )
        if "oxide" in scrubbed:
            fail(
                "%s must stay on plain Cargo: hosted runners have no Oxide and "
                "the helper owns the GITHUB_ACTIONS branch" % relative
            )
        if "cargo " not in text:
            fail("%s no longer runs a plain-Cargo CI route" % relative)


def check_gitignore():
    lines = [line.strip() for line in GITIGNORE.read_text().splitlines()]
    if "/target/" in lines:
        fail(
            "`.gitignore` keeps the directory-only `/target/` rule; a first "
            "conversion needs the exact non-directory `/target`"
        )
    if "/target" not in lines:
        fail("`.gitignore` does not ignore `/target`")
    if "/.oxide-outputs/" not in lines:
        fail("`.gitignore` lost the init-owned `/.oxide-outputs/` rule")
    for expected in ("/node_modules/", ".effigy", ".agents.local.env"):
        if expected not in lines:
            fail("`.gitignore` lost its %s rule" % expected)


def check_agent_block():
    text = AGENTS.read_text()
    if text.count("<!-- oxide:begin -->") != 1:
        fail("AGENTS.md must carry exactly one generated Oxide block")
    if text.count("<!-- oxide:end -->") != 1:
        fail("AGENTS.md must close the generated Oxide block once")
    block = text.split("<!-- oxide:begin -->", 1)[1].split("<!-- oxide:end -->", 1)[0]
    if "Write `oxide` wherever you would write `cargo`" not in block:
        fail("AGENTS.md Oxide block is not the generated guidance")
    if "Managed by `oxide init`" not in block:
        fail("AGENTS.md Oxide block lost its managed marker")
    for retired in (RETIRED_SIBLING_SUFFIX, RETIRED_RUNNER_ESCAPE):
        if retired in text:
            fail("AGENTS.md still names the retired %r routing form" % retired)


def main(argv):
    inventory = "--inventory" in argv
    unknown = [argument for argument in argv if argument != "--inventory"]
    if unknown:
        fail("unknown argument: %s" % " ".join(unknown))

    tasks = parse_tasks(MANIFEST)
    referenced_scripts = set()
    for commands in tasks.values():
        for command in commands:
            if command is None:
                continue
            for word in shlex.split(command):
                if word.startswith("scripts/") and word.endswith(".sh"):
                    referenced_scripts.add(word)
    check_no_retired_escapes(tasks)
    observed = classify_selectors(tasks)
    check_frozen_routes(tasks)
    for name in GENUINE:
        if name not in tasks:
            fail("stale genuine entry: %s no longer exists" % name)
    scripts = check_scripts(referenced_scripts)
    check_syntax_selector(tasks)
    check_release_include()
    check_workflows()
    check_gitignore()
    check_agent_block()

    counts = {"switched": 0, "script": 0, "proof": 0, "genuine": 0}
    for kind, _reason in observed.values():
        counts[kind] += 1
    other = len(tasks) - sum(counts.values())

    if inventory:
        for name in sorted(observed):
            kind, reason = observed[name]
            print("%-9s %-58s %s" % (kind, name, reason))
        for relative in sorted(scripts):
            kind, reason = scripts[relative]
            print("script    %-58s %s" % (relative, reason))

    print("route inventory:")
    print("  selectors=%d" % len(tasks))
    print("  switched=%d" % counts["switched"])
    print("  script_routes=%d" % counts["script"])
    print("  proof_routes=%d" % counts["proof"])
    print("  genuine=%d" % counts["genuine"])
    print("  other=%d" % other)
    print("  cargo_escapes=0")
    print("  frozen_routes=%d" % len(FROZEN_ROUTES))
    print("  maintained_scripts=%d" % len(scripts))
    print("  release_include=routed, workspace test recipe routed")
    print("  workflows=plain Cargo; exact SDK234 and SDK240 exceptions")
    print("  target_ignore=/target")
    print("  agent_block=generated")
    print("oxide selector routing passed")


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except RoutingDefect as defect:
        print("oxide routing defect: %s" % defect, file=sys.stderr)
        sys.exit(1)
