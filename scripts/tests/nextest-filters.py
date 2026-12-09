#!/usr/bin/env python3
"""Exercise filter extraction and zero-match detection without a Rust build."""

import importlib.util
from pathlib import Path

script = Path("scripts/check-nextest-filters.py")
spec = importlib.util.spec_from_file_location("nextest_filters", script)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)

names = ["suite::kept", "suite::other"]
assert module.check_filter("test(kept) | test(missing)", names) == ["missing"]
assert module.check_filter("test(/^suite::(kept|other)$/)", names) == []
assert module.check_filter("test(=suite::kept) | test(=kept)", names) == ["=kept"]
manifest = """[tasks."one"]
run = "nextest run -E 'test(kept)'"
[tasks."two"]
run = [
  "nextest run -E 'test(missing)'",
]
"""
assert list(module.manifest_runs(manifest)) == [
    ("one", "nextest run -E 'test(kept)'"),
    ("two", "nextest run -E 'test(missing)'"),
]
print("Nextest filter guard fixtures passed.")
