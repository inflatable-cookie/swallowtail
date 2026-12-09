#!/usr/bin/env bash
# Lint the maintained scripts, hooks and workflows with the tool versions pinned
# in config/pins.env. Modes:
#   shell-syntax  bash -n over every maintained shell script (check:oxide-routing)
#   shell         shellcheck over the same scripts (lint:shell)
#   python        Ruff check over scripts/ (lint:python)
#   workflows     actionlint over .github/workflows (lint:workflows)
# The shell glob below is the only list of shell scripts; the routing test reads
# these patterns instead of a hand-kept list.
set -euo pipefail

script_lint_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$script_lint_root"
# shellcheck source=config/pins.env
source "$script_lint_root/config/pins.env"

if (( $# != 1 )); then
  printf 'usage: check-script-lint.sh shell-syntax|shell|python|workflows\n' >&2
  exit 2
fi

shopt -s nullglob
shell_scripts=(scripts/*.sh scripts/*/*.sh scripts/git-hooks/*)
shopt -u nullglob
if (( ${#shell_scripts[@]} == 0 )); then
  printf 'script lint: the shell glob matched no scripts\n' >&2
  exit 1
fi

# Both arguments are "tool version" strings, so the message names each once.
require_tool_version() {
  local expected=$1 found=$2
  if [[ "$found" != "$expected" ]]; then
    printf 'script lint needs %s on PATH; found: %s\n' "$expected" "${found:-none}" >&2
    printf 'Install the pinned tool and prefix PATH (see docs/guides/validation-tiers.md).\n' >&2
    exit 127
  fi
}

case "$1" in
  shell-syntax)
    for shell_script in "${shell_scripts[@]}"; do
      bash -n "$shell_script"
    done
    printf 'shell syntax passed: %s scripts\n' "${#shell_scripts[@]}"
    ;;
  shell)
    shellcheck_found=$(shellcheck --version 2> /dev/null | sed -n 's/^version: /shellcheck /p' || true)
    require_tool_version "shellcheck $SWALLOWTAIL_SHELLCHECK_VERSION" "$shellcheck_found"
    # -P SCRIPTDIR resolves each `source` relative to the sourcing script.
    shellcheck -x -P SCRIPTDIR "${shell_scripts[@]}"
    printf 'shellcheck passed: %s scripts\n' "${#shell_scripts[@]}"
    ;;
  python)
    ruff_found=$(ruff --version 2> /dev/null || true)
    require_tool_version "ruff $SWALLOWTAIL_RUFF_VERSION" "$ruff_found"
    ruff check --no-cache -- scripts
    ;;
  workflows)
    actionlint_found=$(actionlint -version 2> /dev/null | head -n 1 | sed 's/^/actionlint /' || true)
    require_tool_version "actionlint $SWALLOWTAIL_ACTIONLINT_VERSION" "$actionlint_found"
    actionlint
    printf 'actionlint passed: .github/workflows\n'
    ;;
  *)
    printf 'unknown script lint mode: %s\n' "$1" >&2
    exit 2
    ;;
esac
