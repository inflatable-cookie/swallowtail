#!/usr/bin/env bash
set -euo pipefail

release_repo_root=$(cd "$(dirname "$0")/.." && pwd)
cd "$release_repo_root"

# shellcheck source=scripts/release-version-identity.sh
source "$release_repo_root/scripts/release-version-identity.sh"
release_load_version_identity

# shellcheck source=config/pins.env
source "$release_repo_root/config/pins.env"

release_immutable_baseline_dir=release-baselines/public-api-$release_previous_version
release_baseline_dir=release-baselines/public-api-$release_current_version
release_toolchain=$SWALLOWTAIL_PUBLIC_API_TOOLCHAIN
release_tool_version="cargo-public-api $SWALLOWTAIL_CARGO_PUBLIC_API_VERSION"

if [[ ! -d $release_baseline_dir ]]; then
  printf 'missing working baseline directory %s\n' "$release_baseline_dir" >&2
  exit 1
fi
if [[ ! -d $release_immutable_baseline_dir ]]; then
  printf 'missing immutable baseline directory %s\n' "$release_immutable_baseline_dir" >&2
  exit 1
fi

if ! command -v cargo-public-api >/dev/null 2>&1; then
  printf 'cargo-public-api %s is required; install it with cargo install cargo-public-api --version %s --locked\n' \
    "$SWALLOWTAIL_CARGO_PUBLIC_API_VERSION" "$SWALLOWTAIL_CARGO_PUBLIC_API_VERSION" >&2
  exit 1
fi

if [[ $(cargo-public-api --version) != "$release_tool_version" ]]; then
  printf 'expected %s, found %s\n' "$release_tool_version" "$(cargo-public-api --version)" >&2
  exit 1
fi

if ! rustup run "$release_toolchain" rustc --version >/dev/null 2>&1; then
  printf '%s is required; install it with rustup toolchain install %s --profile minimal\n' \
    "$release_toolchain" "$release_toolchain" >&2
  exit 1
fi

release_tmp_root=${TMPDIR:-/tmp}
release_tmp_root=${release_tmp_root%/}
release_actual_dir=$(mktemp -d "${release_tmp_root}/swallowtail-public-api.XXXXXXXX")
trap 'rm -rf "$release_actual_dir"' EXIT

bash scripts/generate-public-api-baseline.sh "$release_actual_dir"
release_expected_packages="$release_baseline_dir/packages.txt"
diff -u "$release_expected_packages" "$release_actual_dir/packages.txt"
release_package_count=$(wc -l < "$release_expected_packages" | tr -d ' ')
release_immutable_count=$(wc -l < "$release_immutable_baseline_dir/packages.txt" | tr -d ' ')

# The zero-removal rule is the patch bump's guarantee: a patch keeps every item
# the previous tag released. A pre-1.0 minor bump may remove public items, as
# Contract 036 permits, but only through review of the committed working
# baseline: the exact diff below still fails until every removal is written
# into `public-api-<current>` deliberately.
release_current_line=${release_current_version%.*}
release_previous_line=${release_previous_version%.*}
if [[ $release_current_line == "$release_previous_line" ]]; then
  release_removal_policy=immutable
else
  release_removal_policy=reviewed
fi

# Package drops follow the reviewed removal list shared with the route gates:
# none on a patch line, and exactly the listed packages on a new minor line.
PYTHONDONTWRITEBYTECODE=1 python3 scripts/release_removals.py package \
  "$release_immutable_baseline_dir/packages.txt" \
  "$release_expected_packages" \
  "$release_previous_version" "$release_current_version"

release_check_packages="$release_actual_dir/union-packages.txt"
LC_ALL=C sort -u \
  "$release_expected_packages" \
  "$release_immutable_baseline_dir/packages.txt" \
  > "$release_check_packages"

while IFS= read -r release_package; do
  release_api="$release_baseline_dir/$release_package.txt"
  release_immutable_api="$release_immutable_baseline_dir/$release_package.txt"
  release_in_expected=false
  if grep -Fxq "$release_package" "$release_expected_packages"; then
    release_in_expected=true
  fi
  release_in_immutable=false
  if grep -Fxq "$release_package" "$release_immutable_baseline_dir/packages.txt"; then
    release_in_immutable=true
  fi

  if [[ $release_removal_policy == immutable && $release_in_immutable == true ]]; then
    if [[ ! -f $release_immutable_api ]]; then
      printf 'missing immutable v%s release API baseline: %s\n' \
        "$release_previous_version" "$release_immutable_api" >&2
      exit 1
    fi
    if [[ $release_in_expected != true || ! -f $release_api ]]; then
      printf 'v%s release API removes an immutable v%s package: %s\n' \
        "$release_current_version" "$release_previous_version" "$release_package" >&2
      exit 1
    fi
    release_removed_api="$release_actual_dir/$release_package.removed.txt"
    release_grep_status=0
    grep -Fvx -f "$release_api" \
      "$release_immutable_api" \
      > "$release_removed_api" || release_grep_status=$?
    if [[ $release_grep_status -ne 0 && $release_grep_status -ne 1 ]]; then
      printf 'public API removal check failed for %s (grep exit %s)\n' \
        "$release_package" "$release_grep_status" >&2
      exit "$release_grep_status"
    fi
    if [[ -s "$release_removed_api" ]]; then
      printf 'v%s release API removes an immutable v%s item: %s\n' \
        "$release_current_version" "$release_previous_version" "$release_package" >&2
      cat "$release_removed_api" >&2
      exit 1
    fi
  fi

  if [[ $release_in_expected == true ]]; then
    diff -u \
      "$release_api" \
      "$release_actual_dir/$release_package.txt"
  fi
done < "$release_check_packages"

if [[ $release_removal_policy == immutable ]]; then
  printf 'semantic API passed: %s packages at v%s; immutable v%s remains %s; no API removals are permitted in this patch\n' \
    "$release_package_count" "$release_current_version" \
    "$release_previous_version" "$release_immutable_count"
else
  printf 'semantic API passed: %s packages at v%s; v%s removals are reviewed in the exact v%s snapshot diff\n' \
    "$release_package_count" "$release_current_version" \
    "$release_previous_version" "$release_current_version"
fi
