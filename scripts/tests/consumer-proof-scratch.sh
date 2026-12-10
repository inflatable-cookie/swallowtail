#!/usr/bin/env bash
set -euo pipefail

test_repo_root=$(cd "$(dirname "$0")/../.." && pwd)
# shellcheck source=scripts/validation/consumer-proof.sh
source "$test_repo_root/scripts/validation/consumer-proof.sh"

test_tmp_root=${NUCLEUS_TEST_TMPDIR:-${TMPDIR:-}}
if [[ -z $test_tmp_root || ! -d $test_tmp_root ]]; then
  printf 'consumer proof scratch fixture needs an existing NUCLEUS_TEST_TMPDIR or TMPDIR\n' >&2
  exit 2
fi
test_tmp_root=${test_tmp_root%/}
test_scratch=$(mktemp -d "$test_tmp_root/consumer-proof-scratch.XXXXXXXX")
trap 'rm -rf "$test_scratch"' EXIT

test_projects_root="$test_scratch/projects"
test_run_scratch="$test_scratch/run"
test_override="$test_scratch/override"

observed=$(
  unset SWALLOWTAIL_CONSUMER_PROOF_ROOT NUCLEUS_RUN_SCRATCH
  consumer_proof_scratch_root "$test_projects_root"
)
if [[ $observed != "$test_projects_root" ]]; then
  printf 'expected local projects root %s, got %s\n' "$test_projects_root" "$observed" >&2
  exit 1
fi

observed=$(
  SWALLOWTAIL_CONSUMER_PROOF_ROOT= \
    NUCLEUS_RUN_SCRATCH="$test_run_scratch" \
    consumer_proof_scratch_root "$test_projects_root"
)
if [[ $observed != "$test_run_scratch" ]]; then
  printf 'expected Nucleus run scratch %s, got %s\n' "$test_run_scratch" "$observed" >&2
  exit 1
fi

observed=$(
  SWALLOWTAIL_CONSUMER_PROOF_ROOT="$test_override" \
    NUCLEUS_RUN_SCRATCH="$test_run_scratch" \
    consumer_proof_scratch_root "$test_projects_root"
)
if [[ $observed != "$test_override" ]]; then
  printf 'expected explicit proof root %s, got %s\n' "$test_override" "$observed" >&2
  exit 1
fi

printf 'consumer proof scratch fixtures passed\n'
