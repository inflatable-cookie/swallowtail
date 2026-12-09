#!/usr/bin/env bash
set -euo pipefail

# Ensure the pinned Node runtime is on PATH, then run the given command.
#
#   bash scripts/ensure-pinned-node.sh -- <command> [args...]
#   bash scripts/ensure-pinned-node.sh --print-bin
#
# The Pi SDK sidecar wire tests assert the exact qualified Node runtime, and
# CI pins that runtime from config/pins.env. A host whose default Node
# is anything else fails those tests, so the QA and test selectors that run
# them execute through this wrapper: local runs match CI without changing the
# host default. The exact-version assertion in the tests stays; this wrapper
# never skips those tests and never loosens what they accept.
#
# Resolution order:
#   1. a `node` already on PATH that reports the pinned version is used as-is;
#   2. otherwise a previously verified copy in the cache is used;
#   3. otherwise the official nodejs.org tarball for the pinned version is
#      fetched, checked against its embedded SHA-256 (taken from the official
#      SHASUMS256.txt for the release), extracted into the cache, and used.
#
# The cache defaults to $XDG_CACHE_HOME/swallowtail/pinned-node (else
# ~/.cache/swallowtail/pinned-node); SWALLOWTAIL_PINNED_NODE_CACHE overrides
# it. When the cache already holds the pinned runtime this wrapper makes no
# network request, so provisioned runs work offline. Any download, checksum,
# or extraction failure exits non-zero and names the cause.

pinned_repo_root=$(cd "$(dirname "$0")/.." && pwd)
# shellcheck source=config/pins.env
source "$pinned_repo_root/config/pins.env"

pinned_version=$SWALLOWTAIL_NODE_VERSION
pinned_base="https://nodejs.org/dist/v${pinned_version}"

pinned_print_bin=false
if [[ ${1:-} == "--print-bin" ]]; then
  if (( $# != 1 )); then
    printf 'usage: %s (-- <command> [args...] | --print-bin)\n' "$0" >&2
    exit 2
  fi
  pinned_print_bin=true
elif [[ $# -eq 0 || $1 == "--" && $# -eq 1 ]]; then
  printf 'usage: %s (-- <command> [args...] | --print-bin)\n' "$0" >&2
  exit 2
elif [[ $1 == "--" ]]; then
  shift
fi

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) pinned_platform=darwin-arm64 ;;
  Darwin-x86_64) pinned_platform=darwin-x64 ;;
  Linux-x86_64) pinned_platform=linux-x64 ;;
  Linux-aarch64 | Linux-arm64) pinned_platform=linux-arm64 ;;
  *)
    printf 'ensure-pinned-node: unsupported platform %s-%s\n' "$(uname -s)" "$(uname -m)" >&2
    exit 2
    ;;
esac

# Official SHA-256 checksums for node-v${pinned_version}-<platform>.tar.xz
# are pinned alongside SWALLOWTAIL_NODE_VERSION in config/pins.env.
case "$pinned_platform" in
  darwin-arm64) pinned_sha256=$SWALLOWTAIL_NODE_SHA256_DARWIN_ARM64 ;;
  darwin-x64) pinned_sha256=$SWALLOWTAIL_NODE_SHA256_DARWIN_X64 ;;
  linux-arm64) pinned_sha256=$SWALLOWTAIL_NODE_SHA256_LINUX_ARM64 ;;
  linux-x64) pinned_sha256=$SWALLOWTAIL_NODE_SHA256_LINUX_X64 ;;
esac

pinned_cache=${SWALLOWTAIL_PINNED_NODE_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/swallowtail/pinned-node}
pinned_dir="$pinned_cache/node-v${pinned_version}-${pinned_platform}"
pinned_node="$pinned_dir/bin/node"

pinned_version_matches() {
  [[ -x $1 ]] && [[ "$("$1" --version 2>/dev/null)" == "v${pinned_version}" ]]
}

if command -v node >/dev/null 2>&1 && pinned_version_matches "$(command -v node)"; then
  : # The host runtime is already the pinned one; leave PATH alone.
elif pinned_version_matches "$pinned_node"; then
  export PATH="$pinned_dir/bin:$PATH"
else
  if ! command -v curl >/dev/null 2>&1; then
    printf 'ensure-pinned-node: curl is required to fetch Node %s\n' "$pinned_version" >&2
    exit 127
  fi
  if ! command -v tar >/dev/null 2>&1; then
    printf 'ensure-pinned-node: tar is required to extract Node %s\n' "$pinned_version" >&2
    exit 127
  fi

  mkdir -p "$pinned_cache"
  pinned_lock="$pinned_cache/.lock-node-v${pinned_version}-${pinned_platform}"
  pinned_owns_lock=false
  pinned_tmp=""
  pinned_stage=""

  # Only the run that created the lock removes it, and the same exit path
  # removes this run's scratch directories, so no early exit leaves either
  # behind and a waiter never removes a lock it does not hold.
  pinned_cleanup() {
    if [[ -n $pinned_tmp ]]; then
      rm -rf "$pinned_tmp"
    fi
    if [[ -n $pinned_stage ]]; then
      rm -rf "$pinned_stage"
    fi
    if [[ $pinned_owns_lock == true ]]; then
      pinned_owns_lock=false
      rm -rf "$pinned_lock"
    fi
  }
  trap pinned_cleanup EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM

  # The lock records its owner's pid. A lock whose owner is gone is stale and
  # is taken down at once; a run killed past its trap must not stall the next
  # run for the whole wait. A lock with no pid yet is either being written or
  # predates pid files, and counts as live until it is ten minutes old.
  pinned_lock_holder_alive() {
    local holder
    holder=$(cat "$pinned_lock/pid" 2>/dev/null || true)
    if [[ $holder =~ ^[0-9]+$ ]]; then
      ps -p "$holder" >/dev/null 2>&1
      return
    fi
    [[ -z $(find "$pinned_lock" -maxdepth 0 -mmin +10 2>/dev/null) ]]
  }

  pinned_waited=0
  while true; do
    if mkdir "$pinned_lock" 2>/dev/null; then
      pinned_owns_lock=true
      printf '%s\n' "$$" >"$pinned_lock/pid"
      break
    fi
    # Another run holds the lock. Whoever finishes provisioning, the cache is
    # the answer, so stop waiting as soon as it holds the pinned runtime.
    if pinned_version_matches "$pinned_node"; then
      break
    fi
    if ! pinned_lock_holder_alive; then
      # Rename first: of several waiters, exactly one moves the stale lock.
      pinned_stale="$pinned_lock.stale.$$"
      if mv "$pinned_lock" "$pinned_stale" 2>/dev/null; then
        rm -rf "$pinned_stale"
      fi
      continue
    fi
    if (( pinned_waited >= 600 )); then
      printf 'ensure-pinned-node: timed out waiting for %s\n' "$pinned_lock" >&2
      exit 1
    fi
    sleep 1
    pinned_waited=$((pinned_waited + 1))
  done

  # Provisioning runs only while this run holds the lock; a run that stopped
  # waiting because the cache filled in has nothing left to do.
  if ! pinned_version_matches "$pinned_node"; then
    pinned_tmp=$(mktemp -d "${TMPDIR:-/tmp}/swallowtail-pinned-node.XXXXXXXX")
    pinned_tarball="node-v${pinned_version}-${pinned_platform}.tar.xz"
    curl --fail --show-error --location --retry 3 \
      --output "$pinned_tmp/$pinned_tarball" \
      "$pinned_base/$pinned_tarball"

    if command -v shasum >/dev/null 2>&1; then
      pinned_actual=$(shasum -a 256 "$pinned_tmp/$pinned_tarball")
      pinned_actual=${pinned_actual%% *}
    elif command -v sha256sum >/dev/null 2>&1; then
      pinned_actual=$(sha256sum "$pinned_tmp/$pinned_tarball")
      pinned_actual=${pinned_actual%% *}
    else
      printf 'ensure-pinned-node: shasum or sha256sum is required to verify Node %s\n' "$pinned_version" >&2
      exit 127
    fi
    if [[ $pinned_actual != "$pinned_sha256" ]]; then
      printf 'ensure-pinned-node: checksum mismatch for %s\n' "$pinned_tarball" >&2
      exit 1
    fi

    # Extract beside the final directory and rename it into place, so a
    # concurrent reader sees the whole runtime or none of it, never a tree
    # that is half extracted.
    pinned_stage=$(mktemp -d "$pinned_cache/.stage.XXXXXXXX")
    tar -xJf "$pinned_tmp/$pinned_tarball" -C "$pinned_stage"
    rm -rf "$pinned_dir"
    mv "$pinned_stage/node-v${pinned_version}-${pinned_platform}" "$pinned_dir"
    if ! pinned_version_matches "$pinned_node"; then
      printf 'ensure-pinned-node: extracted Node %s failed its version check\n' "$pinned_version" >&2
      exit 1
    fi
  fi
  pinned_cleanup
  trap - EXIT INT TERM
  export PATH="$pinned_dir/bin:$PATH"
fi

if [[ $pinned_print_bin == true ]]; then
  if command -v node >/dev/null 2>&1 && pinned_version_matches "$(command -v node)"; then
    printf '%s\n' "$(dirname "$(command -v node)")"
  else
    printf '%s\n' "$pinned_dir/bin"
  fi
  exit 0
fi

exec "$@"
