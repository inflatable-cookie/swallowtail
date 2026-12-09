#!/usr/bin/env bash
set -euo pipefail

# Ensure the pinned Ruff is on PATH, then run the given command.
#
#   bash scripts/ensure-pinned-ruff.sh -- <command> [args...]
#   bash scripts/ensure-pinned-ruff.sh --print-bin
#
# The local lint selector uses the same Ruff pin as hosted CI without asking
# each worker to install it by hand. A matching host Ruff is used as-is;
# otherwise the wrapper reuses or creates an isolated venv in the local cache.
#
# The cache defaults to $XDG_CACHE_HOME/swallowtail/pinned-ruff (else
# ~/.cache/swallowtail/pinned-ruff); SWALLOWTAIL_PINNED_RUFF_CACHE overrides
# it. Once the cache holds the pinned Ruff, the wrapper makes no network
# request. A first install needs python3, venv/pip support, and package-index
# access.

ruff_repo_root=$(cd "$(dirname "$0")/.." && pwd)
# shellcheck source=config/pins.env
source "$ruff_repo_root/config/pins.env"

ruff_version=$SWALLOWTAIL_RUFF_VERSION
ruff_venv_name="ruff-$ruff_version"
ruff_cache=${SWALLOWTAIL_PINNED_RUFF_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/swallowtail/pinned-ruff}
ruff_venv="$ruff_cache/$ruff_venv_name"
ruff_cached="$ruff_venv/bin/ruff"

ruff_print_bin=false
if [[ ${1:-} == "--print-bin" ]]; then
  if (( $# != 1 )); then
    printf 'usage: %s (-- <command> [args...] | --print-bin)\n' "$0" >&2
    exit 2
  fi
  ruff_print_bin=true
elif [[ $# -eq 0 || $1 == "--" && $# -eq 1 ]]; then
  printf 'usage: %s (-- <command> [args...] | --print-bin)\n' "$0" >&2
  exit 2
elif [[ $1 == "--" ]]; then
  shift
fi

ruff_version_matches() {
  [[ -x $1 ]] && [[ "$("$1" --version 2>/dev/null)" == "ruff $ruff_version" ]]
}

ruff_bin=""
if command -v ruff >/dev/null 2>&1 && ruff_version_matches "$(command -v ruff)"; then
  ruff_bin=$(dirname "$(command -v ruff)")
elif ruff_version_matches "$ruff_cached"; then
  ruff_bin="$ruff_venv/bin"
else
  if ! command -v python3 >/dev/null 2>&1; then
    printf 'ensure-pinned-ruff: python3 is required to install Ruff %s\n' "$ruff_version" >&2
    exit 127
  fi

  ruff_python=$(command -v python3)
  mkdir -p "$ruff_cache"
  ruff_lock="$ruff_cache/.lock-ruff-$ruff_version"
  ruff_owns_lock=false
  ruff_installing=false

  ruff_cleanup() {
    if [[ $ruff_installing == true ]]; then
      rm -rf "$ruff_venv"
    fi
    if [[ $ruff_owns_lock == true ]]; then
      ruff_owns_lock=false
      rm -rf "$ruff_lock"
    fi
  }
  trap ruff_cleanup EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM

  # A lock without a live owner is stale and can be taken over immediately.
  # A lock with no pid yet counts as live until it is ten minutes old.
  ruff_lock_holder_alive() {
    local holder
    holder=$(cat "$ruff_lock/pid" 2>/dev/null || true)
    if [[ $holder =~ ^[0-9]+$ ]]; then
      ps -p "$holder" >/dev/null 2>&1
      return
    fi
    [[ -z $(find "$ruff_lock" -maxdepth 0 -mmin +10 2>/dev/null) ]]
  }

  ruff_waited=0
  while true; do
    if mkdir "$ruff_lock" 2>/dev/null; then
      ruff_owns_lock=true
      printf '%s\n' "$$" >"$ruff_lock/pid"
      break
    fi
    # A concurrent run may have completed the venv while this run waited.
    if ruff_version_matches "$ruff_cached"; then
      break
    fi
    if ! ruff_lock_holder_alive; then
      ruff_stale="$ruff_lock.stale.$$"
      if mv "$ruff_lock" "$ruff_stale" 2>/dev/null; then
        rm -rf "$ruff_stale"
      fi
      continue
    fi
    if (( ruff_waited >= 600 )); then
      printf 'ensure-pinned-ruff: timed out waiting for %s\n' "$ruff_lock" >&2
      exit 1
    fi
    sleep 1
    ruff_waited=$((ruff_waited + 1))
  done

  if ! ruff_version_matches "$ruff_cached"; then
    # Venvs embed their absolute path, so create the environment at its final
    # cache path while holding the lock rather than moving a staged venv.
    rm -rf "$ruff_venv"
    ruff_installing=true
    if ! "$ruff_python" -m venv "$ruff_venv"; then
      printf 'ensure-pinned-ruff: failed to create a venv for Ruff %s\n' "$ruff_version" >&2
      exit 1
    fi
    if ! "$ruff_venv/bin/python" -m pip install \
      --disable-pip-version-check --no-input --quiet "ruff==$ruff_version"; then
      printf 'ensure-pinned-ruff: failed to install Ruff %s\n' "$ruff_version" >&2
      exit 1
    fi
    if ! ruff_version_matches "$ruff_cached"; then
      printf 'ensure-pinned-ruff: installed Ruff failed its version check\n' >&2
      exit 1
    fi
    ruff_installing=false
  fi

  ruff_cleanup
  trap - EXIT INT TERM
  ruff_bin="$ruff_venv/bin"
fi

if [[ $ruff_print_bin == true ]]; then
  printf '%s\n' "$ruff_bin"
  exit 0
fi

export PATH="$ruff_bin:$PATH"
exec "$@"
