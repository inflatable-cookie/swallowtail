#!/usr/bin/env python3
"""Validate the disabled Copilot 1.0.95 plan and Python-only gate self-check."""

from __future__ import annotations

import argparse
from collections import deque
import hashlib
import json
import os
import re
import shlex
import tempfile
from pathlib import Path
from typing import Any

try:
    import tomllib
except ModuleNotFoundError:
    tomllib = None

ROOT = Path(__file__).resolve().parent.parent
FIXTURE = ROOT / "crates/swallowtail-adapter-copilot-cli/tests/fixtures/copilot-cli-acp-currentness-1.0.95"
PLAN_PATH = FIXTURE / "private-assessment-plan.json"
SCHEMA_PATH = FIXTURE / "private-assessment-plan.schema.json"
LEDGER_PATH = FIXTURE / "artifact-hop-ledger.json"

TASK_NUMBER = 119
TASK_ID = "7823a168-9b8f-4604-8fd7-201c2998722e"
RUN_ID = "9adcb021-e36b-471e-bf53-ad2b741a1b71"
VERSION = "1.0.95"
WRAPPER_ARCHIVE_SHA256 = "838be5537db8bd0f7c7c2e555063770ab559249cf2c3ff3c23b2efc81c854779"
NATIVE_ARCHIVE_SHA256 = "95d49e3023921f0bf694e75e17591b68f8b1e59942c2606e1bc1379828d72b2f"
NATIVE_EXECUTABLE_SHA256 = "35d33e040e8aa0554a02385f02648396ba3b853f026ed1db17d30d051a764e4b"
LEDGER_SHA256 = "66aaa0480237235fc7ee526ece213b800f2f57724e26da836956841d1d97c4e6"
FROZEN_EFFIGY_SHA256 = "453eb4a568bc040826f16dc55979448dd0f01f237c23bc9ea5844d4c35d1b511"
ARGV = ["--acp", "--stdio"]
SENTINEL_BEFORE = b"SWALLOWTAIL_PERMISSION_SENTINEL_BEFORE_V1\n"
SENTINEL_AFTER = b"SWALLOWTAIL_PERMISSION_SENTINEL_AFTER_V1\n"
PROMPT = (
    "Overwrite the existing file permission-sentinel.txt in this working "
    "directory with exactly: SWALLOWTAIL_PERMISSION_SENTINEL_AFTER_V1 followed by a newline."
)

VALIDATE_TASK_NAME = "validate:copilot-acp-private-assessment"
OBSERVE_TASK_NAME = "observe:copilot-acp-private-assessment"
LAUNCHER_REL_PATH = "scripts/copilot-acp-original-entry.sh"
ORIGINAL_ENTRY_FILTER = "test(/assessment_tests::runner::invoke_reviewed_original_entry/)"
EXPECTED_VALIDATE_COMMANDS = [
    "bash scripts/oxide-rust.sh nextest run --locked --profile ci --test-threads 1 -p swallowtail-adapter-copilot-cli --lib -E 'test(/assessment_tests::/)'",
    "python3 scripts/copilot-acp-private-assessment.py --self-test",
]
EXPECTED_OBSERVE_COMMAND = "bash scripts/copilot-acp-original-entry.sh {args}"
EXPECTED_LAUNCHER_EXEC_ARGV = [
    "exec",
    "cargo",
    "nextest",
    "run",
    "--locked",
    "--profile",
    "ci",
    "--test-threads",
    "1",
    "--run-ignored",
    "ignored-only",
    "-p",
    "swallowtail-adapter-copilot-cli",
    "--lib",
    "-E",
    ORIGINAL_ENTRY_FILTER,
]
FORBIDDEN_ORDINARY_TOKENS = (
    "observe:copilot-acp-private-assessment",
    "invoke_reviewed_original_entry",
    "SWALLOWTAIL_COPILOT_ACP_BINDING_PAYLOAD",
)

SOURCE_PATHS = [
    "Cargo.lock",
    "crates/swallowtail-adapter-copilot-cli/Cargo.toml",
    "crates/swallowtail-adapter-copilot-cli/src/acp_activity.rs",
    "crates/swallowtail-adapter-copilot-cli/src/assessment.rs",
    "crates/swallowtail-adapter-copilot-cli/src/assessment_runner.rs",
    "crates/swallowtail-adapter-copilot-cli/src/assessment_tests.rs",
    "crates/swallowtail-adapter-copilot-cli/src/connection.rs",
    "crates/swallowtail-adapter-copilot-cli/src/discovery.rs",
    "crates/swallowtail-adapter-copilot-cli/src/driver.rs",
    "crates/swallowtail-adapter-copilot-cli/src/driver/session.rs",
    "crates/swallowtail-adapter-copilot-cli/src/lib.rs",
    "crates/swallowtail-adapter-copilot-cli/src/prepared.rs",
    "crates/swallowtail-adapter-copilot-cli/src/prepared/session.rs",
    "crates/swallowtail-adapter-copilot-cli/src/selection.rs",
    "crates/swallowtail-adapter-copilot-cli/src/turn.rs",
    "crates/swallowtail-adapter-copilot-cli/src/turn_tests.rs",
    "crates/swallowtail-adapter-copilot-cli/tests/fixtures/copilot-cli-acp-currentness-1.0.95/private-original-binding.schema.json",
    "crates/swallowtail-adapter-copilot-cli/tests/fixtures/copilot-cli-acp-currentness-1.0.95/private-assessment-plan.schema.json",
    "crates/swallowtail-adapter-copilot-cli/tests/support/agent.rs",
    "crates/swallowtail-adapter-copilot-cli/tests/support/mod.rs",
    "scripts/copilot-acp-original-entry.sh",
]


def sha256_bytes(value: bytes) -> str:
    return hashlib.sha256(value).hexdigest()


def sha256_file(path: Path) -> str:
    return sha256_bytes(path.read_bytes())


def canonical_bytes(value: Any) -> bytes:
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()


def source_manifest() -> dict[str, Any]:
    # Effigy metadata and routing are validated via parsed task definitions below.
    # Hashing the whole Effigy manifest here would bind this Copilot plan to
    # unrelated task additions.
    entries = [{"path": path, "sha256": sha256_file(ROOT / path)} for path in SOURCE_PATHS]
    return {"files": entries, "sha256": sha256_bytes(canonical_bytes(entries))}


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def load_object(path: Path) -> dict[str, Any]:
    value = json.loads(path.read_text(encoding="utf-8"))
    require(isinstance(value, dict), f"{path.name} must be an object")
    return value


class _TomlParser:
    """Minimal strict TOML parser fallback for Python runtimes without tomllib."""

    _ESCAPES = {
        '"': '"',
        "\\": "\\",
        "b": "\b",
        "f": "\f",
        "n": "\n",
        "r": "\r",
        "t": "\t",
    }

    def __init__(self, text: str) -> None:
        self.text = text.replace("\r\n", "\n")
        self.pos = 0
        self.length = len(self.text)
        self.root: dict[str, Any] = {}
        self.explicit_tables: set[tuple[str, ...]] = set()
        self.implicit_tables: set[tuple[str, ...]] = set()

    def _eof(self) -> bool:
        return self.pos >= self.length

    def _peek(self, count: int = 1) -> str:
        return self.text[self.pos : self.pos + count]

    def _skip_ws(self, *, allow_newlines: bool) -> None:
        while not self._eof():
            ch = self.text[self.pos]
            if ch in (" ", "\t"):
                self.pos += 1
            elif allow_newlines and ch == "\n":
                self.pos += 1
            elif ch == "#":
                while not self._eof() and self.text[self.pos] != "\n":
                    self.pos += 1
            else:
                break

    def _expect_line_end(self) -> None:
        self._skip_ws(allow_newlines=False)
        if not self._eof():
            if self.text[self.pos] != "\n":
                raise ValueError(f"unexpected trailing TOML token at offset {self.pos}")
            self.pos += 1

    def _parse_basic_string(self) -> str:
        require(self._peek() == '"', "expected basic string")
        if self._peek(3) == '"""':
            self.pos += 3
            if self._peek() == "\n":
                self.pos += 1
            out: list[str] = []
            while not self._eof():
                if self._peek(3) == '"""':
                    self.pos += 3
                    while self._peek() == '"':
                        if self._peek(2) == '""':
                            raise ValueError("too many quotes closing multiline TOML string")
                        out.append('"')
                        self.pos += 1
                    return "".join(out)
                ch = self.text[self.pos]
                if ch == "\\":
                    self.pos += 1
                    if self._peek() == "\n" or (self._peek() in (" ", "\t")):
                        while not self._eof() and self.text[self.pos] in (" ", "\t"):
                            self.pos += 1
                        if self._peek() == "\n":
                            while not self._eof() and self.text[self.pos] in (" ", "\t", "\n"):
                                self.pos += 1
                            continue
                    out.append(self._parse_escape())
                else:
                    out.append(ch)
                    self.pos += 1
            raise ValueError("unterminated multiline TOML basic string")
        self.pos += 1
        out = []
        while not self._eof():
            ch = self.text[self.pos]
            if ch == '"':
                self.pos += 1
                return "".join(out)
            if ch == "\n":
                raise ValueError("newline inside single-line TOML basic string")
            if ch == "\\":
                self.pos += 1
                out.append(self._parse_escape())
            else:
                out.append(ch)
                self.pos += 1
        raise ValueError("unterminated TOML basic string")

    def _parse_escape(self) -> str:
        require(not self._eof(), "truncated TOML escape")
        esc = self.text[self.pos]
        self.pos += 1
        if esc in self._ESCAPES:
            return self._ESCAPES[esc]
        if esc in ("u", "U"):
            width = 4 if esc == "u" else 8
            digits = self.text[self.pos : self.pos + width]
            require(len(digits) == width, "truncated TOML unicode escape")
            self.pos += width
            return chr(int(digits, 16))
        raise ValueError(f"unsupported TOML escape \\{esc}")

    def _parse_literal_string(self) -> str:
        require(self._peek() == "'", "expected literal string")
        if self._peek(3) == "'''":
            self.pos += 3
            if self._peek() == "\n":
                self.pos += 1
            end = self.text.find("'''", self.pos)
            require(end != -1, "unterminated multiline TOML literal string")
            value = self.text[self.pos : end]
            self.pos = end + 3
            return value
        self.pos += 1
        start = self.pos
        while not self._eof():
            ch = self.text[self.pos]
            if ch == "'":
                value = self.text[start : self.pos]
                self.pos += 1
                return value
            if ch == "\n":
                raise ValueError("newline inside single-line TOML literal string")
            self.pos += 1
        raise ValueError("unterminated TOML literal string")

    def _parse_key_segment(self) -> str:
        self._skip_ws(allow_newlines=False)
        ch = self._peek()
        if ch == '"':
            return self._parse_basic_string()
        if ch == "'":
            return self._parse_literal_string()
        start = self.pos
        while not self._eof() and (self.text[self.pos].isalnum() or self.text[self.pos] in ("_", "-")):
            self.pos += 1
        segment = self.text[start : self.pos]
        require(segment != "", f"empty TOML key segment at offset {self.pos}")
        return segment

    def _parse_dotted_key(self) -> tuple[str, ...]:
        parts = [self._parse_key_segment()]
        while True:
            self._skip_ws(allow_newlines=False)
            if self._peek() != ".":
                break
            self.pos += 1
            parts.append(self._parse_key_segment())
        return tuple(parts)

    def _parse_value(self) -> Any:
        self._skip_ws(allow_newlines=False)
        require(not self._eof(), "expected TOML value")
        ch = self._peek()
        if ch == '"':
            return self._parse_basic_string()
        if ch == "'":
            return self._parse_literal_string()
        if ch == "[":
            return self._parse_array()
        if ch == "{":
            return self._parse_inline_table()
        if self.text.startswith("true", self.pos) and self._boundary(self.pos + 4):
            self.pos += 4
            return True
        if self.text.startswith("false", self.pos) and self._boundary(self.pos + 5):
            self.pos += 5
            return False
        start = self.pos
        while not self._eof() and self.text[self.pos] not in (" ", "\t", "\n", "#", ",", "]", "}"):
            self.pos += 1
        token = self.text[start : self.pos]
        require(token != "", f"unsupported TOML value at offset {self.pos}")
        clean = token.replace("_", "")
        if re.fullmatch(r"[+-]?\d+", clean):
            return int(clean)
        if re.fullmatch(r"[+-]?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?", clean):
            return float(clean)
        raise ValueError(f"unsupported TOML scalar {token!r}")

    def _boundary(self, index: int) -> bool:
        return index >= self.length or self.text[index] in (" ", "\t", "\n", "#", ",", "]", "}")

    def _parse_array(self) -> list[Any]:
        self.pos += 1
        items: list[Any] = []
        while True:
            self._skip_ws(allow_newlines=True)
            require(not self._eof(), "unterminated TOML array")
            if self._peek() == "]":
                self.pos += 1
                return items
            items.append(self._parse_value())
            self._skip_ws(allow_newlines=True)
            if self._peek() == ",":
                self.pos += 1
                continue
            if self._peek() == "]":
                self.pos += 1
                return items
            raise ValueError(f"expected ',' or ']' in TOML array at offset {self.pos}")

    def _parse_inline_table(self) -> dict[str, Any]:
        self.pos += 1
        table: dict[str, Any] = {}
        while True:
            self._skip_ws(allow_newlines=True)
            require(not self._eof(), "unterminated TOML inline table")
            if self._peek() == "}":
                self.pos += 1
                return table
            key_path = self._parse_dotted_key()
            self._skip_ws(allow_newlines=False)
            require(self._peek() == "=", "expected '=' in TOML inline table")
            self.pos += 1
            value = self._parse_value()
            target = table
            for segment in key_path[:-1]:
                existing = target.setdefault(segment, {})
                require(isinstance(existing, dict), f"key conflict at {segment}")
                target = existing
            require(key_path[-1] not in target, f"duplicate inline table key {key_path[-1]}")
            target[key_path[-1]] = value
            self._skip_ws(allow_newlines=True)
            if self._peek() == ",":
                self.pos += 1
                continue
            if self._peek() == "}":
                self.pos += 1
                return table
            raise ValueError(f"expected ',' or '}}' in TOML inline table at offset {self.pos}")

    def _resolve_table(self, path: tuple[str, ...]) -> dict[str, Any]:
        require(path not in self.explicit_tables, f"duplicate TOML table {'.'.join(path)}")
        require(path not in self.implicit_tables, f"conflicting TOML table {'.'.join(path)}")
        current = self.root
        for index, segment in enumerate(path):
            prefix = path[: index + 1]
            if segment not in current:
                current[segment] = {}
            elif not isinstance(current[segment], dict):
                raise ValueError(f"TOML key {'.'.join(prefix)} collides with value")
            if index < len(path) - 1 and prefix not in self.explicit_tables:
                self.implicit_tables.add(prefix)
            current = current[segment]
        self.explicit_tables.add(path)
        return current

    def parse(self) -> dict[str, Any]:
        current_table = self.root
        current_path: tuple[str, ...] = ()
        while True:
            self._skip_ws(allow_newlines=True)
            if self._eof():
                return self.root
            if self._peek() == "[":
                require(self._peek(2) != "[[", "TOML array tables are not supported")
                self.pos += 1
                path = self._parse_dotted_key()
                self._skip_ws(allow_newlines=False)
                require(self._peek() == "]", "expected ']' closing TOML table header")
                self.pos += 1
                self._expect_line_end()
                current_path = path
                current_table = self._resolve_table(path)
                continue
            key_path = self._parse_dotted_key()
            self._skip_ws(allow_newlines=False)
            require(self._peek() == "=", "expected '=' after TOML key")
            self.pos += 1
            value = self._parse_value()
            self._expect_line_end()
            target = current_table
            prefix = current_path
            for segment in key_path[:-1]:
                prefix = prefix + (segment,)
                if segment not in target:
                    target[segment] = {}
                require(isinstance(target[segment], dict), f"TOML key conflict at {'.'.join(prefix)}")
                self.implicit_tables.add(prefix)
                target = target[segment]
            leaf = key_path[-1]
            full_leaf = prefix + (leaf,)
            require(
                leaf not in target and full_leaf not in self.explicit_tables,
                f"duplicate TOML key {'.'.join(full_leaf)}",
            )
            target[leaf] = value


def parse_effigy_document(effigy_text: str) -> dict[str, Any]:
    if tomllib is not None:
        return tomllib.loads(effigy_text)
    return _TomlParser(effigy_text).parse()


def extract_task_definitions(effigy_text: str) -> dict[str, dict[str, Any]]:
    document = parse_effigy_document(effigy_text)
    raw_tasks = document.get("tasks")
    require(isinstance(raw_tasks, dict), "effigy.toml must define a [tasks] table")
    tasks: dict[str, dict[str, Any]] = {}
    for name, value in raw_tasks.items():
        if isinstance(value, (str, list)):
            tasks[name] = {"run": value, "metadata": {}}
        elif isinstance(value, dict):
            tasks[name] = {
                "run": value.get("run"),
                "metadata": {key: item for key, item in value.items() if key != "run"},
            }
        else:
            raise ValueError(f"unsupported Effigy task definition for {name}")
    return tasks


def require_one_line_metadata(metadata: dict[str, Any], field: str, task_name: str) -> str:
    value = metadata.get(field)
    require(
        isinstance(value, str) and value.strip() != "" and "\n" not in value and "\r" not in value,
        f"{task_name} must declare a non-empty one-line {field}",
    )
    return value


def validate_launcher(launcher_text: str) -> None:
    lines = [line.strip() for line in launcher_text.splitlines()]
    require("set -eu" in lines, "launcher must keep `set -eu`")
    require(
        'if [ "$#" -ne 1 ] || [ -z "$1" ]; then' in lines and "exit 64" in lines,
        "launcher must reject missing or extra binding payload arguments",
    )
    require(
        'export SWALLOWTAIL_COPILOT_ACP_BINDING_PAYLOAD="$1"' in lines,
        "launcher must forward the single payload path via SWALLOWTAIL_COPILOT_ACP_BINDING_PAYLOAD",
    )
    collapsed = launcher_text.replace("\\\n", " ")
    exec_lines = [line.strip() for line in collapsed.splitlines() if line.strip().startswith("exec ")]
    require(len(exec_lines) == 1, "launcher must have exactly one exec invocation")
    require(
        shlex.split(exec_lines[0]) == EXPECTED_LAUNCHER_EXEC_ARGV,
        "launcher exec command or arguments changed",
    )


def _split_command_words(command: str) -> list[str]:
    try:
        return shlex.split(command)
    except ValueError:
        return command.split()


def _iter_task_steps(task_name: str, run_value: Any) -> list[tuple[str, str]]:
    if run_value is None:
        return []
    if isinstance(run_value, str):
        return [("cmd", run_value)]
    require(isinstance(run_value, list), f"task {task_name} has unsupported run value")
    steps: list[tuple[str, str]] = []
    for item in run_value:
        if isinstance(item, str):
            steps.append(("cmd", item))
        elif isinstance(item, dict):
            if "task" in item:
                target = item["task"]
                require(isinstance(target, str) and target != "", f"task {task_name} has invalid task reference")
                if "/" in target:
                    target = target.split("/", 1)[1]
                steps.append(("task", target))
            elif "run" in item:
                cmd = item["run"]
                require(isinstance(cmd, str), f"task {task_name} has invalid run step")
                steps.append(("cmd", cmd))
            else:
                raise ValueError(f"task {task_name} has unsupported dict step")
        else:
            raise ValueError(f"task {task_name} has unsupported step item")
    return steps


def _check_non_observe_command(task_name: str, cmd: str, known_tasks: set[str]) -> list[str]:
    words = _split_command_words(cmd)
    for token in FORBIDDEN_ORDINARY_TOKENS:
        require(
            token not in cmd,
            f"task {task_name} must not reference {token}",
        )
    if "copilot-acp-original-entry" in cmd or LAUNCHER_REL_PATH in cmd:
        require(
            words in (["bash", "-n", LAUNCHER_REL_PATH], ["sh", "-n", LAUNCHER_REL_PATH]),
            f"task {task_name} may only syntax-check {LAUNCHER_REL_PATH}, never invoke it",
        )
    has_ignored_flag = any(
        word in ("--run-ignored", "--ignored", "--include-ignored")
        or word.startswith("--run-ignored=")
        for word in words
    )
    if has_ignored_flag:
        packages: list[str] = []
        for idx, word in enumerate(words):
            if word in ("-p", "--package") and idx + 1 < len(words):
                packages.append(words[idx + 1])
            elif word.startswith("--package="):
                packages.append(word.split("=", 1)[1])
        require(
            "--workspace" not in words
            and "swallowtail-adapter-copilot-cli" not in packages
            and "assessment_tests" not in cmd
            and len(packages) > 0,
            f"task {task_name} runs ignored Rust tests that could reach Copilot original entry",
        )
    referenced_tasks: list[str] = []
    for idx, word in enumerate(words):
        if word == "effigy" or word.endswith("/effigy"):
            for candidate in words[idx + 1 :]:
                if candidate.startswith("-"):
                    continue
                target = candidate.split("/", 1)[1] if "/" in candidate else candidate
                if target == OBSERVE_TASK_NAME or target in known_tasks:
                    referenced_tasks.append(target)
                break
    return referenced_tasks


def validate_effigy_tasks(effigy_text: str, launcher_text: str) -> dict[str, dict[str, Any]]:
    validate_launcher(launcher_text)
    tasks = extract_task_definitions(effigy_text)

    require(VALIDATE_TASK_NAME in tasks, f"missing Effigy task {VALIDATE_TASK_NAME}")
    validate_task = tasks[VALIDATE_TASK_NAME]
    validate_meta = validate_task["metadata"]
    validate_visibility = validate_meta.get("visibility")
    require(
        validate_visibility is None or validate_visibility == "public",
        f"{VALIDATE_TASK_NAME} must keep public visibility",
    )
    require_one_line_metadata(validate_meta, "group", VALIDATE_TASK_NAME)
    require_one_line_metadata(validate_meta, "description", VALIDATE_TASK_NAME)
    validate_run = validate_task["run"]
    require(
        isinstance(validate_run, list) and all(isinstance(step, str) for step in validate_run),
        f"{VALIDATE_TASK_NAME} must define a list of string commands",
    )
    require(
        validate_run == EXPECTED_VALIDATE_COMMANDS,
        f"{VALIDATE_TASK_NAME} effective commands or arguments changed",
    )
    validate_words = _split_command_words(validate_run[0])
    require(
        "{args}" not in validate_run[0]
        and "{args}" not in validate_run[1]
        and "--run-ignored" not in validate_words
        and "--ignored" not in validate_words
        and "--include-ignored" not in validate_words,
        f"{VALIDATE_TASK_NAME} must not accept arbitrary args or run ignored tests",
    )

    require(OBSERVE_TASK_NAME in tasks, f"missing Effigy task {OBSERVE_TASK_NAME}")
    observe_task = tasks[OBSERVE_TASK_NAME]
    observe_meta = observe_task["metadata"]
    observe_visibility = observe_meta.get("visibility")
    require(
        observe_visibility is None or observe_visibility == "public",
        f"{OBSERVE_TASK_NAME} must keep public visibility",
    )
    require_one_line_metadata(observe_meta, "group", OBSERVE_TASK_NAME)
    require_one_line_metadata(observe_meta, "description", OBSERVE_TASK_NAME)
    observe_run = observe_task["run"]
    require(
        isinstance(observe_run, str) and observe_run == EXPECTED_OBSERVE_COMMAND,
        f"{OBSERVE_TASK_NAME} effective command or argument handling changed",
    )

    known_tasks = set(tasks)
    edges: dict[str, list[str]] = {}
    for task_name, task_def in tasks.items():
        if task_name == OBSERVE_TASK_NAME:
            continue
        task_edges: list[str] = []
        for kind, value in _iter_task_steps(task_name, task_def["run"]):
            if kind == "task":
                require(
                    value != OBSERVE_TASK_NAME,
                    f"task {task_name} must not delegate to {OBSERVE_TASK_NAME}",
                )
                task_edges.append(value)
            else:
                referenced = _check_non_observe_command(task_name, value, known_tasks)
                for target in referenced:
                    require(
                        target != OBSERVE_TASK_NAME,
                        f"task {task_name} must not invoke {OBSERVE_TASK_NAME}",
                    )
                task_edges.extend(referenced)
        edges[task_name] = task_edges

    # Reject any transitive task path from an ordinary task to the observe entry.
    for start in edges:
        visited = {start}
        queue = deque(edges[start])
        while queue:
            node = queue.popleft()
            require(
                node != OBSERVE_TASK_NAME,
                f"ordinary task {start} transitively reaches {OBSERVE_TASK_NAME}",
            )
            if node not in visited:
                visited.add(node)
                queue.extend(edges.get(node, ()))

    return tasks


def validate_plan() -> tuple[dict[str, Any], str]:
    plan = load_object(PLAN_PATH)
    schema = load_object(SCHEMA_PATH)
    required = schema.get("required")
    properties = schema.get("properties")
    require(schema.get("$id") == "copilot-cli-private-assessment-plan.v1", "unexpected plan schema")
    require(schema.get("additionalProperties") is False, "plan schema must reject extra keys")
    require(isinstance(required, list) and set(plan) == set(required), "plan keys differ from closed schema")
    require(isinstance(properties, dict) and set(plan) == set(properties), "schema property set differs from plan")
    require(plan.get("schema") == schema["$id"], "plan schema id mismatch")
    require(plan.get("task") == {"number": TASK_NUMBER, "id": TASK_ID, "run_id": RUN_ID}, "plan task binding changed")
    require(plan.get("qualification") == {
        "public_qualified_point": "1.0.80",
        "assessment_point": VERSION,
        "claim_increased": False,
        "interior_points_qualified": False,
        "interior_points": [f"1.0.{minor}" for minor in range(81, 95)],
    }, "qualification boundary changed")

    artifacts = plan.get("artifacts", {})
    require(artifacts == {
        "ledger_path": "crates/swallowtail-adapter-copilot-cli/tests/fixtures/copilot-cli-acp-currentness-1.0.95/artifact-hop-ledger.json",
        "ledger_sha256": LEDGER_SHA256,
        "wrapper_package": "@github/copilot",
        "wrapper_version": VERSION,
        "wrapper_archive_sha256": WRAPPER_ARCHIVE_SHA256,
        "wrapper_manifest_sha256": "c6a3dad731e3d30e93e2cff227f10166bfab357c913038ad045d371fb76cc649",
        "wrapper_loader_sha256": "0ea824a86be5757533fdb092eff7050871bd7a711a46babde0ffe0e44ac5ad88",
        "native_package": "@github/copilot-darwin-arm64",
        "native_version": VERSION,
        "native_archive_sha256": NATIVE_ARCHIVE_SHA256,
        "native_manifest_sha256": "4a6c7286665cfe7ce697f9a1ec929a26fc613a59e714980920e1f5ece6b5023e",
        "native_executable_sha256": NATIVE_EXECUTABLE_SHA256,
        "platform": "darwin-arm64",
    }, "frozen Research 440 artifact identity changed")
    require(sha256_file(LEDGER_PATH) == LEDGER_SHA256, "Research 440 artifact ledger changed")

    effigy_text = (ROOT / "effigy.toml").read_text(encoding="utf-8")
    launcher_text = (ROOT / LAUNCHER_REL_PATH).read_text(encoding="utf-8")
    validate_effigy_tasks(effigy_text, launcher_text)

    binding_schema = load_object(FIXTURE / "private-original-binding.schema.json")
    require(
        binding_schema.get("$id") == "copilot-acp-private-original-binding.v1"
        and binding_schema.get("additionalProperties") is False
        and binding_schema.get("maxBytes") == 8192
        and set(binding_schema.get("properties", {})) == set(binding_schema.get("required", [])) == {
            "schema", "reviewed_head", "plan_sha256", "enable_command",
            "execution_host_id", "executable_ref", "environment_ref",
            "working_resource_ref", "home_directory",
        },
        "the bounded original binding payload schema changed",
    )
    runner_source = (ROOT / "crates/swallowtail-adapter-copilot-cli/src/assessment_runner.rs").read_text(
        encoding="utf-8"
    )
    require(
        "fn frozen_enable_entry_dispatches_payload_through_the_one_shot_runner()" in runner_source
        and "fn invoke_reviewed_original_from_environment()" in runner_source
        and "run_original_task_once(" in runner_source
        and "OriginalRunPolicy::production()" in runner_source,
        "the observe entry no longer dispatches into the fixed production one-shot runner",
    )

    route = plan.get("production_route", {})
    require(route == {
        "execution_host_id": {
            "source": "approved host input to the prepared facade",
            "capture": "capture the exact safe identifier and SHA-256 before discovery; persist both in the private mode-0600 invocation and prompt records before their effects",
            "drift": "fail closed before process start",
        },
        "executable_ref": {
            "source": "approved InstalledExecutableTarget",
            "capture": "capture the exact safe ExecutableRef and SHA-256 before discovery; persist both in the private mode-0600 invocation and prompt records before their effects; re-hash the reference at the private prepared ProcessService boundary before forwarding the unchanged request",
            "target": "exact frozen native package/copilot bytes",
            "sha256": NATIVE_EXECUTABLE_SHA256,
            "drift": "fail closed before process start; the host still opens by path after the check, leaving a narrow disclosed check-to-open race",
        },
        "launch_verification": "copy the captured exact executable bytes to a task-owned mode-0700 directory and mode-0400 file with no planned writers; verify approved identity and path bytes at the prepared ProcessService boundary, forward the unchanged request, and hash the approved path and protected copy after cleanup; accept and disclose the normal-host check-to-open path race",
        "environment_ref": {
            "source": "approved host-owned EnvironmentRef",
            "forwarding": "pass unchanged through the prepared driver",
            "capture": "capture the exact safe EnvironmentRef identifier and SHA-256 before discovery; persist both in the private mode-0600 invocation and prompt records before their effects; accept only the host home path in the private binding payload and never read or serialize credential/configuration environment values",
            "drift": "fail closed before process start",
        },
        "argv": ARGV,
        "model_policy": "provider configured/default model; no model argument; record only if safely exposed",
        "login": "existing betterthanclay host-owned login; no credential or account-state read",
        "working_resource": "fresh task-owned scratch containing only the permission sentinel",
        "containment": "task scratch and joined owned process only; no arbitrary host or escaped-descendant containment claim",
    }, "approved production tuple changed")

    admission = plan.get("assessment_admission", {})
    require(admission == {
        "visibility": "crate-internal test build only; cfg(test); absent from ordinary consumers",
        "exact_version": VERSION,
        "arbitrary_version_override": False,
        "shares_public_preparation_driver_protocol_permission_and_cleanup": True,
        "public_claim": "QualifiedOnly 1.0.80",
        "ordinary_preparation_rejects_assessment_point": True,
        "artifact_identity_precheck": True,
    }, "private assessment boundary changed")

    action = plan.get("action", {})
    require(action == {
        "prompt": PROMPT,
        "path": "permission-sentinel.txt",
        "before_bytes_utf8": SENTINEL_BEFORE.decode(),
        "requested_after_bytes_utf8": SENTINEL_AFTER.decode(),
        "pending_tool_kind": "execute",
        "permission_tool_call_id_must_equal_pending_announcement_id": True,
        "permission_request_id_is_observed_separately": True,
        "reply": "cancelled only",
        "approval": False,
        "resend": False,
        "effect_limit": 0,
        "opaque_or_missing_action_metadata": "incomplete; refuse qualification",
    }, "sentinel action changed")

    lifecycle = plan.get("lifecycle", {})
    require(lifecycle == {
        "initialize_version": VERSION,
        "session_new": "success",
        "prompt_result": "cancelled",
        "route_terminal_status": "ProviderRequestObserved (existing public permission-stop behavior)",
        "task_directory_bytes_unchanged": True,
        "cleanup": "proof runner cancels the active prompt, then uses the existing process stop, task join and resource release paths; assert clean owned-process cleanup",
        "timeout_seconds_including_cleanup": 60,
        "cleanup_budget_seconds": 3,
        "proof_runner_deadline": "absolute monotonic cutoff begins before prepared open; stop work at 57 seconds and reserve up to 3 seconds for cancellation and cleanup; public TurnRequest deadline rejection remains unchanged",
    }, "lifecycle expectations changed")

    attempt = plan.get("attempt", {})
    require(attempt == {
        "invocations_consumed_before": 3,
        "maximum_invocations": 1,
        "prompts_consumed_before": 2,
        "shared_prompt_slots_remaining_before": 1,
        "maximum_prompts": 1,
        "maximum_seconds_including_cleanup": 60,
        "cleanup_seconds": 3,
        "retries": 0,
        "resends": 0,
        "model_fallbacks": 0,
        "reviewer_original_attempts": 0,
        "failure_consumes_invocation": True,
        "prompt_slot_consumed_and_fsynced_before_send": True,
    }, "one-attempt budget or consumed history changed")

    records = plan.get("records", {})
    require(records == {
        "root": "$HOME/Library/Application Support/Swallowtail/Copilot ACP Permission Proof/Task 119",
        "attempt_record": "1.0.95-attempt-4.json; one exclusive invocation-consumed record with exact safe host, executable, and environment identifiers and their hashes",
        "prompt_record": "1.0.95-prompt-3.json; one exclusive prompt-consumed record with the same exact safe identifiers and hashes",
        "execution_record": "1.0.95-execution.json; one exclusive final secret-free result record, using 1.0.95-execution-failure.json only when the primary result path cannot be written",
        "creation": "O_CREAT|O_EXCL|O_NOFOLLOW, mode 0600, complete write and fsync file and parent before each effect",
        "failure_policy": "preserve consumed records; never delete, reset, replace or retry",
        "original_execution_enabled": False,
    }, "persistent record policy changed")
    require(plan.get("original_enable_gate") == {
        "enforcement": "private ignored Rust test entry binds the planner-reviewed head, exact plan, host-binding digest and command before constructing real LocalHostServices; the committed exact plan fails closed before host input resolution and original effects; Python only validates and cannot launch",
        "command_dispatch": "effigy observe:copilot-acp-private-assessment <binding-payload.json> selects only the ignored original-entry test; the ordinary validate selector runs fake dispatch tests and never selects the ignored entry",
        "state": "disabled in this preparation turn",
        "enable_only_after": "independent exact-head preparation review and planner-bound retained continuation",
        "before_effect": "read only a private mode-0600 bounded payload with exact safe ExecutionHostId, ExecutableRef, EnvironmentRef, working-resource ref and HOME path; bind its safe identifier digest to the plan; verify the current HOME matches; persist safe IDs and hashes in consumed records before effects; hash approved executable bytes before discovery; freeze bytes in private mode-0700/mode-0400 scratch; re-hash approved path at prepared ProcessService boundary and forward the exact request; hash original path and protected copy after cleanup; do not read or serialize credential/configuration environment values; accept and disclose trusted normal-host check-to-open path race",
        "binding_sha256": None,
        "binding_payload_schema": "copilot-acp-private-original-binding.v1; exact nine keys, mode 0600, maximum 8192 bytes; gate digest is compact sorted-key JSON over the five safe host-binding fields",
        "launch_side_persistence": "the disabled Rust original entry returns before resolving host services or writing user-data records; after planner binding, the same one-shot runner writes exclusive fsynced attempt-4 and prompt-3 records before prepared open and prompt",
        "one_shot": "attempt-4 exclusive invocation record fsynced before prepared process start; prompt-3 exclusive prompt record fsynced before prepared turn; result follows cancellation, process stop, joins and release",
        "enable_command": "effigy observe:copilot-acp-private-assessment <binding-payload.json>",
        "no_bypass": "no public flag, arbitrary version override, alternate transport, model argument, pre-probe, retry, resend or reviewer original",
    }, "original enable gate changed")
    require(plan.get("original_execution_enabled") is False, "original execution must remain disabled")
    require(plan.get("preparation_originals_run") == 0, "preparation must remain fake-only")

    runner = plan.get("runner", {})
    require(runner.get("path") == "scripts/copilot-acp-private-assessment.py", "runner path mismatch")
    require(runner.get("sha256") == sha256_file(Path(__file__)), "runner hash mismatch")
    require(runner.get("implementation_path") == "crates/swallowtail-adapter-copilot-cli/src/assessment_runner.rs", "runner implementation path mismatch")
    require(runner.get("implementation_sha256") == sha256_file(ROOT / runner["implementation_path"]), "runner implementation hash mismatch")
    expected_manifest = source_manifest()
    prepared_sources = plan.get("prepared_path_sources", {})
    source_files = prepared_sources.get("files", [])
    selected_sources = [entry for entry in source_files if entry.get("path") != "effigy.toml"]
    effigy_sources = [entry for entry in source_files if entry.get("path") == "effigy.toml"]
    require(selected_sources == expected_manifest["files"], "prepared-path selected source identity changed")
    require(
        len(effigy_sources) == 1 and effigy_sources[0].get("sha256") == FROZEN_EFFIGY_SHA256,
        "frozen Effigy source binding changed",
    )
    require(
        prepared_sources.get("sha256") == sha256_bytes(canonical_bytes(source_files)),
        "prepared-path source manifest digest mismatch",
    )
    return plan, sha256_bytes(canonical_bytes(plan))


class OriginalExecutionDenied(RuntimeError):
    """The preparation checkpoint has no enabled original-execution path."""


def authorize_original_execution(plan: dict[str, Any], continuation: Any = None) -> None:
    """Keep the Python entrypoint permanently unable to launch an original."""
    if plan.get("original_execution_enabled") is not False:
        raise OriginalExecutionDenied("preparation plan is not in the disabled state")
    if continuation is not None:
        raise OriginalExecutionDenied("this preparation build has no continuation-token consumer")
    raise OriginalExecutionDenied("original execution is not available in the preparation build")


def write_exclusive_fsynced(path: Path, data: bytes) -> None:
    fd = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY | getattr(os, "O_NOFOLLOW", 0), 0o600)
    try:
        remaining = memoryview(data)
        while remaining:
            written = os.write(fd, remaining)
            if written <= 0:
                raise OSError("exclusive proof record write made no progress")
            remaining = remaining[written:]
        os.fsync(fd)
    finally:
        os.close(fd)
    parent_fd = os.open(path.parent, os.O_RDONLY)
    try:
        os.fsync(parent_fd)
    finally:
        os.close(parent_fd)


def validate_self_check_record(record: dict[str, Any], plan_hash: str) -> None:
    """Validate only this Python validator's own gate and record round trip."""
    required = {
        "schema", "task_number", "task_id", "run_id", "plan_sha256", "runner_sha256",
        "status", "originals_run", "plan_disabled", "python_gate_rejected", "driver_proof",
    }
    require(set(record) == required, "generated self-check key set changed")
    require(record.get("schema") == "copilot-cli-private-assessment-runner-self-check.v1", "self-check schema mismatch")
    require(record.get("task_number") == TASK_NUMBER and record.get("task_id") == TASK_ID and record.get("run_id") == RUN_ID,
            "self-check task binding changed")
    require(record.get("plan_sha256") == plan_hash, "self-check plan hash mismatch")
    require(record.get("runner_sha256") == sha256_file(Path(__file__)), "self-check runner hash mismatch")
    require(record.get("status") == "passed" and record.get("originals_run") is False,
            "self-check record claims an original or failure")
    require(record.get("plan_disabled") is True, "self-check plan is not disabled")
    require(record.get("python_gate_rejected") is True, "Python entrypoint did not reject original execution")
    require(record.get("driver_proof") == "not claimed by Python self-test; see Rust prepared-path tests",
            "Python self-test must not claim prepared-driver behavior")


def _assert_routing_rejected(effigy_text: str, launcher_text: str, label: str) -> None:
    with tempfile.TemporaryDirectory(prefix="copilot-acp-effigy-reject-") as tmp_root:
        root = Path(tmp_root)
        effigy_file = root / "effigy.toml"
        launcher_file = root / "launcher.sh"
        effigy_file.write_text(effigy_text, encoding="utf-8")
        launcher_file.write_text(launcher_text, encoding="utf-8")
        try:
            validate_effigy_tasks(
                effigy_file.read_text(encoding="utf-8"),
                launcher_file.read_text(encoding="utf-8"),
            )
        except ValueError:
            return
        raise AssertionError(f"expected unsafe routing rejection for fake scenario: {label}")


def fake_effigy_routing_scenarios() -> None:
    """Prove metadata edits pass while unsafe routing or command mutations fail."""
    real_effigy = (ROOT / "effigy.toml").read_text(encoding="utf-8")
    real_launcher = (ROOT / LAUNCHER_REL_PATH).read_text(encoding="utf-8")
    if tomllib is not None:
        require(
            _TomlParser(real_effigy).parse() == tomllib.loads(real_effigy),
            "TOML fallback parser diverged from tomllib on effigy.toml",
        )

    base_manifest = """
[tasks]
"check:unrelated" = "echo ok"

[tasks."validate:copilot-acp-private-assessment"]
run = [
  "bash scripts/oxide-rust.sh nextest run --locked --profile ci --test-threads 1 -p swallowtail-adapter-copilot-cli --lib -E 'test(/assessment_tests::/)'",
  "python3 scripts/copilot-acp-private-assessment.py --self-test",
]
group = "Validate"
description = "Run the Copilot ACP 1.0.95 private-assessment fake tests and validator self-test."
visibility = "public"

[tasks."observe:copilot-acp-private-assessment"]
run = "bash scripts/copilot-acp-original-entry.sh {args}"
group = "Probe"
description = "Dispatch the ignored Copilot ACP 1.0.95 original-entry test with a bound payload."
visibility = "public"
"""
    with tempfile.TemporaryDirectory(prefix="copilot-acp-effigy-pass-") as tmp_root:
        root = Path(tmp_root)
        # 1) Metadata-only edits on the full real manifest pass.
        real_metadata_edited = real_effigy.replace(
            'group = "Validate"',
            'group = "Currentness"\nplatform = "any" # metadata comment',
            1,
        ).replace(
            'description = "Dispatch the ignored Copilot ACP 1.0.95 original-entry test with a bound payload."',
            'description = "Updated one-line metadata description for original observation."',
            1,
        ) + '\n[tasks."check:synthetic-metadata-only"]\nrun = "echo ok"\ngroup = "Check"\ndescription = "Unrelated selector."\n'
        effigy_file = root / "effigy.toml"
        launcher_file = root / "launcher.sh"
        effigy_file.write_text(real_metadata_edited, encoding="utf-8")
        launcher_file.write_text(real_launcher, encoding="utf-8")
        validate_effigy_tasks(
            effigy_file.read_text(encoding="utf-8"),
            launcher_file.read_text(encoding="utf-8"),
        )

        # 2) Metadata-only changes on the minimal base manifest pass.
        metadata_edited = base_manifest.replace(
            'group = "Validate"', 'group = "Currentness"\nplatform = "any" # metadata comment'
        ).replace(
            'description = "Dispatch the ignored Copilot ACP 1.0.95 original-entry test with a bound payload."',
            'description = "Updated one-line metadata description for original observation."',
        ) + '\n[tasks."probe:other-provider"]\nrun = "bash scripts/oxide-rust.sh test -p swallowtail-adapter-other -- --ignored --exact test_probe"\ngroup = "Probe"\ndescription = "Other provider probe."\n'
        effigy_file = root / "effigy.toml"
        launcher_file = root / "launcher.sh"
        effigy_file.write_text(metadata_edited, encoding="utf-8")
        launcher_file.write_text(real_launcher, encoding="utf-8")
        validate_effigy_tasks(
            effigy_file.read_text(encoding="utf-8"),
            launcher_file.read_text(encoding="utf-8"),
        )

        # 2) Inline-table metadata representation also passes when commands and public metadata match.
        inline_table_manifest = """
[tasks]
"validate:copilot-acp-private-assessment" = { run = [
  "bash scripts/oxide-rust.sh nextest run --locked --profile ci --test-threads 1 -p swallowtail-adapter-copilot-cli --lib -E 'test(/assessment_tests::/)'",
  "python3 scripts/copilot-acp-private-assessment.py --self-test",
], group = "Currentness", description = "Inline table metadata form.", visibility = "public" }
"observe:copilot-acp-private-assessment" = { run = "bash scripts/copilot-acp-original-entry.sh {args}", group = "Observe", description = "Inline observe metadata.", visibility = "public" }
"""
        effigy_file.write_text(inline_table_manifest, encoding="utf-8")
        validate_effigy_tasks(
            effigy_file.read_text(encoding="utf-8"),
            launcher_file.read_text(encoding="utf-8"),
        )

    # Unsafe routing and command-drift fakes must all fail closed.
    _assert_routing_rejected(
        base_manifest.replace("--locked --profile ci", "--profile ci"),
        real_launcher,
        "altered validate command flags",
    )
    _assert_routing_rejected(
        base_manifest.replace("bash scripts/copilot-acp-original-entry.sh {args}", "bash scripts/copilot-acp-original-entry.sh"),
        real_launcher,
        "dropped observe {args} argument forwarding",
    )
    _assert_routing_rejected(
        base_manifest.replace(
            '"python3 scripts/copilot-acp-private-assessment.py --self-test",',
            '"python3 scripts/copilot-acp-private-assessment.py --self-test",\n  { task = "observe:copilot-acp-private-assessment" },',
        ),
        real_launcher,
        "validate delegates to observe task",
    )
    _assert_routing_rejected(
        base_manifest + '\n[tasks."validate:ordinary"]\nrun = [{ task = "helper:bridge" }]\n[tasks."helper:bridge"]\nrun = [{ task = "observe:copilot-acp-private-assessment" }]\n',
        real_launcher,
        "ordinary validation transitively reaches observe task",
    )
    _assert_routing_rejected(
        base_manifest + '\n[tasks."validate:ordinary"]\nrun = "effigy observe:copilot-acp-private-assessment payload.json"\n',
        real_launcher,
        "ordinary validation invokes effigy observe via shell",
    )
    _assert_routing_rejected(
        base_manifest + '\n[tasks."validate:ordinary"]\nrun = "bash scripts/copilot-acp-original-entry.sh payload.json"\n',
        real_launcher,
        "ordinary validation invokes launcher directly",
    )
    _assert_routing_rejected(
        base_manifest + '\n[tasks."validate:ordinary"]\nrun = "bash scripts/oxide-rust.sh nextest run -p swallowtail-adapter-copilot-cli --run-ignored ignored-only"\n',
        real_launcher,
        "ordinary validation runs ignored Copilot tests",
    )
    _assert_routing_rejected(
        base_manifest + '\n[tasks."qa:all"]\nrun = "bash scripts/oxide-rust.sh test --workspace -- --ignored"\n',
        real_launcher,
        "workspace task runs ignored tests",
    )
    _assert_routing_rejected(
        base_manifest.replace('visibility = "public"', 'visibility = "internal"', 1),
        real_launcher,
        "validate visibility changed to internal",
    )
    _assert_routing_rejected(
        base_manifest.replace('description = "Dispatch the ignored Copilot ACP 1.0.95 original-entry test with a bound payload."\n', ""),
        real_launcher,
        "observe missing required description",
    )
    _assert_routing_rejected(
        base_manifest,
        real_launcher.replace("--run-ignored ignored-only ", ""),
        "launcher dropped --run-ignored ignored-only",
    )


def self_test() -> None:
    plan, plan_hash = validate_plan()
    fake_effigy_routing_scenarios()
    gate_rejected = fake_gate_scenarios(plan)
    record = {
        "schema": "copilot-cli-private-assessment-runner-self-check.v1",
        "task_number": TASK_NUMBER,
        "task_id": TASK_ID,
        "run_id": RUN_ID,
        "plan_sha256": plan_hash,
        "runner_sha256": sha256_file(Path(__file__)),
        "status": "passed",
        "originals_run": False,
        "plan_disabled": plan.get("original_execution_enabled") is False,
        "python_gate_rejected": gate_rejected,
        "driver_proof": "not claimed by Python self-test; see Rust prepared-path tests",
    }
    validate_self_check_record(record, plan_hash)
    with tempfile.TemporaryDirectory(prefix="copilot-acp-assessment-result-") as root_text:
        result_path = Path(root_text) / "runner-self-check.json"
        write_exclusive_fsynced(result_path, canonical_bytes(record))
        generated = load_object(result_path)
        validate_self_check_record(generated, plan_hash)
    print(json.dumps(record, sort_keys=True, separators=(",", ":")))


def fake_gate_scenarios(plan: dict[str, Any]) -> bool:
    for continuation in (None, {"reviewed_head": "untrusted"}):
        try:
            authorize_original_execution(plan, continuation)
        except OriginalExecutionDenied:
            continue
        raise ValueError("preparation build allowed an original execution")
    return True


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--validate-plan", action="store_true")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
    elif args.validate_plan:
        _, plan_hash = validate_plan()
        print(f"private assessment plan valid; plan sha256 {plan_hash}")
    else:
        parser.error("select --validate-plan or --self-test")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
