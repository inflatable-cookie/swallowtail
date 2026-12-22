#!/usr/bin/env bash
set -euo pipefail

validation_repo_root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$validation_repo_root"

source "$validation_repo_root/scripts/validation/archive.sh"
source "$validation_repo_root/scripts/validation/path.sh"
source "$validation_repo_root/scripts/validation/consumer-proof.sh"

validation_scratch_base=${TMPDIR:-/tmp}
while [[ "$validation_scratch_base" == */ && "$validation_scratch_base" != / ]]; do
  validation_scratch_base=${validation_scratch_base%/}
done
validation_real_mktemp=$(command -v mktemp)
validation_real_tar=$(command -v tar)
validation_cleanup_paths=()
validation_cleanup() {
  if ((${#validation_cleanup_paths[@]})); then
    rm -rf "${validation_cleanup_paths[@]}"
  fi
}
trap validation_cleanup EXIT

validation_expect_failure() {
  local validation_expected=$1
  shift
  local validation_output
  if validation_output=$("$@" 2>&1); then
    printf 'expected validation selector failure\n' >&2
    exit 1
  fi
  if [[ "$validation_output" != *"$validation_expected"* ]]; then
    printf 'validation selector failure changed: %s\n' "$validation_output" >&2
    exit 1
  fi
}

validation_focused_plan=$(
  bash scripts/validate-focused-packages.sh \
    --plan \
    swallowtail-adapter-pi \
    swallowtail-adapter-acp
)
[[ "$validation_focused_plan" == *"selector=validate:focused"* ]]
[[ "$validation_focused_plan" == *"package=swallowtail-adapter-pi"* ]]
[[ "$validation_focused_plan" == *"proof=warnings-denied-all-target-clippy"* ]]
# Both proofs build every feature, so a feature-gated path is never skipped.
[[ "$validation_focused_plan" == *"features=all"* ]]
validation_focused_commands=$(rg -c -- '--all-features' scripts/validate-focused-packages.sh)
if (( validation_focused_commands < 2 )); then
  printf 'validate:focused must pass --all-features to both nextest and clippy\n' >&2
  exit 1
fi

# The selectors that run the real-Node sidecar wire proof provision the
# pinned Node themselves, so local runs match CI whatever the host default
# Node is. The exact-version assertion in the tests stays.
validation_node_tasks=$(rg -c 'ensure-pinned-node\.sh -- bash scripts/' effigy.toml)
if (( validation_node_tasks < 6 )); then
  printf 'expected six pinned-Node selector runs in effigy.toml, found %s\n' "$validation_node_tasks" >&2
  exit 1
fi

if ! rg -Uq 'ensure-pinned-node\.sh" -- \\\n[[:space:]]+bash "\$release_repo_root/scripts/run-with-owned-cargo-target\.sh" cargo test' scripts/check-release-floor.sh; then
  printf 'package:release-floor must run workspace tests through the pinned-Node wrapper\n' >&2
  exit 1
fi
# The replay-cleanup selector runs the sidecar_driver binary, which embeds the
# real-Node wire proof, so it provisions the pinned Node like its siblings.
if ! rg -q '^run = "bash scripts/ensure-pinned-node\.sh -- .*-p swallowtail-adapter-pi .*--test sidecar_driver .*persistent_replay' effigy.toml; then
  printf 'validate:pi-replay-cleanup must run through the pinned-Node wrapper\n' >&2
  exit 1
fi
if ! rg -q 'ensure-pinned-node' scripts/validate-focused-packages.sh; then
  printf 'pinned-Node provisioning missing from validate-focused-packages.sh\n' >&2
  exit 1
fi

# Argument errors exit before any provisioning, so these stay hermetic.
validation_expect_failure \
  "usage:" \
  bash scripts/ensure-pinned-node.sh
validation_expect_failure \
  "usage:" \
  bash scripts/ensure-pinned-node.sh --
validation_expect_failure \
  "usage:" \
  bash scripts/ensure-pinned-node.sh --print-bin extra

# A verified cache entry is used without any network request.
# shellcheck source=config/pins.env
source config/pins.env
validation_pinned_node=$SWALLOWTAIL_NODE_VERSION
validation_pinned_cache=$(mktemp -d "${validation_scratch_base}/validation-pinned-node.XXXXXXXX")
validation_cleanup_paths+=("$validation_pinned_cache")
case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) validation_pinned_platform=darwin-arm64 ;;
  Darwin-x86_64) validation_pinned_platform=darwin-x64 ;;
  Linux-x86_64) validation_pinned_platform=linux-x64 ;;
  Linux-aarch64 | Linux-arm64) validation_pinned_platform=linux-arm64 ;;
esac
mkdir -p "$validation_pinned_cache/node-v${validation_pinned_node}-$validation_pinned_platform/bin"
cat >"$validation_pinned_cache/node-v${validation_pinned_node}-$validation_pinned_platform/bin/node" <<EOF
#!/usr/bin/env bash
printf '%s\n' "v${validation_pinned_node}"
EOF
chmod +x "$validation_pinned_cache/node-v${validation_pinned_node}-$validation_pinned_platform/bin/node"
# A wrong-version host Node forces the cache path even where the host default
# already matches the pin.
mkdir -p "$validation_pinned_cache/wrong-bin"
cat >"$validation_pinned_cache/wrong-bin/node" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' v99.0.0
EOF
chmod +x "$validation_pinned_cache/wrong-bin/node"
# Failing download/verify tools prove the verified cache entry is reused
# with no network request.
mkdir -p "$validation_pinned_cache/no-network"
for validation_stub in curl shasum sha256sum; do
  printf '#!/usr/bin/env bash\nexit 127\n' >"$validation_pinned_cache/no-network/$validation_stub"
done
chmod +x "$validation_pinned_cache/no-network/"*
validation_pinned_bin=$(PATH="$validation_pinned_cache/no-network:$validation_pinned_cache/wrong-bin:$PATH" \
  SWALLOWTAIL_PINNED_NODE_CACHE="$validation_pinned_cache" \
  bash scripts/ensure-pinned-node.sh --print-bin)
[[ "$validation_pinned_bin" == "$validation_pinned_cache/node-v${validation_pinned_node}-$validation_pinned_platform/bin" ]]
validation_pinned_version=$(PATH="$validation_pinned_cache/no-network:$validation_pinned_cache/wrong-bin:$PATH" \
  SWALLOWTAIL_PINNED_NODE_CACHE="$validation_pinned_cache" \
  bash scripts/ensure-pinned-node.sh -- node --version)
[[ "$validation_pinned_version" == "v${validation_pinned_node}" ]]
rm -rf "$validation_pinned_cache"

# Lock handling. A fresh cache with no pinned runtime sends the wrapper down
# the provisioning path; curl and the digest tools fail, so provisioning ends
# in an error after the lock logic has run. The tests below drive that logic.
validation_lock_cache=$(mktemp -d "${validation_scratch_base}/validation-pinned-lock.XXXXXXXX")
validation_cleanup_paths+=("$validation_lock_cache")
validation_lock_dir="$validation_lock_cache/.lock-node-v${validation_pinned_node}-$validation_pinned_platform"
validation_lock_stub="$validation_lock_cache/stubs"
mkdir -p "$validation_lock_stub"
printf '#!/usr/bin/env bash\nprintf "curl-stub\\n" >&2\nexit 22\n' >"$validation_lock_stub/curl"
printf '#!/usr/bin/env bash\nexit 0\n' >"$validation_lock_stub/tar"
# A host Node that is not the pin keeps both runs off the host-runtime shortcut,
# whatever the machine's default Node is.
printf '#!/usr/bin/env bash\nprintf "%%s\\n" v99.0.0\n' >"$validation_lock_stub/node"
chmod +x "$validation_lock_stub/curl" "$validation_lock_stub/tar" "$validation_lock_stub/node"

# A lock whose owner is gone is taken over at once and released afterwards,
# rather than holding the next run for the whole wait.
mkdir "$validation_lock_dir"
bash -c 'exit 0' &
validation_dead_pid=$!
wait "$validation_dead_pid"
printf '%s\n' "$validation_dead_pid" >"$validation_lock_dir/pid"
validation_lock_started=$SECONDS
validation_lock_output=$(PATH="$validation_lock_stub:$PATH" \
  SWALLOWTAIL_PINNED_NODE_CACHE="$validation_lock_cache" \
  bash scripts/ensure-pinned-node.sh -- true 2>&1) && {
  printf 'provisioning with a failing download must not succeed\n' >&2
  exit 1
}
[[ "$validation_lock_output" == *"curl-stub"* ]]
[[ "$validation_lock_output" != *"timed out waiting"* ]]
(( SECONDS - validation_lock_started < 30 ))
[[ ! -e "$validation_lock_dir" ]]

# A waiter never removes a lock it does not hold: while a live owner holds the
# lock, a run that sees the cache fill in leaves that lock alone.
mkdir "$validation_lock_dir"
printf '%s\n' "$$" >"$validation_lock_dir/pid"
validation_lock_runtime="$validation_lock_cache/node-v${validation_pinned_node}-$validation_pinned_platform/bin"
(
  sleep 2
  mkdir -p "$validation_lock_runtime"
  printf '#!/usr/bin/env bash\nprintf "%%s\\n" v%s\n' "$validation_pinned_node" >"$validation_lock_runtime/node"
  chmod +x "$validation_lock_runtime/node"
) &
validation_lock_filler=$!
validation_lock_version=$(PATH="$validation_lock_stub:$PATH" \
  SWALLOWTAIL_PINNED_NODE_CACHE="$validation_lock_cache" \
  bash scripts/ensure-pinned-node.sh -- node --version)
wait "$validation_lock_filler"
[[ "$validation_lock_version" == "v${validation_pinned_node}" ]]
[[ -e "$validation_lock_dir/pid" ]]
rm -rf "$validation_lock_cache"

validation_affected_plan=$(
  bash scripts/verify-affected-packages.sh \
    --plan \
    swallowtail-adapter-pi \
    swallowtail-adapter-acp
)
[[ "$validation_affected_plan" == *"selector=package:verify-affected"* ]]
[[ "$validation_affected_plan" == *"archive_isolation=independent"* ]]
[[ "$validation_affected_plan" == *"compile_target=shared"* ]]

validation_expect_failure \
  "requires one to four package names" \
  bash scripts/validate-focused-packages.sh --plan
validation_expect_failure \
  "contains a duplicate" \
  bash scripts/validate-focused-packages.sh \
    --plan \
    swallowtail-adapter-pi \
    swallowtail-adapter-pi
validation_expect_failure \
  "is not an exact workspace package" \
  bash scripts/verify-affected-packages.sh \
    --plan \
    swallowtail-adapter-not-real
validation_expect_failure \
  "requires one to four package names" \
  bash scripts/verify-affected-packages.sh \
    --plan \
    swallowtail-core \
    swallowtail-runtime \
    swallowtail-testkit \
    swallowtail-host-local \
    swallowtail-adapter-pi

printf '%s\n' "package-0.1.0/src/lib.rs" |
  validation_archive_member_list_is_safe
if printf '%s\n' "package-0.1.0/.env" |
  validation_archive_member_list_is_safe
then
  printf 'unsafe archive member was accepted\n' >&2
  exit 1
fi

validation_audit_tree=$(mktemp -d "${validation_scratch_base}/validation-audit.XXXXXXXX")
validation_cleanup_paths+=("$validation_audit_tree")
validation_audit_repo_root="/nonexistent-repo-root-for-archive-audit"
printf '%s\n' \
  "headless-background-task-waiting-notice-occasionally-skipped" \
  >"$validation_audit_tree/hyphenated-english.txt"
if ! validation_extracted_tree_is_safe \
  "$validation_audit_tree" \
  "$validation_audit_repo_root"
then
  printf 'hyphenated English tripped the secret pattern\n' >&2
  exit 1
fi
printf '%s\n' "/repoxwithmeta1" >"$validation_audit_tree/regex-like-path.txt"
if ! validation_extracted_tree_is_safe \
  "$validation_audit_tree" \
  "/repo.with+meta[1]"
then
  printf 'regex metacharacters in repo root were not escaped\n' >&2
  exit 1
fi
printf '%s\n' "/repo.with+meta[1]/file" >"$validation_audit_tree/literal-meta-path.txt"
if validation_extracted_tree_is_safe \
  "$validation_audit_tree" \
  "/repo.with+meta[1]"
then
  printf 'literal repo root with regex metacharacters was not flagged\n' >&2
  exit 1
fi
rm -f "$validation_audit_tree/literal-meta-path.txt"
printf '%s\n' "sk-abcdefghijklmnopqrstuvwxyz123456" \
  >"$validation_audit_tree/synthetic-key.txt"
if validation_extracted_tree_is_safe \
  "$validation_audit_tree" \
  "$validation_audit_repo_root"
then
  printf 'synthetic sk- key was not flagged\n' >&2
  exit 1
fi
rm -rf "$validation_audit_tree"

validation_rg_fail_bin=$(mktemp -d "${validation_scratch_base}/validation-rg-fail.XXXXXXXX")
validation_cleanup_paths+=("$validation_rg_fail_bin")
cat >"$validation_rg_fail_bin/rg" <<'EOF'
#!/usr/bin/env bash
exit 2
EOF
chmod +x "$validation_rg_fail_bin/rg"
if PATH="$validation_rg_fail_bin:$PATH" \
  validation_archive_member_list_is_safe <<< "package-0.1.0/src/lib.rs" 2>/dev/null
then
  printf 'archive member audit false-passed on rg exit 2\n' >&2
  exit 1
fi
rm -rf "$validation_rg_fail_bin"

validation_real_root=$(mktemp -d "${validation_scratch_base}/validation-real.XXXXXXXX")
validation_alias_root="${validation_real_root}-alias"
validation_cleanup_paths+=("$validation_real_root" "$validation_alias_root")
ln -s "$validation_real_root" "$validation_alias_root"
validation_canonical_real=$(validation_canonical_path "$validation_real_root")
validation_canonical_alias=$(validation_canonical_path "$validation_alias_root")
if [[ "$validation_canonical_real" != "$validation_canonical_alias" ]]; then
  printf 'path alias canonicalization failed: %s != %s\n' \
    "$validation_canonical_real" "$validation_canonical_alias" >&2
  exit 1
fi
rm -f "$validation_alias_root"
rm -rf "$validation_real_root"

validation_host_home=$HOME
if ! bash scripts/run-with-isolated-home.sh --home-var GROK_HOME -- \
  env | rg -q '^GROK_HOME='
then
  printf 'isolated-home wrapper did not export GROK_HOME during probe\n' >&2
  exit 1
fi
if [[ "$HOME" != "$validation_host_home" ]]; then
  printf 'isolated-home wrapper left HOME=%s instead of %s\n' \
    "$HOME" "$validation_host_home" >&2
  exit 1
fi
if env | rg -q '^GROK_HOME='; then
  printf 'isolated-home wrapper left GROK_HOME exported after probe\n' >&2
  exit 1
fi

validation_shim_root=$(mktemp -d "${validation_scratch_base}/validation-shim.XXXXXXXX")
validation_cleanup_paths+=("$validation_shim_root")
validation_mktemp_log="$validation_shim_root/mktemp.log"
{
  printf '#!/usr/bin/env bash\n'
  printf 'validation_real_mktemp=%q\n' "$validation_real_mktemp"
  cat <<'EOF'
printf '%s\n' "$*" >>"${VALIDATION_MKTEMP_LOG:?}"
exec "$validation_real_mktemp" "$@"
EOF
} >"$validation_shim_root/mktemp"
chmod +x "$validation_shim_root/mktemp"
validation_shim_path="$validation_shim_root:$PATH"
if VALIDATION_MKTEMP_LOG="$validation_mktemp_log" PATH="$validation_shim_path" \
  bash scripts/run-with-isolated-home.sh --home-var 2>/dev/null
then
  printf 'isolated-home wrapper accepted a malformed --home-var invocation\n' >&2
  exit 1
fi
if VALIDATION_MKTEMP_LOG="$validation_mktemp_log" PATH="$validation_shim_path" \
  bash scripts/run-with-isolated-home.sh 2>/dev/null
then
  printf 'isolated-home wrapper accepted a missing-command invocation\n' >&2
  exit 1
fi
if [[ -s "$validation_mktemp_log" ]]; then
  printf 'isolated-home wrapper called mktemp before argument validation:\n' >&2
  cat "$validation_mktemp_log" >&2
  exit 1
fi
rm -rf "$validation_shim_root"

# Exercise the affected-package driver through a fake Oxide lease. The mktemp
# shim models BSD's refusal to honor TMPDIR for an unqualified template, while
# keeping that simulated host temp inside this test's own fixture. The driver
# must use its configured validation root even when TMPDIR points elsewhere.
validation_driver_fixture=$(mktemp -d "${validation_scratch_base}/affected-driver-fixture.XXXXXXXX")
validation_cleanup_paths+=("$validation_driver_fixture")
validation_driver_bin="$validation_driver_fixture/bin"
validation_host_temp="$validation_driver_fixture/host temp"
mkdir -p "$validation_driver_bin" "$validation_host_temp"
validation_driver_scratch_base=${SWALLOWTAIL_VALIDATION_SCRATCH_ROOT:-${NUCLEUS_RUN_SCRATCH:-}}
if [[ -z "$validation_driver_scratch_base" ]]; then
  validation_driver_common_dir=$(cd "$validation_repo_root" && git rev-parse --git-common-dir)
  validation_driver_common_dir=$(cd "$validation_repo_root" && cd "$validation_driver_common_dir" && pwd -P)
  validation_driver_projects_root=$(dirname "$(dirname "$validation_driver_common_dir")")
  validation_driver_scratch_base=$validation_driver_projects_root
fi
if [[ ! -d "$validation_driver_scratch_base" || ! -w "$validation_driver_scratch_base" ]]; then
  printf 'validation driver scratch root is not an available writable directory: %s\n' \
    "$validation_driver_scratch_base" >&2
  exit 1
fi
validation_driver_scratch_base=$(cd "$validation_driver_scratch_base" && pwd -P)
validation_test_tmp_root=$(cd "$validation_scratch_base" && pwd -P)
case "$validation_driver_scratch_base/" in
  "$validation_test_tmp_root/" | "$validation_test_tmp_root"/*)
    printf 'validation driver scratch root must be outside TMPDIR: %s\n' \
      "$validation_driver_scratch_base" >&2
    exit 1
    ;;
esac
cat >"$validation_driver_bin/oxide" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
if [[ ${1:-} == metadata ]]; then
  printf '%s\n' '{"packages":[{"name":"swallowtail-adapter-pi","version":"9.9.9"},{"name":"swallowtail-transport-acp-remote","version":"9.9.9"},{"name":"swallowtail-protocol-acp","version":"9.9.9"}]}'
  exit 0
fi
if [[ ${1:-} == exec && ${2:-} == -- ]]; then
  printf 'lease\n' >>"${VALIDATION_DRIVER_LOG:?}/oxide.log"
  shift 2
  exec "$@"
fi
printf 'unexpected fake oxide arguments: %s\n' "$*" >&2
exit 90
EOF
cat >"$validation_driver_bin/cargo" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
case ${1:-} in
  package)
    target=
    package=
    while (($#)); do
      case $1 in
        --target-dir) target=$2; shift 2 ;;
        --package) package=$2; shift 2 ;;
        *) shift ;;
      esac
    done
    stage="$target/fixture-stage/$package-9.9.9"
    mkdir -p "$stage"
    printf '[package]\nname = "%s"\nversion = "9.9.9"\n' "$package" >"$stage/Cargo.toml"
    mkdir -p "$target/package"
    tar -czf "$target/package/$package-9.9.9.crate" -C "$target/fixture-stage" "$package-9.9.9"
    ;;
  generate-lockfile) ;;
  check)
    printf '%s\n' "$*" >>"${VALIDATION_DRIVER_LOG:?}/cargo-check.log"
    [[ ${VALIDATION_DRIVER_FAIL_CHECK:-0} != 1 ]] || exit 42
    ;;
  *) printf 'unexpected fake cargo arguments: %s\n' "$*" >&2; exit 91 ;;
esac
EOF
{
  printf '#!/usr/bin/env bash\n'
  printf 'validation_real_mktemp=%q\n' "$validation_real_mktemp"
  cat <<'EOF'
set -euo pipefail
validation_mktemp_has_template=false
for validation_mktemp_arg in "$@"; do
  if [[ "$validation_mktemp_arg" != -* ]]; then
    validation_mktemp_has_template=true
    break
  fi
done
if [[ "$validation_mktemp_has_template" == false ]]; then
  # Simulate BSD mktemp's system-temp default without touching host temp.
  printf 'options-only: %s\n' "$*" >>"${VALIDATION_DRIVER_LOG:?}/mktemp.log"
  exec "$validation_real_mktemp" "$@" "${VALIDATION_HOST_TEMP:?}/bsd-default.XXXXXXXX"
fi
printf '%s\n' "$*" >>"${VALIDATION_DRIVER_LOG:?}/mktemp.log"
exec "$validation_real_mktemp" "$@"
EOF
} >"$validation_driver_bin/mktemp"
{
  printf '#!/usr/bin/env bash\n'
  printf 'validation_real_tar=%q\n' "$validation_real_tar"
  cat <<'EOF'
set -euo pipefail
validation_tar_args=("$@")
if [[ ${validation_tar_args[0]:-} == *x* ]]; then
  for ((validation_tar_index = 0; validation_tar_index < ${#validation_tar_args[@]}; validation_tar_index++)); do
    if [[ ${validation_tar_args[$validation_tar_index]} == -C ]]; then
      printf '%s\n' "${validation_tar_args[$((validation_tar_index + 1))]}" >>"${VALIDATION_DRIVER_LOG:?}/extract.log"
      break
    fi
  done
fi
exec "$validation_real_tar" "$@"
EOF
} >"$validation_driver_bin/tar"
chmod +x "$validation_driver_bin/oxide" "$validation_driver_bin/cargo" \
  "$validation_driver_bin/mktemp" "$validation_driver_bin/tar"

# An invalid configured scratch root must fail closed even when TMPDIR, TMP and
# TEMP point at usable locations. The fake BSD mktemp would keep any accidental
# fallback confined to validation_host_temp, where this check also proves none
# was allocated.
validation_invalid_log="$validation_driver_fixture/log-invalid-root"
mkdir -p "$validation_invalid_log"
validation_invalid_root="$validation_driver_fixture/missing scratch root"
if env GITHUB_ACTIONS=false EFFIGY_OXIDE_ESCAPE=oxide \
  VALIDATION_DRIVER_FAIL_CHECK=0 \
  VALIDATION_DRIVER_LOG="$validation_invalid_log" \
  VALIDATION_HOST_TEMP="$validation_host_temp" \
  SWALLOWTAIL_VALIDATION_SCRATCH_ROOT="$validation_invalid_root" \
  TMPDIR="$validation_host_temp" TMP="$validation_driver_fixture" \
  TEMP="$validation_driver_fixture" PATH="$validation_driver_bin:$PATH" \
  bash scripts/verify-affected-packages.sh swallowtail-adapter-pi \
    >"$validation_invalid_log/stdout" 2>"$validation_invalid_log/stderr"
then
  printf 'affected-package driver accepted a missing configured scratch root\n' >&2
  exit 1
fi
if ! rg -q 'scratch root is not an available writable directory' \
  "$validation_invalid_log/stderr"; then
  printf 'affected-package driver did not explain the invalid scratch root\n' >&2
  cat "$validation_invalid_log/stderr" >&2
  exit 1
fi
[[ $(wc -l <"$validation_invalid_log/oxide.log" | tr -d ' ') == 1 ]]
[[ ! -e "$validation_invalid_log/mktemp.log" ]]
[[ ! -e "$validation_invalid_log/extract.log" ]]
if find "$validation_host_temp" -mindepth 1 -print -quit | rg -q .; then
  printf 'invalid scratch root fell back to the simulated host temp\n' >&2
  exit 1
fi

# A missing Nucleus root also fails closed, with no fallback to test temp.
validation_nucleus_log="$validation_driver_fixture/log-invalid-nucleus"
mkdir -p "$validation_nucleus_log"
if env -u SWALLOWTAIL_VALIDATION_SCRATCH_ROOT GITHUB_ACTIONS=false EFFIGY_OXIDE_ESCAPE=oxide \
  VALIDATION_DRIVER_LOG="$validation_nucleus_log" VALIDATION_HOST_TEMP="$validation_host_temp" \
  NUCLEUS_RUN_SCRATCH="$validation_invalid_root" TMPDIR="$validation_host_temp" \
  PATH="$validation_driver_bin:$PATH" bash scripts/verify-affected-packages.sh swallowtail-adapter-pi \
  >"$validation_nucleus_log/stdout" 2>"$validation_nucleus_log/stderr"; then
  printf 'affected-package driver accepted a missing Nucleus root\n' >&2
  exit 1
fi
rg -q 'scratch root is not an available writable directory' "$validation_nucleus_log/stderr"
[[ ! -e "$validation_nucleus_log/mktemp.log" ]]

for validation_driver_outcome in success failure acp-remote nucleus; do
  validation_driver_root=$(mktemp -d \
    "$validation_driver_scratch_base/affected-driver-$validation_driver_outcome.XXXXXXXX")
  validation_cleanup_paths+=("$validation_driver_root")
  printf 'parent sentinel\n' >"$validation_driver_root/PARENT-SENTINEL"
  printf 'sibling sentinel\n' >"$validation_driver_root/SIBLING-SENTINEL"
  validation_driver_log="$validation_driver_fixture/log-$validation_driver_outcome"
  mkdir -p "$validation_driver_log"
  if [[ $validation_driver_outcome == failure ]]; then
    validation_driver_failure_env=(VALIDATION_DRIVER_FAIL_CHECK=1)
  else
    validation_driver_failure_env=(VALIDATION_DRIVER_FAIL_CHECK=0)
  fi
  if [[ $validation_driver_outcome == acp-remote ]]; then
    validation_driver_package=swallowtail-transport-acp-remote
  else
    validation_driver_package=swallowtail-adapter-pi
  fi
  validation_root_env=(SWALLOWTAIL_VALIDATION_SCRATCH_ROOT="$validation_driver_root/" NUCLEUS_RUN_SCRATCH="$validation_invalid_root")
  if [[ $validation_driver_outcome == nucleus ]]; then
    validation_root_env=(-u SWALLOWTAIL_VALIDATION_SCRATCH_ROOT NUCLEUS_RUN_SCRATCH="$validation_driver_root/")
  fi
  if env "${validation_root_env[@]}" GITHUB_ACTIONS=false EFFIGY_OXIDE_ESCAPE=oxide \
    "${validation_driver_failure_env[@]}" \
    VALIDATION_DRIVER_LOG="$validation_driver_log" \
    VALIDATION_HOST_TEMP="$validation_host_temp" \
    TMPDIR="$validation_host_temp" TMP="$validation_host_temp" \
    TEMP="$validation_host_temp" PATH="$validation_driver_bin:$PATH" \
    bash scripts/verify-affected-packages.sh "$validation_driver_package" \
      >"$validation_driver_log/stdout" 2>"$validation_driver_log/stderr"
  then
    [[ $validation_driver_outcome != failure ]] || {
      printf 'affected-package driver unexpectedly passed its failure fixture\n' >&2
      exit 1
    }
  else
    [[ $validation_driver_outcome == failure ]] || {
      cat "$validation_driver_log/stderr" >&2
      exit 1
    }
  fi
  [[ $(wc -l <"$validation_driver_log/oxide.log" | tr -d ' ') == 1 ]]
  [[ -s "$validation_driver_log/extract.log" ]]
  validation_extract_root=$(cat "$validation_driver_log/extract.log")
  [[ "$validation_extract_root" == "$validation_driver_root"/swallowtail-affected.*/extracted ]]
  [[ ! -e "${validation_extract_root%/extracted}" ]]
  [[ ! -e "$validation_driver_root/$(basename "${validation_extract_root%/extracted}")" ]]
  [[ -f "$validation_driver_root/PARENT-SENTINEL" ]]
  [[ -f "$validation_driver_root/SIBLING-SENTINEL" ]]
  if find "$validation_host_temp" -mindepth 1 -print -quit | rg -q .; then
    printf 'affected-package driver allocated build scratch under TMPDIR\n' >&2
    exit 1
  fi
  if rg -q '^options-only:' "$validation_driver_log/mktemp.log"; then
    printf 'affected-package driver used BSD options-only mktemp\n' >&2
    exit 1
  fi
  if ! rg -q 'swallowtail-affected\.XXXXXXXX' "$validation_driver_log/mktemp.log"; then
    printf 'affected-package driver did not pass an explicit scratch template\n' >&2
    exit 1
  fi
done
# Model a checkout whose sibling-checkout root is inside this fixture.
mkdir -p "$validation_driver_fixture/default/projects/repo.git" "$validation_driver_fixture/default-log"
validation_real_git=$(command -v git)
{
  printf '#!/usr/bin/env bash\n'
  printf 'validation_real_git=%q\n' "$validation_real_git"
  cat <<'EOF'
if [[ ${1:-} == rev-parse && ${2:-} == --git-common-dir ]]; then
  printf '%s\n' "${VALIDATION_FAKE_COMMON:?}"
else
  exec "$validation_real_git" "$@"
fi
EOF
} >"$validation_driver_bin/git"
chmod +x "$validation_driver_bin/git"
env -u SWALLOWTAIL_VALIDATION_SCRATCH_ROOT -u NUCLEUS_RUN_SCRATCH \
  GITHUB_ACTIONS=false EFFIGY_OXIDE_ESCAPE=oxide \
  VALIDATION_FAKE_COMMON="$validation_driver_fixture/default/projects/repo.git" \
  VALIDATION_DRIVER_LOG="$validation_driver_fixture/default-log" VALIDATION_HOST_TEMP="$validation_host_temp" \
  TMPDIR="$validation_host_temp" PATH="$validation_driver_bin:$PATH" \
  bash scripts/verify-affected-packages.sh swallowtail-adapter-pi
validation_default_extract=$(cat "$validation_driver_fixture/default-log/extract.log")
[[ "$validation_default_extract" == "$validation_driver_fixture/default"/swallowtail-affected.*/extracted ]]
[[ ! -e "${validation_default_extract%/extracted}" ]]
rm -rf "$validation_driver_fixture"

# Host-path debt is exempt by exact line, never by file. A listed line passes;
# the same file with a new or altered host path fails, as does any host path in
# an unlisted file.
validation_debt_root=$(mktemp -d "${validation_scratch_base}/validation-debt.XXXXXXXX")
validation_cleanup_paths+=("$validation_debt_root")
validation_debt_file=scripts/validation/host-path-debt.tsv
validation_debt_path=swallowtail-adapter-codex/src/discovery/outcome.rs
validation_debt_line=$(grep -F -- "$validation_debt_path"$'\t' "$validation_debt_file" | head -1 | cut -f2-)
if [[ -z $validation_debt_line ]]; then
  printf 'host-path debt file lacks a row for %s\n' "$validation_debt_path" >&2
  exit 1
fi
validation_debt_write() {
  local validation_tree=$1
  local validation_relative=$2
  local validation_text=$3
  mkdir -p "$validation_tree/$(dirname "$validation_relative")"
  printf '%s\n' "$validation_text" >>"$validation_tree/$validation_relative"
}
validation_debt_tree=$validation_debt_root/listed
validation_debt_write "$validation_debt_tree" "$validation_debt_path" "$validation_debt_line"
if ! validation_extracted_tree_is_safe "$validation_debt_tree" /nonexistent-repo-root-for-archive-audit; then
  printf 'listed host-path debt row was rejected\n' >&2
  exit 1
fi
validation_debt_tree=$validation_debt_root/listed-extended
validation_debt_write "$validation_debt_tree" "$validation_debt_path" "$validation_debt_line"
validation_debt_write "$validation_debt_tree" "$validation_debt_path" "  wrapper at /Users/private/bin/newtool"
if validation_extracted_tree_is_safe "$validation_debt_tree" /nonexistent-repo-root-for-archive-audit >/dev/null 2>&1; then
  printf 'new host path in a listed debt file was accepted\n' >&2
  exit 1
fi
validation_debt_tree=$validation_debt_root/listed-altered
validation_debt_write "$validation_debt_tree" "$validation_debt_path" "$validation_debt_line /Users/private/extra"
if validation_extracted_tree_is_safe "$validation_debt_tree" /nonexistent-repo-root-for-archive-audit >/dev/null 2>&1; then
  printf 'altered host-path debt line was accepted\n' >&2
  exit 1
fi
validation_debt_tree=$validation_debt_root/unlisted
validation_debt_write "$validation_debt_tree" private/file "path /home/runner/private/file"
if validation_extracted_tree_is_safe "$validation_debt_tree" /nonexistent-repo-root-for-archive-audit >/dev/null 2>&1; then
  printf 'host path in an unlisted file was accepted\n' >&2
  exit 1
fi
rm -rf "$validation_debt_root"

# Nextest profile.ci / profile.ci-process complement sync and archive package
# ownership against the shared hosted process action.
validation_nextest_sync_check() {
  local validation_nextest_toml=$1
  local validation_process_action=$2
  local validation_metadata_json=$3
  python3 - "$validation_nextest_toml" "$validation_process_action" "$validation_metadata_json" <<'PY'
import json
import re
import shlex
import sys
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError:
    tomllib = None

nextest_path = Path(sys.argv[1])
action_path = Path(sys.argv[2])
metadata = json.loads(Path(sys.argv[3]).read_text(encoding="utf-8"))


def fail(message: str) -> None:
    print(f"nextest sync check failed: {message}", file=sys.stderr)
    raise SystemExit(1)


def parse_nextest_filters(path: Path) -> dict[str, str]:
    text = path.read_text(encoding="utf-8")
    if tomllib is not None:
        data = tomllib.loads(text)
        profiles = data.get("profile", {})
        return {
            name: prof["default-filter"]
            for name, prof in profiles.items()
            if isinstance(prof, dict) and isinstance(prof.get("default-filter"), str)
        }
    filters: dict[str, str] = {}
    current_profile: str | None = None
    for raw_line in text.splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        section = re.match(r"^\[profile\.([A-Za-z0-9_-]+)\]$", line)
        if section:
            current_profile = section.group(1)
            continue
        if line.startswith("["):
            current_profile = None
            continue
        if current_profile is not None:
            m = re.match(r'^default-filter\s*=\s*"([^"]*)"$', line)
            if m:
                filters[current_profile] = m.group(1)
    return filters


filters = parse_nextest_filters(nextest_path)
if "ci" not in filters or "ci-process" not in filters:
    fail("missing default-filter on profile.ci or profile.ci-process")

ci_filter = filters["ci"]
ci_process_filter = filters["ci-process"]

ci_match = re.fullmatch(
    r"not \((binary\([A-Za-z0-9_]+\)(?: \| binary\([A-Za-z0-9_]+\))*)\)",
    ci_filter,
)
if ci_match is None:
    fail(f"profile.ci default-filter is not an exact negated binary list: {ci_filter!r}")

ci_process_match = re.fullmatch(
    r"(binary\([A-Za-z0-9_]+\)(?: \| binary\([A-Za-z0-9_]+\))*)",
    ci_process_filter,
)
if ci_process_match is None:
    fail(f"profile.ci-process default-filter is not a binary disjunction: {ci_process_filter!r}")

ci_bins = re.findall(r"binary\(([A-Za-z0-9_]+)\)", ci_match.group(1))
ci_process_bins = re.findall(r"binary\(([A-Za-z0-9_]+)\)", ci_process_match.group(1))

if len(ci_bins) != len(set(ci_bins)):
    fail(f"profile.ci lists duplicate binaries: {ci_bins}")
if len(ci_process_bins) != len(set(ci_process_bins)):
    fail(f"profile.ci-process lists duplicate binaries: {ci_process_bins}")
if set(ci_bins) != set(ci_process_bins):
    fail(
        f"profile.ci and profile.ci-process binary sets differ: "
        f"ci_only={sorted(set(ci_bins) - set(ci_process_bins))}, "
        f"ci_process_only={sorted(set(ci_process_bins) - set(ci_bins))}"
    )

action_text = action_path.read_text(encoding="utf-8")
archive_match = re.search(
    r"cargo nextest archive\b((?:[^\n]*\\\n)*[^\n]*)",
    action_text,
)
if archive_match is None:
    fail("missing cargo nextest archive invocation in process action")

archive_cmd = archive_match.group(0).replace("\\\n", " ")
tokens = shlex.split(archive_cmd)
archive_packages: list[str] = []
idx = 0
while idx < len(tokens):
    if tokens[idx] in ("-p", "--package"):
        if idx + 1 >= len(tokens):
            fail("trailing -p/--package in cargo nextest archive")
        archive_packages.append(tokens[idx + 1])
        idx += 2
    else:
        idx += 1

if not archive_packages:
    fail("process action archive step lists no -p packages")
if len(archive_packages) != len(set(archive_packages)):
    fail(f"process action archive step lists duplicate -p packages: {archive_packages}")
archive_pkg_set = set(archive_packages)

test_owners: dict[str, set[str]] = {}
workspace_packages: set[str] = set()
for pkg in metadata.get("packages", []):
    pkg_name = pkg["name"]
    workspace_packages.add(pkg_name)
    for target in pkg.get("targets", []):
        if "test" in target.get("kind", []):
            test_owners.setdefault(target["name"], set()).add(pkg_name)

unknown_archive_pkgs = sorted(archive_pkg_set - workspace_packages)
if unknown_archive_pkgs:
    fail(f"process action lists unknown workspace packages: {unknown_archive_pkgs}")

owned_by_ci_process: set[str] = set()
for binary in ci_process_bins:
    owners = test_owners.get(binary)
    if not owners:
        fail(f"ci-process binary {binary!r} is not a workspace test target")
    missing_pkgs = sorted(owners - archive_pkg_set)
    if missing_pkgs:
        fail(
            f"ci-process binary {binary!r} belongs to package(s) {missing_pkgs} "
            f"omitted from process action archive (-p {sorted(archive_pkg_set)})"
        )
    owned_by_ci_process |= owners

unused_archive_pkgs = sorted(archive_pkg_set - owned_by_ci_process)
if unused_archive_pkgs:
    fail(
        f"process action archive lists package(s) with no ci-process binary: "
        f"{unused_archive_pkgs}"
    )
PY
}

validation_nextest_meta="$validation_scratch_base/validation-nextest-meta.$$.json"
validation_cleanup_paths+=("$validation_nextest_meta")
bash scripts/oxide-rust.sh metadata --no-deps --format-version 1 > "$validation_nextest_meta"
validation_nextest_sync_check \
  "$validation_repo_root/.config/nextest.toml" \
  "$validation_repo_root/.github/actions/process-nextest/action.yml" \
  "$validation_nextest_meta"
rm -f "$validation_nextest_meta"

validation_nextest_fixture=$(mktemp -d "${validation_scratch_base}/validation-nextest-sync.XXXXXXXX")
validation_cleanup_paths+=("$validation_nextest_fixture")
cat >"$validation_nextest_fixture/metadata.json" <<'EOF'
{
  "packages": [
    {"name": "pkg-a", "targets": [{"name": "bin_one", "kind": ["test"]}]},
    {"name": "pkg-b", "targets": [{"name": "bin_two", "kind": ["test"]}]}
  ]
}
EOF
cat >"$validation_nextest_fixture/nextest.toml" <<'EOF'
[profile.ci]
default-filter = "not (binary(bin_one) | binary(bin_two))"

[profile.ci-process]
default-filter = "binary(bin_one) | binary(bin_two)"
EOF
printf '%s\n' \
  'runs:' \
  '  using: composite' \
  '  steps:' \
  '    - run: |' \
  "        cargo nextest archive \\" \
  "          -p pkg-a \\" \
  "          -p pkg-b \\" \
  '          --all-features' >"$validation_nextest_fixture/action.yml"
validation_nextest_sync_check \
  "$validation_nextest_fixture/nextest.toml" \
  "$validation_nextest_fixture/action.yml" \
  "$validation_nextest_fixture/metadata.json"

cat >"$validation_nextest_fixture/nextest-mismatch.toml" <<'EOF'
[profile.ci]
default-filter = "not (binary(bin_one))"

[profile.ci-process]
default-filter = "binary(bin_one) | binary(bin_two)"
EOF
validation_expect_failure \
  "binary sets differ" \
  validation_nextest_sync_check \
    "$validation_nextest_fixture/nextest-mismatch.toml" \
    "$validation_nextest_fixture/action.yml" \
    "$validation_nextest_fixture/metadata.json"

cat >"$validation_nextest_fixture/nextest-non-complement.toml" <<'EOF'
[profile.ci]
default-filter = "binary(bin_one) | binary(bin_two)"

[profile.ci-process]
default-filter = "binary(bin_one) | binary(bin_two)"
EOF
validation_expect_failure \
  "not an exact negated binary list" \
  validation_nextest_sync_check \
    "$validation_nextest_fixture/nextest-non-complement.toml" \
    "$validation_nextest_fixture/action.yml" \
    "$validation_nextest_fixture/metadata.json"

printf '%s\n' \
  'runs:' \
  '  using: composite' \
  '  steps:' \
  '    - run: |' \
  "        cargo nextest archive \\" \
  "          -p pkg-a \\" \
  '          --all-features' >"$validation_nextest_fixture/action-missing-pkg.yml"
validation_expect_failure \
  "omitted from process action archive" \
  validation_nextest_sync_check \
    "$validation_nextest_fixture/nextest.toml" \
    "$validation_nextest_fixture/action-missing-pkg.yml" \
    "$validation_nextest_fixture/metadata.json"
rm -rf "$validation_nextest_fixture"

# Consumer-proof selection is exact: an unknown name fails instead of
# silently proving the known subset. The gate runs before any checkout
# access, so these fixtures point the proof at an empty projects root.
validation_consumer_projects=$(mktemp -d "${validation_scratch_base}/validation-consumer-projects.XXXXXXXX")
validation_cleanup_paths+=("$validation_consumer_projects")
validation_known_consumer=$(jq -r '.consumers[0].id' config/consumer-proof.json)
validation_expect_failure \
  "unknown consumer: no-such-consumer" \
  env GITHUB_ACTIONS=false SWALLOWTAIL_OXIDE_EXEC_CHILD=1 \
    SWALLOWTAIL_CONSUMER_PROJECTS_ROOT="$validation_consumer_projects" \
    bash scripts/verify-consumers.sh no-such-consumer
validation_expect_failure \
  "unknown consumer: no-such-consumer" \
  env GITHUB_ACTIONS=false SWALLOWTAIL_OXIDE_EXEC_CHILD=1 \
    SWALLOWTAIL_CONSUMER_PROJECTS_ROOT="$validation_consumer_projects" \
    bash scripts/verify-consumers.sh "$validation_known_consumer" no-such-consumer

# The lock assertion proves resolved identity by name, source and version:
# a registry fallback at the same version fails even though the original
# git prefix is gone, as does a version drift with no source at all. A
# patched name cargo dropped (stale lock entry, as bovine-desktop carries
# for swallowtail-acp-client) carries no resolved identity, so it passes.
validation_consumer_fixture=$(mktemp -d "${validation_scratch_base}/validation-consumer-lock.XXXXXXXX")
validation_cleanup_paths+=("$validation_consumer_fixture")
validation_tree_core=$(consumer_proof_crate_version "$validation_repo_root" swallowtail-core)
cat >"$validation_consumer_fixture/pass.lock" <<EOF
[[package]]
name = "swallowtail-consumer-proof-fixture"
version = "0.0.0"

[[package]]
name = "swallowtail-core"
version = "$validation_tree_core"
EOF
cat >"$validation_consumer_fixture/registry.lock" <<EOF
[[package]]
name = "swallowtail-core"
version = "$validation_tree_core"
source = "registry+https://github.com/rust-lang/crates.io-index"
EOF
cat >"$validation_consumer_fixture/other-git.lock" <<EOF
[[package]]
name = "swallowtail-core"
version = "$validation_tree_core"
source = "git+https://example.com/other/swallowtail#abc123"
EOF
cat >"$validation_consumer_fixture/version.lock" <<EOF
[[package]]
name = "swallowtail-core"
version = "0.0.0"
EOF
cat >"$validation_consumer_fixture/unprovable.lock" <<EOF
[[package]]
name = "swallowtail-foreign"
version = "1.2.3"
EOF
cat >"$validation_consumer_fixture/foreign-registry.lock" <<EOF
[[package]]
name = "swallowtail-foreign"
version = "1.2.3"
source = "registry+https://github.com/rust-lang/crates.io-index"
EOF
consumer_proof_assert_local_identities \
  "$validation_repo_root" "$validation_consumer_fixture/pass.lock" \
  'swallowtail-core' || {
  printf 'resolved-identity proof rejected a local lock\n' >&2
  exit 1
}
validation_expect_failure \
  "resolves from registry+https://github.com/rust-lang/crates.io-index, not this tree" \
  consumer_proof_assert_local_identities \
    "$validation_repo_root" "$validation_consumer_fixture/registry.lock" \
    'swallowtail-core'
validation_expect_failure \
  "resolves from git+https://example.com/other/swallowtail" \
  consumer_proof_assert_local_identities \
    "$validation_repo_root" "$validation_consumer_fixture/other-git.lock" \
    'swallowtail-core'
validation_expect_failure \
  "resolves as 0.0.0, not this tree's $validation_tree_core" \
  consumer_proof_assert_local_identities \
    "$validation_repo_root" "$validation_consumer_fixture/version.lock" \
    'swallowtail-core'
# A stale entry dropped by the resolver proves nothing and fails nothing.
consumer_proof_assert_local_identities \
  "$validation_repo_root" "$validation_consumer_fixture/pass.lock" \
  'swallowtail-core
swallowtail-acp-client' || {
  printf 'resolved-identity proof rejected a dropped stale entry\n' >&2
  exit 1
}
validation_expect_failure \
  "swallowtail-foreign is in the consumer lock but not in this tree; cannot prove its identity" \
  consumer_proof_assert_local_identities \
    "$validation_repo_root" "$validation_consumer_fixture/unprovable.lock" \
    'swallowtail-foreign'
validation_expect_failure \
  "resolves from registry+https://github.com/rust-lang/crates.io-index, not this tree" \
  consumer_proof_assert_local_identities \
    "$validation_repo_root" "$validation_consumer_fixture/foreign-registry.lock" \
    'swallowtail-foreign'
rm -rf "$validation_consumer_fixture"

printf 'validation selector argument and archive-scope tests passed\n'
printf 'consumer-proof selection and resolved-identity fixtures passed\n'

# Fail-closed stress summary proof. The Nextest child exits 0 even when
# stress iterations fail, so the wrapper must fail on anything but an exact
# all-passed summary. These fixtures stay hermetic through --check: no Oxide
# lease, no build, no network.
if ! bash scripts/run-stress.sh --check scripts/tests/fixtures/stress-pass.txt 10 \
  | grep -q '10/10 stress run iterations: 10 passed'; then
  printf 'stress wrapper rejected the all-pass fixture\n' >&2
  exit 1
fi
validation_expect_failure \
  "stress run failed" \
  bash scripts/run-stress.sh --check scripts/tests/fixtures/stress-fail.txt 10
# Trailing failure text must not satisfy the proof through a matching
# substring: the whole summary line has to be the all-passed form.
validation_expect_failure \
  "stress run failed" \
  bash scripts/run-stress.sh --check scripts/tests/fixtures/stress-trailing.txt 10
# Leading text that is not the Nextest `Summary [...]` prefix must not
# satisfy the proof through a matching substring either.
validation_expect_failure \
  "stress run failed" \
  bash scripts/run-stress.sh --check scripts/tests/fixtures/stress-leading.txt 10
validation_expect_failure \
  "stress summary missing or unparseable" \
  bash scripts/run-stress.sh --check scripts/tests/fixtures/stress-missing.txt 10
validation_expect_failure \
  "stress run failed" \
  bash scripts/run-stress.sh --check scripts/tests/fixtures/stress-pass.txt 5
validation_expect_failure \
  "usage:" \
  bash scripts/run-stress.sh
validation_expect_failure \
  "usage:" \
  bash scripts/run-stress.sh --check
validation_expect_failure \
  "needs a positive integer count" \
  bash scripts/run-stress.sh --check scripts/tests/fixtures/stress-pass.txt 0
validation_expect_failure \
  "needs a positive integer count" \
  bash scripts/run-stress.sh swallowtail-core 'test(foo)' 0
if ! rg -q '^\[tasks\."test:stress"\]' effigy.toml; then
  printf 'test:stress selector is missing from effigy.toml\n' >&2
  exit 1
fi
if ! rg -q 'run = "bash scripts/run-stress.sh \{args\}"' effigy.toml; then
  printf 'test:stress selector does not route through run-stress.sh\n' >&2
  exit 1
fi
printf 'stress summary fixtures passed\n'

python3 -B scripts/tests/nextest-filters.py
