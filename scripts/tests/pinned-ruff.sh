#!/usr/bin/env bash
set -euo pipefail

ruff_test_repo_root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$ruff_test_repo_root"

# shellcheck source=config/pins.env
source config/pins.env
ruff_test_real_bash=$(command -v bash)
ruff_test_tmp_root=${TMPDIR:-/tmp}
ruff_test_fixtures=()
ruff_test_fixture_path=""
ruff_test_cleanup() {
  if ((${#ruff_test_fixtures[@]})); then
    rm -rf "${ruff_test_fixtures[@]}"
  fi
}
trap ruff_test_cleanup EXIT

ruff_test_fixture() {
  local ruff_test_name=$1
  ruff_test_fixture_path=$(mktemp -d \
    "$ruff_test_tmp_root/swallowtail-pinned-ruff-$ruff_test_name.XXXXXXXX")
  ruff_test_fixtures+=("$ruff_test_fixture_path")
}

ruff_test_expect_failure() {
  local ruff_test_expected=$1
  shift
  local ruff_test_output
  if ruff_test_output=$("$@" 2>&1); then
    printf 'expected pinned-Ruff wrapper failure\n' >&2
    exit 1
  fi
  if [[ "$ruff_test_output" != *"$ruff_test_expected"* ]]; then
    printf 'pinned-Ruff wrapper failure changed: %s\n' "$ruff_test_output" >&2
    exit 1
  fi
}

# Reject malformed invocations before inspecting tools or touching a cache.
ruff_test_expect_failure \
  "usage:" \
  "$ruff_test_real_bash" scripts/ensure-pinned-ruff.sh
ruff_test_expect_failure \
  "usage:" \
  "$ruff_test_real_bash" scripts/ensure-pinned-ruff.sh --
ruff_test_expect_failure \
  "usage:" \
  "$ruff_test_real_bash" scripts/ensure-pinned-ruff.sh --print-bin extra

# A matching host tool wins without launching Python or making a cache.
ruff_test_fixture host
ruff_test_host_root=$ruff_test_fixture_path
ruff_test_host_bin="$ruff_test_host_root/bin"
mkdir -p "$ruff_test_host_bin"
cat >"$ruff_test_host_bin/ruff" <<EOF
#!/usr/bin/env bash
printf 'ruff %s\\n' '$SWALLOWTAIL_RUFF_VERSION'
EOF
cat >"$ruff_test_host_bin/python3" <<'EOF'
#!/usr/bin/env bash
printf 'unexpected python3 invocation\n' >&2
exit 99
EOF
chmod +x "$ruff_test_host_bin/ruff" "$ruff_test_host_bin/python3"
ruff_test_host_bin_found=$(PATH="$ruff_test_host_bin:$PATH" \
  "$ruff_test_real_bash" scripts/ensure-pinned-ruff.sh --print-bin)
[[ "$ruff_test_host_bin_found" == "$ruff_test_host_bin" ]]

# A cached venv takes precedence over a wrong host Ruff and works offline.
ruff_test_fixture cache
ruff_test_cache_root=$ruff_test_fixture_path
ruff_test_cache_bin="$ruff_test_cache_root/ruff-$SWALLOWTAIL_RUFF_VERSION/bin"
ruff_test_wrong_bin="$ruff_test_cache_root/wrong-bin"
mkdir -p "$ruff_test_cache_bin" "$ruff_test_wrong_bin"
cat >"$ruff_test_cache_bin/ruff" <<EOF
#!/usr/bin/env bash
printf 'ruff %s\\n' '$SWALLOWTAIL_RUFF_VERSION'
EOF
cat >"$ruff_test_wrong_bin/ruff" <<'EOF'
#!/usr/bin/env bash
printf 'ruff 0.0.0\n'
EOF
cat >"$ruff_test_wrong_bin/python3" <<'EOF'
#!/usr/bin/env bash
printf 'unexpected python3 invocation\n' >&2
exit 99
EOF
chmod +x "$ruff_test_cache_bin/ruff" \
  "$ruff_test_wrong_bin/ruff" "$ruff_test_wrong_bin/python3"
ruff_test_cached_bin_found=$(PATH="$ruff_test_wrong_bin:$PATH" \
  SWALLOWTAIL_PINNED_RUFF_CACHE="$ruff_test_cache_root" \
  "$ruff_test_real_bash" scripts/ensure-pinned-ruff.sh --print-bin)
[[ "$ruff_test_cached_bin_found" == "$ruff_test_cache_bin" ]]
ruff_test_cached_version=$(PATH="$ruff_test_wrong_bin:$PATH" \
  SWALLOWTAIL_PINNED_RUFF_CACHE="$ruff_test_cache_root" \
  "$ruff_test_real_bash" scripts/ensure-pinned-ruff.sh -- ruff --version)
[[ "$ruff_test_cached_version" == "ruff $SWALLOWTAIL_RUFF_VERSION" ]]

# A missing cache creates an isolated venv with exactly the configured pin.
ruff_test_fixture install
ruff_test_install_root=$ruff_test_fixture_path
ruff_test_install_bin="$ruff_test_install_root/bin"
ruff_test_install_cache="$ruff_test_install_root/cache"
ruff_test_install_log="$ruff_test_install_root/python.log"
mkdir -p "$ruff_test_install_bin"
cat >"$ruff_test_install_bin/ruff" <<'EOF'
#!/usr/bin/env bash
printf 'ruff 0.0.0\n'
EOF
cat >"$ruff_test_install_bin/python3" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >>"${RUFF_TEST_LOG:?}"
case "${1:-} ${2:-}" in
  "-m venv")
    mkdir -p "${3:?}/bin"
    cp "$0" "${3:?}/bin/python"
    ;;
  "-m pip")
    case " $* " in
      *" ruff==${RUFF_TEST_VERSION:?} "*) ;;
      *) printf 'unexpected Ruff install arguments: %s\n' "$*" >&2; exit 98 ;;
    esac
    cat >"$(dirname "$0")/ruff" <<'RUFF'
#!/usr/bin/env bash
if [[ ${1:-} == --version ]]; then
  printf 'ruff %s\n' "${RUFF_TEST_VERSION:?}"
  exit 0
fi
printf '%s\n' "$*" >>"${RUFF_TEST_COMMAND_LOG:?}"
RUFF
    chmod +x "$(dirname "$0")/ruff"
    ;;
  *)
    printf 'unexpected fake python3 arguments: %s\n' "$*" >&2
    exit 97
    ;;
esac
EOF
chmod +x "$ruff_test_install_bin/ruff" "$ruff_test_install_bin/python3"

ruff_test_provisioned_bin=$(PATH="$ruff_test_install_bin:$PATH" \
  SWALLOWTAIL_PINNED_RUFF_CACHE="$ruff_test_install_cache" \
  RUFF_TEST_LOG="$ruff_test_install_log" \
  RUFF_TEST_COMMAND_LOG="$ruff_test_install_root/ruff-command.log" \
  RUFF_TEST_VERSION="$SWALLOWTAIL_RUFF_VERSION" \
  "$ruff_test_real_bash" scripts/ensure-pinned-ruff.sh --print-bin)
ruff_test_expected_bin="$ruff_test_install_cache/ruff-$SWALLOWTAIL_RUFF_VERSION/bin"
[[ "$ruff_test_provisioned_bin" == "$ruff_test_expected_bin" ]]
[[ $(wc -l <"$ruff_test_install_log") -eq 2 ]]
if ! rg -q -- "ruff==$SWALLOWTAIL_RUFF_VERSION" "$ruff_test_install_log"; then
  printf 'pinned Ruff install did not use config/pins.env: %s\n' \
    "$(cat "$ruff_test_install_log")" >&2
  exit 1
fi

# The wrapper exports its verified tool path to the child command, then reuses
# the venv without running the installer again.
ruff_test_command_output=$(PATH="$ruff_test_install_bin:$PATH" \
  SWALLOWTAIL_PINNED_RUFF_CACHE="$ruff_test_install_cache" \
  RUFF_TEST_LOG="$ruff_test_install_log" \
  RUFF_TEST_COMMAND_LOG="$ruff_test_install_root/ruff-command.log" \
  RUFF_TEST_VERSION="$SWALLOWTAIL_RUFF_VERSION" \
  "$ruff_test_real_bash" scripts/ensure-pinned-ruff.sh -- ruff --version)
[[ "$ruff_test_command_output" == "ruff $SWALLOWTAIL_RUFF_VERSION" ]]
[[ $(wc -l <"$ruff_test_install_log") -eq 2 ]]

printf 'pinned-Ruff bootstrap tests passed\n'
