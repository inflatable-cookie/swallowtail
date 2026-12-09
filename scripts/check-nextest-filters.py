#!/usr/bin/env python3
"""Check each Effigy nextest test predicate against its selected binaries."""

import json
import re
import shlex
import subprocess
import sys
from pathlib import Path


TOKEN = re.compile(r"test\((/(?:\\.|[^/])*/|[^()]*)\)")


def check_filter(expression, names):
    tokens = TOKEN.findall(expression)
    if expression.count("test(") != len(tokens):
        raise ValueError(f"cannot parse test predicate: {expression}")
    missing = []
    for token in tokens:
        if token.startswith("/") and token.endswith("/"):
            matches = any(re.search(token[1:-1], name) for name in names)
        elif token.startswith("="):
            matches = token[1:] in names
        else:
            matches = any(token in name for name in names)
        if not matches:
            missing.append(token)
    return missing


def main():
    manifest = Path("effigy.toml").read_text()
    runs = list(manifest_runs(manifest))
    if manifest.count("test(") != sum(run.count("test(") for _, run in runs):
        raise ValueError("unparsed test predicate in effigy.toml")
    failures = []
    inventories = {}
    checked = 0
    for task, run in runs:
        words = shlex.split(run)
        for segment in split_commands(words):
            if "nextest" not in segment or "-E" not in segment:
                continue
            start = segment.index("nextest")
            if segment[start + 1] != "run":
                raise ValueError(f"unexpected nextest command in {task}")
            if segment.count("-E") != 1:
                raise ValueError(f"unexpected filter arguments in {task}")
            filter_index = segment.index("-E", start)
            args = segment[start + 2 : filter_index]
            args = [arg for arg in args if arg != "--no-fail-fast"]
            key = tuple(args)
            if key not in inventories:
                command = [
                    "bash",
                    "scripts/oxide-rust.sh",
                    "nextest",
                    "list",
                    *args,
                    "--message-format",
                    "json",
                ]
                print(f"Listing nextest tests for {task}", flush=True)
                result = subprocess.run(
                    command, check=True, stdout=subprocess.PIPE, text=True
                )
                inventory = json.loads(result.stdout)
                inventories[key] = [
                    name
                    for suite in inventory["rust-suites"].values()
                    for name in suite["testcases"]
                ]
            expression = segment[filter_index + 1]
            checked += expression.count("test(")
            for token in check_filter(expression, inventories[key]):
                failures.append(
                    f"{task}: test({token}) matches no test in its selected binaries"
                )
    if checked != manifest.count("test("):
        raise ValueError("test predicate outside a supported nextest command")
    if failures:
        print("\n".join(failures), file=sys.stderr)
        return 1
    print("All Effigy nextest test predicates match selected tests.")
    return 0


def manifest_runs(manifest):
    task = None
    in_array = False
    for line in manifest.splitlines():
        section = re.fullmatch(r'\[tasks\."([^"]+)"\]', line.strip())
        if section:
            task = section.group(1)
            in_array = False
        elif line.startswith("["):
            task = None
        elif task:
            stripped = line.strip()
            if stripped == "run = [":
                in_array = True
            elif in_array and stripped == "]":
                in_array = False
            elif stripped.startswith('run = "') or (
                in_array and stripped.startswith('"')
            ):
                value = stripped.removeprefix("run = ").removesuffix(",")
                yield task, json.loads(value)


def split_commands(words):
    segment = []
    for word in words:
        if word == "--then":
            yield segment
            segment = []
        else:
            segment.append(word)
    yield segment


if __name__ == "__main__":
    sys.exit(main())
