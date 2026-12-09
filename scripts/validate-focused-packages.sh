#!/usr/bin/env bash
set -euo pipefail

validation_repo_root=$(cd "$(dirname "$0")/.." && pwd)
cd "$validation_repo_root"

source "$validation_repo_root/scripts/validation/package-scope.sh"

validation_parse_package_scope "$@"

if [[ "$validation_plan" == true ]]; then
  printf 'selector=validate:focused\n'
  printf 'mode=plan\n'
  validation_print_packages
  printf 'features=all\n'
  printf 'proof=nextest\n'
  printf 'proof=warnings-denied-all-target-clippy\n'
  exit 0
fi

validation_started=$SECONDS
if validation_package_selected swallowtail-adapter-pi; then
  # The Pi package suite embeds the real-Node sidecar wire proof, which
  # asserts the pinned runtime; provision it so local runs match CI.
  validation_pinned_node_bin=$(bash "$validation_repo_root/scripts/ensure-pinned-node.sh" --print-bin)
  export PATH="$validation_pinned_node_bin:$PATH"
fi
# Both proofs build every feature, as the workspace suite and the currentness
# lints do, so a feature-gated path is not left unbuilt and untested.
bash "$validation_repo_root/scripts/oxide-rust.sh" nextest run \
  --locked \
  --all-features \
  "${validation_cargo_package_args[@]}"
bash "$validation_repo_root/scripts/oxide-rust.sh" clippy \
  --locked \
  --all-features \
  "${validation_cargo_package_args[@]}" \
  --all-targets \
  -- \
  -D warnings

printf 'focused package validation passed for %s package(s) in %s seconds\n' \
  "${#validation_packages[@]}" "$((SECONDS - validation_started))"
