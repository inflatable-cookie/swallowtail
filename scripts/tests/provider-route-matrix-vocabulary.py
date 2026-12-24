#!/usr/bin/env python3
"""Prove the public cross-classification check rejects an invalid feature value."""

from __future__ import annotations

import contextlib
import csv
import importlib.util
import io
import os
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
ROUTE_MATRIX = REPO_ROOT / "docs/guides/provider-route-matrix.md"
FEATURE_MATRIX = REPO_ROOT / "docs/guides/provider-solution-feature-matrix.csv"
ACTIVITY_MATRIX = REPO_ROOT / "docs/guides/provider-solution-activity-matrix.csv"
CROSS_CHECK = REPO_ROOT / "scripts/provider_route_matrix/cross_classification.py"
ROUTE_INVENTORY = REPO_ROOT / "scripts/provider_route_matrix/route_inventory.py"
ACTIVITY_CHECK = REPO_ROOT / "scripts/check-provider-activity-matrix.py"


def check_lifecycle_version_drift(fixture_dir: Path) -> None:
    """Prove the lifecycle version-parity check rejects stale ceilings and missing exclusions."""
    source = ROUTE_MATRIX.read_text(encoding="utf-8")
    start_marker = "<!-- provider-session-lifecycle-matrix:start -->"
    end_marker = "<!-- provider-session-lifecycle-matrix:end -->"
    pre, rest = source.split(start_marker, 1)
    lifecycle, post = rest.split(end_marker, 1)

    mutations = [
        (
            "stale segment ceiling",
            lifecycle.replace("`0.3.284..=0.3.356`", "`0.3.284..=0.3.337`", 1).replace(
                "`2.1.284..=2.1.356`", "`2.1.284..=2.1.337`", 1
            ),
            "does not match segment ceiling",
        ),
        (
            "stale qualified-through ceiling",
            lifecycle.replace(
                "qualified through `0.3.356`/native `2.1.356`",
                "qualified through `0.3.337`/native `2.1.337`",
                1,
            ),
            "does not match segment ceiling",
        ),
        (
            "missing coupled exclusion",
            lifecycle.replace("/`0.3.344`", "", 1).replace("/`2.1.344`", "", 1),
            "drifted from primary route row",
        ),
        (
            "uncoupled exclusion",
            lifecycle.replace("/`2.1.344`", "", 1),
            "coupled 1:1",
        ),
    ]

    for label, mutated_lifecycle, expected_error in mutations:
        fixture_route_matrix = (
            fixture_dir / f"route-matrix-{label.replace(' ', '-')}.md"
        )
        fixture_route_matrix.write_text(
            f"{pre}{start_marker}{mutated_lifecycle}{end_marker}{post}",
            encoding="utf-8",
        )
        result = subprocess.run(
            [
                sys.executable,
                "-B",
                str(ROUTE_INVENTORY),
                "--check-claude-sdk-lifecycle-versions",
                str(fixture_route_matrix),
                str(FEATURE_MATRIX),
            ],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        if result.returncode == 0 or expected_error not in result.stderr:
            raise SystemExit(
                f"lifecycle version check did not reject {label}; "
                f"exit={result.returncode}, stderr={result.stderr!r}"
            )


def check_activity_summary(fixture_dir: Path) -> None:
    """Prove the activity summary counts validated data and rejects stale topology."""
    result = subprocess.run(
        [sys.executable, "-B", str(ACTIVITY_CHECK)],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    expected_summary = "2 topology-capable operations, 0 operator-control operations"
    if result.returncode != 0 or expected_summary not in result.stdout:
        raise SystemExit(
            "activity matrix check did not report the current topology summary; "
            f"exit={result.returncode}, stdout={result.stdout!r}, "
            f"stderr={result.stderr!r}"
        )

    with ACTIVITY_MATRIX.open(newline="", encoding="utf-8") as source:
        reader = csv.DictReader(source)
        headers = reader.fieldnames
        rows = list(reader)
    if headers is None:
        raise SystemExit("activity matrix has no header")

    target = next(
        row
        for row in rows
        if row["route_id"] == "codex.exec"
        and row["operation_shape"] == "structured-run"
    )
    for column in (
        "subagent_observation",
        "subagent_parentage",
        "child_activity_attribution",
        "provider_collaboration_actions",
        "operator_control",
    ):
        target[column] = "unavailable"
    fixture_matrix = fixture_dir / "activity-matrix.csv"
    with fixture_matrix.open("w", newline="", encoding="utf-8") as output:
        writer = csv.DictWriter(output, fieldnames=headers)
        writer.writeheader()
        writer.writerows(rows)

    spec = importlib.util.spec_from_file_location(
        "provider_activity_matrix_check", ACTIVITY_CHECK
    )
    if spec is None or spec.loader is None:
        raise SystemExit("could not load the provider activity matrix check")
    activity_check = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(activity_check)
    activity_check.MATRIX = fixture_matrix

    try:
        with contextlib.redirect_stdout(io.StringIO()):
            activity_check.main()
    except SystemExit as error:
        expected_rejection = "child-topology truth changed"
        if expected_rejection not in str(error):
            raise SystemExit(
                "changed activity topology did not reject stale expected inventory; "
                f"error={error}"
            ) from error
    else:
        raise SystemExit(
            "changed activity topology did not reject stale expected inventory"
        )

    activity_check.POSITIVE_TOPOLOGY.pop(("codex.exec", "structured-run"))
    changed_output = io.StringIO()
    with contextlib.redirect_stdout(changed_output):
        activity_check.main()
    expected_changed_summary = (
        "1 topology-capable operations, 0 operator-control operations"
    )
    if expected_changed_summary not in changed_output.getvalue():
        raise SystemExit(
            "activity matrix check did not derive counts from changed validation data; "
            f"stdout={changed_output.getvalue()!r}"
        )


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
        check_lifecycle_version_drift(Path(fixture_dir))
        check_activity_summary(Path(fixture_dir))

    expected_error = "claude-agent.sdk registered_tools has invalid feature value 'Yse'"
    if result.returncode == 0 or expected_error not in result.stderr:
        raise SystemExit(
            "cross-classification fixture did not reject the registered_tools typo; "
            f"exit={result.returncode}, stderr={result.stderr!r}"
        )
    print(
        "provider route matrix vocabulary fixture rejected the registered_tools typo "
        "and lifecycle version drift, and proved the activity summary counts"
    )


if __name__ == "__main__":
    main()
