#!/usr/bin/env python3
"""Prove the public cross-classification check rejects an invalid feature value."""

from __future__ import annotations

import csv
import os
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
FEATURE_MATRIX = REPO_ROOT / "docs/guides/provider-solution-feature-matrix.csv"
CROSS_CHECK = REPO_ROOT / "scripts/provider_route_matrix/cross_classification.py"


def main() -> None:
    with FEATURE_MATRIX.open(newline="", encoding="utf-8") as source:
        reader = csv.DictReader(source)
        headers = reader.fieldnames
        rows = list(reader)
    if headers is None:
        raise SystemExit("feature matrix has no header")

    target = next(row for row in rows if row["route_id"] == "claude-agent.sdk")
    target["registered_tools"] = "Yse"

    with tempfile.TemporaryDirectory(
        prefix="provider-route-matrix-vocabulary-", dir=os.environ.get("TMPDIR") or None
    ) as fixture_dir:
        fixture_matrix = Path(fixture_dir) / "feature-matrix.csv"
        with fixture_matrix.open("w", newline="", encoding="utf-8") as output:
            writer = csv.DictWriter(output, fieldnames=headers)
            writer.writeheader()
            writer.writerows(rows)

        result = subprocess.run(
            [sys.executable, "-B", str(CROSS_CHECK), str(fixture_matrix)],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            check=False,
        )

    expected_error = "claude-agent.sdk registered_tools has invalid feature value 'Yse'"
    if result.returncode == 0 or expected_error not in result.stderr:
        raise SystemExit(
            "cross-classification fixture did not reject the registered_tools typo; "
            f"exit={result.returncode}, stderr={result.stderr!r}"
        )
    print("provider route matrix vocabulary fixture rejected the registered_tools typo")


if __name__ == "__main__":
    main()
