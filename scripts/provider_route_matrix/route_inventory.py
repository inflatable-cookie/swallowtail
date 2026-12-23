"""Authoritative production route inventory derived from the feature matrix.

The feature-matrix CSV is the single source for route identity. Every
consumer of the production-route inventory derives from this module: the shell
route-matrix check, the integration-guide and activity-matrix parsers, and
the consumer front door. Provider-session lifecycle posture is per-route
data that must be supplied explicitly; missing entries fail loudly.
"""

from __future__ import annotations

import csv
import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
FEATURE_MATRIX = REPO / "docs" / "guides" / "provider-solution-feature-matrix.csv"
EXPECTED_ROUTE_COUNT = 16

# Provider-session lifecycle posture per route:
# (persistent-session posture, management binding, archive, restore, delete,
# deletion strength). Data, not inventory: a new route must gain an explicit
# entry here or the check fails.
LIFECYCLE_POSTURES: dict[str, tuple[str, str, str, str, str, str]] = {
    "claude-agent.sdk": ("unsupported", "no", "unsupported", "unsupported", "unsupported", "unsupported"),
    "cline.acp": ("unsupported", "no", "unsupported", "unsupported", "unsupported", "unsupported"),
    "copilot-cli.acp": ("unsupported", "no", "unsupported", "unsupported", "unsupported", "unsupported"),
    "goose.acp": ("unsupported", "no", "unsupported", "unsupported", "unsupported", "unsupported"),
    "kiro.acp": ("unsupported", "no", "unsupported", "unsupported", "unsupported", "unsupported"),
    "deepagents.acp": ("unsupported", "no", "unsupported", "unsupported", "unsupported", "unsupported"),
    "oh-my-pi.acp": ("unsupported", "no", "unsupported", "unsupported", "unsupported", "unsupported"),
    "codex.app-server": ("supported", "yes", "supported", "supported", "supported", "ProviderHardDeleted"),
    "codex.exec": ("not-applicable", "no", "not-applicable", "not-applicable", "not-applicable", "not-applicable"),
    "cursor-agent.acp": ("unsupported", "no", "unsupported", "unsupported", "unsupported", "unsupported"),
    "gemini-cli.acp": ("unsupported", "no", "unsupported", "unsupported", "unsupported", "unsupported"),
    "grok-build.acp": ("unsupported", "no", "unsupported", "unsupported", "unsupported", "unsupported"),
    "openai-compatible.chat": ("not-applicable", "no", "not-applicable", "not-applicable", "not-applicable", "not-applicable"),
    "opencode.acp": ("unsupported", "no", "unsupported", "unsupported", "unsupported", "unsupported"),
    "opencode.http": ("supported", "yes", "unsupported", "unsupported", "supported", "ProviderDataDeleted"),
    "pi.sdk-sidecar": ("supported", "yes", "unsupported", "unsupported", "unsupported", "unsupported"),
}


def production_routes() -> list[str]:
    """Returns the production route identities from the feature matrix."""
    with FEATURE_MATRIX.open(newline="", encoding="utf-8") as source:
        rows = list(csv.DictReader(source))
    routes = [
        route
        for row in rows
        for route in re.split(r"\s*(?:;|\+)\s*", row["route_id"])
    ]
    if len(routes) != EXPECTED_ROUTE_COUNT or len(set(routes)) != EXPECTED_ROUTE_COUNT:
        raise SystemExit(
            "provider solution feature matrix must cover "
            f"{EXPECTED_ROUTE_COUNT} unique route identities, found {len(routes)}"
        )
    return routes


def lifecycle_posture_rows() -> list[str]:
    """Returns sorted `route|posture|...` rows for every production route."""
    rows = []
    for route in production_routes():
        posture = LIFECYCLE_POSTURES.get(route)
        if posture is None:
            raise SystemExit(
                f"provider session lifecycle posture is missing for route: {route}"
            )
        rows.append("|".join((route, *posture)))
    return sorted(rows)


LIFECYCLE_START = "<!-- provider-session-lifecycle-matrix:start -->"
LIFECYCLE_END = "<!-- provider-session-lifecycle-matrix:end -->"
_SEGMENT_RE = re.compile(r"\b(0\.3\.\d+)\.\.=(0\.3\.\d+)\b")
_NATIVE_SEGMENT_RE = re.compile(r"\b(2\.1\.\d+)\.\.=(2\.1\.\d+)\b")
_QUALIFIED_THROUGH_RE = re.compile(
    r"\bqualified through (0\.3\.\d+)/native (2\.1\.\d+)\b"
)
_EXCLUSIONS_RE = re.compile(r"\bunpublished\s+(.*?)\s+points excluded\b", re.DOTALL)
_PKG_VERSION_RE = re.compile(r"\b0\.3\.(\d+)\b")
_NATIVE_VERSION_RE = re.compile(r"\b2\.1\.(\d+)\b")


def _extract_claude_sdk_version_posture(
    text: str, label: str
) -> tuple[
    tuple[str, str],
    tuple[str, str],
    tuple[str, str],
    tuple[str, ...],
    tuple[str, ...],
]:
    plain = text.replace("`", "")
    pkg_segments = _SEGMENT_RE.findall(plain)
    native_segments = _NATIVE_SEGMENT_RE.findall(plain)
    qualified = _QUALIFIED_THROUGH_RE.findall(plain)
    exclusion_match = _EXCLUSIONS_RE.search(plain)
    if len(pkg_segments) != 1 or len(native_segments) != 1:
        raise SystemExit(
            f"claude-agent.sdk {label} must contain exactly one package and one native segment"
        )
    if len(qualified) != 1:
        raise SystemExit(
            f"claude-agent.sdk {label} must contain exactly one qualified-through ceiling"
        )
    if exclusion_match is None:
        raise SystemExit(
            f"claude-agent.sdk {label} must list unpublished excluded package and native points"
        )
    exclusion_text = exclusion_match.group(1)
    pkg_exclusions = tuple(_PKG_VERSION_RE.findall(exclusion_text))
    native_exclusions = tuple(_NATIVE_VERSION_RE.findall(exclusion_text))
    if not pkg_exclusions or pkg_exclusions != native_exclusions:
        raise SystemExit(
            f"claude-agent.sdk {label} unpublished exclusions must be non-empty and "
            f"coupled 1:1 (package={pkg_exclusions}, native={native_exclusions})"
        )
    pkg_seg = pkg_segments[0]
    native_seg = native_segments[0]
    qual_pkg, qual_native = qualified[0]
    if (qual_pkg, qual_native) != (pkg_seg[1], native_seg[1]):
        raise SystemExit(
            f"claude-agent.sdk {label} qualified-through ({qual_pkg}/{qual_native}) "
            f"does not match segment ceiling ({pkg_seg[1]}/{native_seg[1]})"
        )
    return pkg_seg, native_seg, qualified[0], pkg_exclusions, native_exclusions


def check_claude_sdk_lifecycle_versions(
    route_matrix_path: Path, feature_matrix_path: Path
) -> None:
    """Checks claude-agent.sdk version ceiling and exclusions match across matrix rows."""
    content = route_matrix_path.read_text(encoding="utf-8")
    try:
        pre_lifecycle, rest = content.split(LIFECYCLE_START, 1)
        lifecycle_block, _ = rest.split(LIFECYCLE_END, 1)
    except ValueError as error:
        raise SystemExit(
            f"provider route matrix is missing lifecycle markers: {error}"
        ) from error

    primary_rows = [
        line
        for line in pre_lifecycle.splitlines()
        if line.startswith("| `claude-agent.sdk` |")
    ]
    lifecycle_rows = [
        line
        for line in lifecycle_block.splitlines()
        if line.startswith("| `claude-agent.sdk` |")
    ]
    if len(primary_rows) != 1 or len(lifecycle_rows) != 1:
        raise SystemExit(
            "provider route matrix must contain exactly one primary and one lifecycle row "
            "for claude-agent.sdk"
        )

    primary_posture = _extract_claude_sdk_version_posture(
        primary_rows[0].split("|")[5].strip(), "primary route row"
    )
    lifecycle_posture = _extract_claude_sdk_version_posture(
        lifecycle_rows[0].split("|")[8].strip(), "lifecycle matrix row"
    )
    if lifecycle_posture != primary_posture:
        raise SystemExit(
            "claude-agent.sdk lifecycle matrix version posture drifted from primary route row: "
            f"lifecycle={lifecycle_posture} primary={primary_posture}"
        )

    with feature_matrix_path.open(newline="", encoding="utf-8") as source:
        csv_row = next(
            (
                row
                for row in csv.DictReader(source)
                if row["route_id"] == "claude-agent.sdk"
            ),
            None,
        )
    if csv_row is None:
        raise SystemExit("feature matrix is missing claude-agent.sdk row")
    csv_posture = _extract_claude_sdk_version_posture(
        csv_row["guaranteed_version_posture"], "feature matrix CSV row"
    )
    if lifecycle_posture != csv_posture:
        raise SystemExit(
            "claude-agent.sdk lifecycle matrix version posture drifted from feature matrix CSV: "
            f"lifecycle={lifecycle_posture} csv={csv_posture}"
        )


if __name__ == "__main__":
    if "--lifecycle-postures" in sys.argv:
        for row in lifecycle_posture_rows():
            print(row)
    elif "--check-claude-sdk-lifecycle-versions" in sys.argv:
        idx = sys.argv.index("--check-claude-sdk-lifecycle-versions")
        args = sys.argv[idx + 1 :]
        if len(args) != 2:
            raise SystemExit(
                "usage: route_inventory.py --check-claude-sdk-lifecycle-versions "
                "<route-matrix.md> <feature-matrix.csv>"
            )
        check_claude_sdk_lifecycle_versions(Path(args[0]), Path(args[1]))
    else:
        for route in production_routes():
            print(route)
