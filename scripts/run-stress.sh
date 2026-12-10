#!/usr/bin/env bash
set -euo pipefail

# Fail-closed Nextest stress wrapper.
#
# Usage:
#   run-stress.sh <package> <filter> [count]
#   run-stress.sh --check <output-file> [expected-count]
#   run-stress.sh --help
#
# The first form runs one Nextest stress proof through the shared Oxide route
# and fails unless the summary reports every iteration passed. plain
# `nextest run --stress-count N` exits 0 even when iterations fail, so a
# stress claim must never rest on the child status alone.
#
# The --check form parses an already-captured output file without starting
# any build; the selector self-test uses it against the fixtures in
# scripts/tests/fixtures/stress-*.txt. Both forms fail closed on a missing
# or unparseable summary.

stress_repo_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
stress_helper="$stress_repo_root/scripts/oxide-rust.sh"
stress_default_count=10

stress_usage() {
  cat >&2 <<'USAGE'
usage: run-stress.sh <package> <filter> [count]
       run-stress.sh --check <output-file> [expected-count]
USAGE
}

# Parse one captured Nextest output file. Prints the matched summary on
# success. Fails when no summary line is present, when the line does not
# parse, when completed/passed/total disagree, or when the total disagrees
# with the expected count.
stress_check_file() {
  local stress_file=$1
  local stress_expected=${2:-}
  local stress_match
  local stress_done
  local stress_total
  local stress_passed

  if [[ ! -f "$stress_file" ]]; then
    printf 'stress summary missing: not a file: %s\n' "$stress_file" >&2
    return 1
  fi
  stress_match=$(grep -E 'stress run iterations:' "$stress_file" | tail -n 1 || true)
  if [[ -z "$stress_match" ]]; then
    printf 'stress summary missing or unparseable in %s: expected N/N stress run iterations: N passed\n' "$stress_file" >&2
    return 1
  fi
  # Anchor the whole line to the recognized Nextest summary shape:
  # leading text other than the `Summary [...]` prefix and trailing text
  # such as `, 1 failed` must both fail, never satisfy the proof through
  # a matching substring.
  if [[ "$stress_match" =~ ^[[:space:]]*Summary\ \[[^]]*\][[:space:]]+([0-9]+)/([0-9]+)\ stress\ run\ iterations:\ ([0-9]+)\ passed[[:space:]]*$ ]]; then
    stress_done=${BASH_REMATCH[1]}
    stress_total=${BASH_REMATCH[2]}
    stress_passed=${BASH_REMATCH[3]}
  else
    printf 'stress run failed: %s (expected every iteration passed)\n' "$stress_match" >&2
    return 1
  fi
  if (( 10#$stress_total < 1 )); then
    printf 'stress summary missing or unparseable in %s: non-positive total: %s\n' "$stress_file" "$stress_match" >&2
    return 1
  fi
  if (( 10#$stress_done != 10#$stress_total )) || (( 10#$stress_passed != 10#$stress_total )); then
    printf 'stress run failed: %s (expected every iteration passed)\n' "$stress_match" >&2
    return 1
  fi
  if [[ -n "$stress_expected" ]]; then
    if ! [[ "$stress_expected" =~ ^[1-9][0-9]*$ ]]; then
      printf 'stress proof needs a positive integer count, not %q\n' "$stress_expected" >&2
      return 2
    fi
    if (( 10#$stress_total != 10#$stress_expected )); then
      printf 'stress run failed: %s (expected %s iterations)\n' "$stress_match" "$stress_expected" >&2
      return 1
    fi
  fi
  printf 'stress summary passed: %s\n' "$stress_match"
}

stress_is_package() {
  local stress_candidate=$1
  local stress_metadata
  stress_metadata=$(bash "$stress_helper" metadata --no-deps --format-version 1)
  jq -e --arg package "$stress_candidate" 'any(.packages[]; .name == $package)' <<< "$stress_metadata" > /dev/null
}

if (( $# == 1 )) && [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
  stress_usage
  exit 0
fi

if (( $# >= 1 )) && [[ "${1:-}" == "--check" ]]; then
  if (( $# < 2 || $# > 3 )); then
    stress_usage
    exit 2
  fi
  stress_check_file "${2:-}" "${3:-}"
  exit $?
fi

if (( $# < 2 || $# > 3 )); then
  stress_usage
  exit 2
fi

stress_package=$1
stress_filter=$2
stress_count=${3:-$stress_default_count}

if [[ "$stress_package" == -* ]]; then
  printf 'stress proof package must not look like an option: %s\n' "$stress_package" >&2
  exit 2
fi
if [[ -z "$stress_filter" ]]; then
  printf 'stress proof needs a Nextest filter expression\n' >&2
  exit 2
fi
if ! [[ "$stress_count" =~ ^[1-9][0-9]*$ ]]; then
  printf 'stress proof needs a positive integer count, not %q\n' "$stress_count" >&2
  exit 2
fi
if ! stress_is_package "$stress_package"; then
  printf 'stress proof package is not an exact workspace package: %s\n' "$stress_package" >&2
  exit 2
fi

stress_log_base=${TMPDIR:-/tmp}
while [[ "$stress_log_base" == */ && "$stress_log_base" != / ]]; do
  stress_log_base=${stress_log_base%/}
done
stress_log=$(mktemp "$stress_log_base/swallowtail-stress.XXXXXXXX")
stress_cleanup() {
  rm -f -- "$stress_log"
}
trap stress_cleanup EXIT

stress_helper_status=0
bash "$stress_helper" nextest run --locked -p "$stress_package" -E "$stress_filter" --stress-count "$stress_count" 2>&1 | tee "$stress_log" || stress_helper_status=$?
if (( stress_helper_status != 0 )); then
  printf 'stress proof Nextest command failed with status %s\n' "$stress_helper_status" >&2
  exit "$stress_helper_status"
fi
stress_check_file "$stress_log" "$stress_count"
