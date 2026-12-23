#!/usr/bin/env bash
# The sed programs below match literal backticks in the Markdown route tables.
# shellcheck disable=SC2016
set -euo pipefail

# Keep route-matrix Python entry points from writing __pycache__ under scripts/.
export PYTHONDONTWRITEBYTECODE=1

route_matrix_repo_root=$(cd "$(dirname "$0")/.." && pwd)
cd "$route_matrix_repo_root"
# shellcheck source=scripts/release-version-identity.sh
source "$route_matrix_repo_root/scripts/release-version-identity.sh"
release_load_version_identity
route_matrix_file="$route_matrix_repo_root/docs/guides/provider-route-matrix.md"
feature_matrix_file="$route_matrix_repo_root/docs/guides/provider-solution-feature-matrix.csv"
route_matrix_actual=$(mktemp)
route_matrix_expected=$(mktemp)
route_lifecycle_rows=$(mktemp)
route_lifecycle_actual=$(mktemp)
route_lifecycle_posture_actual=$(mktemp)
route_lifecycle_posture_expected=$(mktemp)
trap 'rm -f "$route_matrix_actual" "$route_matrix_expected" "$route_lifecycle_rows" "$route_lifecycle_actual" "$route_lifecycle_posture_actual" "$route_lifecycle_posture_expected"' EXIT

sed '/<!-- provider-session-lifecycle-matrix:start -->/,$d' "$route_matrix_file" |
  sed -n 's/^| `\([^`]*\)` |.*$/\1/p' |
  LC_ALL=C sort > "$route_matrix_actual"

python3 "$route_matrix_repo_root/scripts/provider_route_matrix/route_inventory.py" |
  LC_ALL=C sort > "$route_matrix_expected"

if [ "$(wc -l < "$route_matrix_actual" | tr -d ' ')" -ne "$(wc -l < "$route_matrix_expected" | tr -d ' ')" ]; then
  printf 'provider route matrix must contain exactly %s route rows\n' \
    "$(wc -l < "$route_matrix_expected" | tr -d ' ')" >&2
  exit 1
fi

if [ -n "$(uniq -d "$route_matrix_actual")" ]; then
  printf 'provider route matrix contains duplicate route rows\n' >&2
  uniq -d "$route_matrix_actual" >&2
  exit 1
fi

diff -u "$route_matrix_expected" "$route_matrix_actual"

# Current-release guards only: the candidate baseline must equal the source
# inventory, and the source inventory may drop nothing from the immutable
# previous release unless the reviewed removal list names it.
python3 - "$route_matrix_repo_root" "$route_matrix_expected" \
  "$release_current_version" "$release_previous_version" <<'PY'
import sys
from pathlib import Path

root = Path(sys.argv[1])
current_route_file = Path(sys.argv[2])
current_version = sys.argv[3]
previous_version = sys.argv[4]


def fail(message: str) -> None:
    raise SystemExit(message)


immutable_route_file = root / f"release-baselines/production-routes-{previous_version}.txt"
candidate_route_file = root / f"release-baselines/production-routes-{current_version}.txt"

immutable_routes = {
    line.strip()
    for line in immutable_route_file.read_text().splitlines()
    if line.strip()
}
current_routes = {
    line.strip() for line in current_route_file.read_text().splitlines() if line.strip()
}
if not current_routes:
    fail("current route inventory is empty")
sys.path.insert(0, str(root / "scripts"))
from release_removals import RemovalError, check_drops, load_removals  # noqa: E402

try:
    check_drops(
        "route",
        immutable_routes,
        current_routes,
        load_removals(root, current_version)["route"],
        previous_version,
        current_version,
    )
except RemovalError as error:
    fail(f"current source route inventory against immutable v{previous_version}: {error}")

candidate_routes = {
    line.strip()
    for line in candidate_route_file.read_text().splitlines()
    if line.strip()
}
if candidate_routes != current_routes:
    fail(
        f"v{current_version} candidate route baseline must equal the current "
        f"{len(current_routes)}-route set: "
        f"added={sorted(candidate_routes - current_routes)}, "
        f"missing={sorted(current_routes - candidate_routes)}"
    )
PY

sed -n \
  '/<!-- provider-session-lifecycle-matrix:start -->/,/<!-- provider-session-lifecycle-matrix:end -->/p' \
  "$route_matrix_file" |
  sed -n '/^| `/p' > "$route_lifecycle_rows"

sed -n 's/^| `\([^`]*\)` |.*$/\1/p' "$route_lifecycle_rows" |
  LC_ALL=C sort > "$route_lifecycle_actual"

if [ "$(wc -l < "$route_lifecycle_actual" | tr -d ' ')" -ne "$(wc -l < "$route_matrix_expected" | tr -d ' ')" ]; then
  printf 'provider session lifecycle matrix must contain exactly %s route rows\n' \
    "$(wc -l < "$route_matrix_expected" | tr -d ' ')" >&2
  exit 1
fi

if [ -n "$(uniq -d "$route_lifecycle_actual")" ]; then
  printf 'provider session lifecycle matrix contains duplicate route rows\n' >&2
  uniq -d "$route_lifecycle_actual" >&2
  exit 1
fi

diff -u "$route_matrix_expected" "$route_lifecycle_actual"

awk -F '|' '
  function trim(value) {
    gsub(/^[[:space:]]+|[[:space:]]+$/, "", value)
    gsub(/`/, "", value)
    return value
  }

  /^\| `/ {
    route = trim($2)
    posture = trim($3)
    binding = trim($4)
    archive = trim($5)
    restore = trim($6)
    delete_action = trim($7)
    strength = trim($8)
    version = trim($9)
    cleanup = trim($10)

    if (version == "" || cleanup == "") {
      printf "provider session lifecycle row lacks version or cleanup evidence: %s\n", route > "/dev/stderr"
      exit 1
    }

    printf "%s|%s|%s|%s|%s|%s|%s\n",
      route, posture, binding, archive, restore, delete_action, strength
  }
' "$route_lifecycle_rows" | LC_ALL=C sort > "$route_lifecycle_posture_actual"

python3 "$route_matrix_repo_root/scripts/provider_route_matrix/route_inventory.py" \
  --lifecycle-postures | LC_ALL=C sort > "$route_lifecycle_posture_expected"

diff -u "$route_lifecycle_posture_expected" "$route_lifecycle_posture_actual"

python3 "$route_matrix_repo_root/scripts/provider_route_matrix/route_inventory.py" \
  --check-claude-sdk-lifecycle-versions "$route_matrix_file" "$feature_matrix_file"

python3 "$route_matrix_repo_root/scripts/provider_route_matrix/validate.py" \
  "$feature_matrix_file"

python3 "$route_matrix_repo_root/scripts/provider_route_matrix/cross_classification.py" \
  "$feature_matrix_file"

python3 "$route_matrix_repo_root/scripts/check-provider-activity-matrix.py"

printf 'provider route, lifecycle, feature, activity, and immutable v%s to current v%s removal checks passed\n' \
  "$release_previous_version" "$release_current_version"
