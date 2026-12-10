#!/usr/bin/env bash
set -euo pipefail

# Consumer proof: build each real consumer, at the revision pinned in
# config/consumer-proof.json, against this Swallowtail tree, and run the
# consumer's own provider-free tests over its Swallowtail paths.
#
#   scripts/verify-consumers.sh                 every consumer
#   scripts/verify-consumers.sh soundcheck ...  named consumers only
#
# Named selection is exact: an unknown name fails instead of silently
# proving the known subset.
#
# Each consumer is exported with `git archive` into a run-owned scratch root
# and redirected to this tree with a `[patch]` override there. The consumer
# checkouts are only read. Local-only: Bovine Desktop is a private repository.
# docs/knowledge/architecture/consumer-runtime-evidence.md owns what this
# proves and what it cannot.

release_repo_root=$(cd "$(dirname "$0")/.." && pwd)
cd "$release_repo_root"

source "$release_repo_root/scripts/validation/consumer-proof.sh"

if [[ ${GITHUB_ACTIONS:-} == "true" ]]; then
  printf 'consumer proof is local-only: it reads private sibling checkouts\n' >&2
  exit 2
fi

# Temporary-workspace proof: one `oxide exec --` lease through the shared
# helper's host-tool mode. The consumer workspaces are not this checkout, so
# they keep their own target and build directories in the scratch root below.
if [[ ${SWALLOWTAIL_OXIDE_EXEC_CHILD:-} != 1 ]]; then
  SWALLOWTAIL_OXIDE_EXEC_CHILD=1 exec bash "$release_repo_root/scripts/oxide-rust.sh" \
    --host-tool bash "$release_repo_root/scripts/verify-consumers.sh" "$@"
fi

source "$release_repo_root/config/pins.env"

proof_data="$release_repo_root/config/consumer-proof.json"
command -v jq > /dev/null || { printf 'consumer proof needs jq\n' >&2; exit 2; }

# Sibling checkouts live beside the main Swallowtail checkout, also from a
# linked worktree. SWALLOWTAIL_CONSUMER_PROJECTS_ROOT overrides.
proof_common_dir=$(cd "$(git rev-parse --git-common-dir)" && pwd)
proof_projects_root=${SWALLOWTAIL_CONSUMER_PROJECTS_ROOT:-$(dirname "$(dirname "$proof_common_dir")")}
proof_host=$(rustc -vV | sed -n 's/^host: //p')

# The proof builds three cold consumer workspaces, so its scratch root must
# not default to TMPDIR: a small test temp (the Nucleus barge-ram root is
# 2 GiB) cannot hold the builds, and under an Oxide lease TMPDIR is slot
# scratch whose bytes count against the Oxide pool. The default root sits
# beside the sibling checkouts, on their volume;
# SWALLOWTAIL_CONSUMER_PROOF_ROOT overrides it.
proof_tmp_root=${SWALLOWTAIL_CONSUMER_PROOF_ROOT:-$proof_projects_root}
proof_tmp_root=${proof_tmp_root%/}
mkdir -p "$proof_tmp_root"
proof_tmp=$(mktemp -d "${proof_tmp_root}/swallowtail-consumer-proof.XXXXXXXX")
trap 'rm -rf "$proof_tmp"' EXIT

# SWALLOWTAIL_CONSUMER_PROOF_CACHE keeps build output between runs; by default
# every run builds cold inside its own scratch root.
proof_build_root=${SWALLOWTAIL_CONSUMER_PROOF_CACHE:-$proof_tmp/build}
mkdir -p "$proof_build_root"

proof_source_commit=$(git rev-parse HEAD)
proof_source_state=clean
[[ -z $(git status --porcelain) ]] || proof_source_state=dirty
printf 'consumer proof: swallowtail %s (%s tree)\n' "$proof_source_commit" "$proof_source_state"

proof_git_source=$(jq -r '.swallowtail_git_source' "$proof_data")
proof_selected=("$@")
proof_results=()
proof_failed=0
# Newline-separated Swallowtail crate names the last patch step redirected;
# the lock assertion after each cargo command checks them by name, source
# and version.
proof_patch_names=

proof_known_ids=$(jq -r '.consumers[].id' "$proof_data")
if ((${#proof_selected[@]})) && ! consumer_proof_validate_selection "$proof_known_ids" "${proof_selected[@]}"; then
  exit 2
fi

proof_wanted() {
  local id=$1
  ((${#proof_selected[@]} == 0)) && return 0
  local selected
  for selected in "${proof_selected[@]}"; do
    [[ $selected == "$id" ]] && return 0
  done
  return 1
}

proof_field() {
  jq -r --argjson index "$1" ".consumers[\$index]$2" "$proof_data"
}

# Clones one consumer revision with shared objects. The clone only reads the
# checkout: its worktree, index and refs stay untouched. A real Git checkout,
# because consumer build scripts may read their own HEAD.
proof_export() {
  local checkout=$1 revision=$2 destination=$3
  if ! git -C "$checkout" cat-file -e "${revision}^{commit}" 2> /dev/null; then
    printf 'pinned revision %s is not in %s; fetch it there first\n' "$revision" "$checkout" >&2
    return 1
  fi
  mkdir -p "$(dirname "$destination")"
  git clone --quiet --shared --no-checkout "$checkout" "$destination"
  git -C "$destination" -c advice.detachedHead=false checkout --quiet --detach "$revision"
}

# proof_cargo <workdir> <build root> <toolchain|""> <cargo args...>. An empty
# toolchain lets the consumer's own rust-toolchain.toml choose.
proof_cargo() {
  local workdir=$1 target=$2 toolchain=$3
  shift 3
  (
    cd "$workdir"
    export CARGO_TARGET_DIR="$target/target"
    export CARGO_BUILD_BUILD_DIR="$target/build"
    if [[ -n $toolchain ]]; then
      export RUSTUP_TOOLCHAIN="$toolchain"
    else
      unset RUSTUP_TOOLCHAIN
    fi
    cargo "$@"
  )
}

proof_patch_workspace() {
  local manifest=$1 lock=$2
  local patch_names
  patch_names=$(awk -v source="source = \"git+$proof_git_source" '
    /^name = "swallowtail-/ { name = $3; gsub(/"/, "", name) }
    index($0, source) == 1 { print name }
  ' "$lock" | sort -u)
  if [[ -z $patch_names ]]; then
    printf 'no Swallowtail git packages in %s\n' "$lock" >&2
    return 1
  fi
  proof_patch_names=$patch_names
  # Drop the locked git entries so Cargo resolves those names through the
  # patch; every other locked package keeps its pinned version.
  awk -v source="source = \"git+$proof_git_source" '
    function flush() { if (block != "" && !drop) printf "%s", block; block = ""; drop = 0 }
    /^\[\[package\]\]$/ { flush() }
    { block = block $0 "\n"; if (index($0, source) == 1) drop = 1 }
    END { flush() }
  ' "$lock" > "$lock.proof" && mv "$lock.proof" "$lock"
  {
    printf '\n[patch."%s"]\n' "$proof_git_source"
    local name
    for name in $patch_names; do
      if [[ -d "$release_repo_root/crates/$name" ]]; then
        printf '%s = { path = "%s" }\n' "$name" "$release_repo_root/crates/$name"
      else
        printf 'consumer proof: %s is no longer in this tree; not patched\n' "$name" >&2
      fi
    done
  } >> "$manifest"
}

proof_install_courier() {
  local binaries=$1 target=$2
  proof_cargo "$release_repo_root" "$target" "$SWALLOWTAIL_CURRENT_STABLE" build --locked \
    -p swallowtail-host-local --features mediated-stdio-proxy \
    --bin swallowtail-registered-tool-courier
  mkdir -p "$binaries"
  cp "$target/target/debug/swallowtail-registered-tool-courier" \
    "$binaries/swallowtail-registered-tool-courier-$proof_host"
}

proof_cargo_workspace() {
  local index=$1 checkout=$2 source_root=$3 build=$4
  local workspace courier untracked
  workspace="$source_root/$(proof_field "$index" .workspace)"
  courier=$(proof_field "$index" '.registered_courier // empty')
  if [[ -n $courier ]]; then
    proof_install_courier "$source_root/$courier" "$build/courier" || return 1
  fi
  while IFS= read -r untracked; do
    [[ -n $untracked ]] || continue
    untracked=${untracked//\{host\}/$proof_host}
    if [[ -e "$checkout/$untracked" ]]; then
      mkdir -p "$(dirname "$source_root/$untracked")"
      cp "$checkout/$untracked" "$source_root/$untracked"
    else
      printf 'consumer proof: %s is not installed in the checkout\n' "$untracked" >&2
      return 1
    fi
  done < <(proof_field "$index" '.copy_untracked // [] | .[]')
  # Installed inputs too large to copy, such as node_modules, are linked
  # read-only from the checkout.
  while IFS= read -r untracked; do
    [[ -n $untracked ]] || continue
    if [[ -e "$checkout/$untracked" ]]; then
      ln -s "$checkout/$untracked" "$source_root/$untracked"
    else
      printf 'consumer proof: %s is not installed in the checkout\n' "$untracked" >&2
      return 1
    fi
  done < <(proof_field "$index" '.link_untracked // [] | .[]')

  proof_patch_workspace "$workspace/Cargo.toml" "$workspace/Cargo.lock" || return 1
  local count command_index
  count=$(proof_field "$index" '.commands | length')
  for ((command_index = 0; command_index < count; command_index++)); do
    local -a cargo_args=()
    while IFS= read -r argument; do
      cargo_args+=("$argument")
    done < <(proof_field "$index" ".commands[$command_index][]")
    printf 'consumer proof: cargo %s\n' "${cargo_args[*]}"
    proof_cargo "$workspace" "$build/consumer" "" "${cargo_args[@]}" || return 1
    consumer_proof_assert_local_identities "$release_repo_root" "$workspace/Cargo.lock" "$proof_patch_names" || return 1
  done
}

proof_staged_fixture() {
  local index=$1 source_root=$2 build=$3
  local staged="$proof_tmp/staged-$index"
  mkdir -p "$staged"
  cp "$source_root/$(proof_field "$index" .fixture)" "$staged/main.rs"
  {
    printf '[package]\nname = "swallowtail-consumer-proof-fixture"\nversion = "0.0.0"\n'
    printf 'edition = "2024"\npublish = false\n\n[workspace]\n\n[dependencies]\n'
    local name path
    while IFS=$'\t' read -r name path; do
      printf '%s = { path = "%s" }\n' "$name" "$source_root/$path"
    done < <(proof_field "$index" '.path_dependencies | to_entries[] | "\(.key)\t\(.value)"')
    while IFS= read -r name; do
      printf '%s = { path = "%s" }\n' "$name" "$release_repo_root/crates/$name"
    done < <(proof_field "$index" '.swallowtail_crates[]')
    printf '\n[[bin]]\nname = "consumer-proof-fixture"\npath = "main.rs"\n'
  } > "$staged/Cargo.toml"

  local expected observed
  expected=$(proof_field "$index" .expect_stdout)
  observed=$(proof_cargo "$staged" "$build/consumer" "$SWALLOWTAIL_CURRENT_STABLE" \
    run --quiet) || return 1
  if [[ $observed != "$expected" ]]; then
    printf 'fixture outcome differs\n  expected: %s\n  observed: %s\n' "$expected" "$observed" >&2
    return 1
  fi
  printf '%s\n' "$observed"
  consumer_proof_assert_local_identities "$release_repo_root" "$staged/Cargo.lock" \
    "$(proof_field "$index" '.swallowtail_crates[]')" || return 1
}

proof_count=$(jq '.consumers | length' "$proof_data")
for ((proof_index = 0; proof_index < proof_count; proof_index++)); do
  proof_id=$(proof_field "$proof_index" .id)
  proof_wanted "$proof_id" || continue
  proof_checkout="$proof_projects_root/$(proof_field "$proof_index" .checkout)"
  proof_revision=$(proof_field "$proof_index" .revision)
  proof_kind=$(proof_field "$proof_index" .kind)
  # Exports keep the sibling layout, so a consumer's `../<sibling>` path
  # dependencies resolve to the sibling's pinned export.
  proof_source="$proof_tmp/$proof_id/$(proof_field "$proof_index" .checkout)"
  proof_build="$proof_build_root/$proof_id"
  printf '\n== %s at %s (%s)\n' "$proof_id" "$proof_revision" "$proof_checkout"

  proof_status=pass
  if ! proof_export "$proof_checkout" "$proof_revision" "$proof_source"; then
    proof_status=fail
  fi
  while IFS=$'\t' read -r proof_sibling proof_sibling_revision; do
    [[ -n $proof_sibling ]] || continue
    printf 'sibling %s at %s\n' "$proof_sibling" "$proof_sibling_revision"
    proof_export "$proof_projects_root/$proof_sibling" "$proof_sibling_revision" \
      "$proof_tmp/$proof_id/$proof_sibling" || proof_status=fail
  done < <(proof_field "$proof_index" '.siblings // [] | .[] | "\(.checkout)\t\(.revision)"')
  if [[ $proof_status == pass ]]; then
    case $proof_kind in
      cargo-workspace)
        proof_cargo_workspace "$proof_index" "$proof_checkout" "$proof_source" "$proof_build" ||
          proof_status=fail
        ;;
      staged-fixture)
        proof_staged_fixture "$proof_index" "$proof_source" "$proof_build" || proof_status=fail
        ;;
      *)
        printf 'unknown consumer kind %s\n' "$proof_kind" >&2
        proof_status=fail
        ;;
    esac
  fi
  [[ $proof_status == pass ]] || proof_failed=1
  proof_results+=("$proof_status $proof_id $proof_revision")
done

if ((${#proof_results[@]} == 0)); then
  printf 'no consumer matched: %s\n' "${proof_selected[*]}" >&2
  exit 2
fi

printf '\nconsumer proof against swallowtail %s (%s tree):\n' \
  "$proof_source_commit" "$proof_source_state"
printf '  %s\n' "${proof_results[@]}"
exit "$proof_failed"
