#!/usr/bin/env bash

# Exact consumer selection and resolved-identity lock assertions for the
# consumer proof (scripts/verify-consumers.sh). Pure bash and awk: no Cargo,
# no network, no checkout access. Sourced by the proof and by its script
# fixtures, never executed directly.

# consumer_proof_scratch_root <projects-root>: choose the run-owned build root.
# A Nucleus worker's disk-backed run scratch takes precedence over the local
# sibling-checkout default; the explicit Swallowtail override wins over both.
consumer_proof_scratch_root() {
  local projects_root=$1
  printf '%s' "${SWALLOWTAIL_CONSUMER_PROOF_ROOT:-${NUCLEUS_RUN_SCRATCH:-$projects_root}}"
}

# consumer_proof_validate_selection <known-ids> <selected>...
# <known-ids> is newline-separated. Every unknown selected name is reported;
# returns nonzero when any selected name is not a known consumer id, so a
# mixed selection cannot silently prove only its known subset.
consumer_proof_validate_selection() {
  local known=$1
  shift
  local selected unknown_found=0
  for selected in "$@"; do
    if ! grep -qxF -- "$selected" <<< "$known"; then
      printf 'unknown consumer: %s\n' "$selected" >&2
      unknown_found=1
    fi
  done
  if ((unknown_found)); then
    printf 'known consumers:\n' >&2
    local known_id
    while IFS= read -r known_id; do
      [[ -n $known_id ]] || continue
      printf '  %s\n' "$known_id" >&2
    done <<< "$known"
    return 1
  fi
}

# consumer_proof_crate_version <repo-root> <crate-name>: print this tree's
# version of the crate, following version.workspace inheritance. Fails when
# the crate is not in this tree or has no resolvable version.
consumer_proof_crate_version() {
  local root=$1 name=$2
  local manifest="$root/crates/$name/Cargo.toml"
  if [[ ! -f $manifest ]]; then
    printf 'consumer proof: %s is not in this tree; cannot prove its identity\n' "$name" >&2
    return 1
  fi
  local version
  version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$manifest" | head -n 1)
  if [[ -z $version ]] && grep -q '^version\.workspace = true' "$manifest"; then
    version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -n 1)
  fi
  if [[ -z $version ]]; then
    printf 'consumer proof: %s has no resolvable version in this tree\n' "$name" >&2
    return 1
  fi
  printf '%s\n' "$version"
}

# consumer_proof_locked_swallowtail <lock>: print one tab-separated row per
# locked swallowtail-* package: name, version, sourced (0/1), source text.
consumer_proof_locked_swallowtail() {
  local lock=$1
  awk '
    function flush() {
      if (have) printf "%s\t%s\t%d\t%s\n", lname, lversion, lsourced, lsource
      have = 0; lname = ""; lversion = ""; lsourced = 0; lsource = ""
    }
    /^\[\[package\]\]$/ { flush(); next }
    {
      if ($0 ~ /^name = "swallowtail-/) {
        have = 1
        lname = $3; gsub(/"/, "", lname)
        lversion = ""; lsourced = 0; lsource = ""
      } else if ($0 ~ /^name = /) {
        flush()
      } else if (have && $0 ~ /^version = /) {
        lversion = $3; gsub(/"/, "", lversion)
      } else if (have && $0 ~ /^source = /) {
        lsourced = 1
        lsource = $3; gsub(/"/, "", lsource)
      }
    }
    END { flush() }
  ' "$lock"
}

# consumer_proof_assert_local_identities <repo-root> <lock> <expected-names>
# <expected-names> is newline-separated (possibly empty). Every locked
# swallowtail-* package must resolve to this tree: a remote `source` fails,
# and a package this tree owns must carry this tree's version. Every expected
# name must be present. An expected name cargo dropped (stale lock entry,
# or not needed by this command's resolve) carries no resolved identity to
# prove; a later command that needs it re-adds it through the patch, and the
# assertion after that command checks it then. A patch the resolver ignored (registry fallback at
# the same version) fails here even though the original git prefix is gone.
consumer_proof_assert_local_identities() {
  local root=$1 lock=$2 expected=$3
  local failed=0
  local entries name version sourced source tree_version
  entries=$(consumer_proof_locked_swallowtail "$lock")
  while IFS=$'\t' read -r name version sourced source; do
    [[ -n $name ]] || continue
    if ((sourced)); then
      printf 'consumer proof: %s resolves from %s, not this tree\n' "$name" "$source" >&2
      failed=1
      continue
    fi
    if [[ -f $root/crates/$name/Cargo.toml ]]; then
      tree_version=""
      if ! tree_version=$(consumer_proof_crate_version "$root" "$name"); then
        failed=1
        continue
      fi
      if [[ $version != "$tree_version" ]]; then
        printf "consumer proof: %s resolves as %s, not this tree's %s\n" \
          "$name" "$version" "$tree_version" >&2
        failed=1
      fi
    fi
  done <<< "$entries"
  local want
  while IFS= read -r want; do
    [[ -n $want ]] || continue
    # A patched name cargo dropped carries no resolved identity to prove.
    if ! grep -q "^$want"$'\t' <<< "$entries"; then
      continue
    fi
    if [[ ! -f $root/crates/$want/Cargo.toml ]]; then
      printf 'consumer proof: %s is in the consumer lock but not in this tree; cannot prove its identity\n' "$want" >&2
      failed=1
    fi
  done <<< "$expected"
  return "$failed"
}
