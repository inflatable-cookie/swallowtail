#!/usr/bin/env bash
# Hermetic proof that scripts/verify-source-consumer.sh keeps every Cargo
# subprocess inside a run-owned, disposable Cargo home.
#
# The script under test is copied into a throwaway Git repository and run with
# its Oxide re-exec guard already set (the lease is covered by
# validate:oxide-routing). A fake `cargo` on PATH records the environment it was
# started with and, like Cargo fetching a `file://` Git source, writes a cache
# entry into the Cargo home it was given. The parent environment points at a
# synthetic sentinel home; after each run that home must be byte-identical, the
# private home must be gone, and nothing may be left in the run's temp root.
set -euo pipefail

isolation_repo_root=$(cd "$(dirname "$0")/../.." && pwd)
# shellcheck source=config/pins.env
source "$isolation_repo_root/config/pins.env"

isolation_tmp_base=${NUCLEUS_TEST_TMPDIR:-${TMPDIR:-/tmp}}
isolation_tmp_base=${isolation_tmp_base%/}
isolation_root=$(mktemp -d "$isolation_tmp_base/source-consumer-isolation.XXXXXXXX")
trap 'rm -rf "$isolation_root"' EXIT

isolation_fail() {
  printf 'source consumer isolation: %s\n' "$1" >&2
  exit 1
}

# The fake cargo. One record per call:
#   subcommand, CARGO_HOME, CARGO_TARGET_DIR, CARGO_BUILD_BUILD_DIR,
#   RUSTUP_TOOLCHAIN, RUSTUP_HOME, entries already in the Cargo home, argv.
# A "wrote" record names the cache entry it left behind. FAKE_CARGO_FAIL names
# the subcommand that fails; FAKE_CARGO_LEAK makes metadata report a path
# source, which the script's jq assertion must reject.
isolation_fake_bin="$isolation_root/bin"
mkdir -p "$isolation_fake_bin"
cat > "$isolation_fake_bin/cargo" <<'FAKE'
#!/usr/bin/env bash
set -euo pipefail
subcommand=$1
home=${CARGO_HOME:-$HOME/.cargo}
entries=0
if [[ -d $home ]]; then
  entries=$(find "$home" -mindepth 1 | wc -l | tr -d ' ')
fi
printf 'call\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' \
  "$subcommand" \
  "${CARGO_HOME-<unset>}" \
  "${CARGO_TARGET_DIR-<unset>}" \
  "${CARGO_BUILD_BUILD_DIR-<unset>}" \
  "${RUSTUP_TOOLCHAIN-<unset>}" \
  "${RUSTUP_HOME-<unset>}" \
  "$entries" \
  "$*" >> "$FAKE_CARGO_LOG"

manifest=
previous=
for argument in "$@"; do
  if [[ $previous == --manifest-path ]]; then
    manifest=$argument
  fi
  previous=$argument
done

if [[ ${FAKE_CARGO_FAIL:-} == "$subcommand" ]]; then
  # Fail after populating the cache, the way a half-finished fetch would.
  mkdir -p "$home/git/db"
  : > "$home/git/db/failed-$subcommand"
  printf 'wrote\t%s\n' "$home/git/db/failed-$subcommand" >> "$FAKE_CARGO_LOG"
  exit 101
fi

case $subcommand in
  generate-lockfile)
    mkdir -p "$home/git/db" "$home/registry/index"
    : > "$home/git/db/swallowtail-fetch"
    : > "$home/registry/index/futures-util"
    printf 'wrote\t%s\n' "$home/git/db/swallowtail-fetch" >> "$FAKE_CARGO_LOG"
    : > "$(dirname "$manifest")/Cargo.lock"
    ;;
  check)
    test -f "$(dirname "$manifest")/Cargo.lock"
    test -f "$(dirname "$manifest")/src/main.rs"
    ;;
  metadata)
    url=$(sed -n 's/^swallowtail-core = { git = "\([^"]*\)".*/\1/p' "$manifest")
    rev=$(sed -n 's/^swallowtail-core = .*rev = "\([^"]*\)".*/\1/p' "$manifest")
    source="git+$url?rev=$rev#$rev"
    if [[ -n ${FAKE_CARGO_LEAK:-} ]]; then
      leak=null
    else
      leak="\"$source\""
    fi
    cat <<JSON
{"packages":[
  {"name":"swallowtail-core","source":"$source"},
  {"name":"swallowtail-runtime","source":"$source"},
  {"name":"swallowtail-host-local","source":"$source"},
  {"name":"swallowtail-adapter-codex","source":$leak},
  {"name":"swallowtail-source-consumer","source":null},
  {"name":"futures-util","source":"registry+https://github.com/rust-lang/crates.io-index"}
]}
JSON
    ;;
  *)
    printf 'unexpected cargo subcommand: %s\n' "$subcommand" >&2
    exit 64
    ;;
esac
FAKE
chmod +x "$isolation_fake_bin/cargo"

isolation_git() {
  GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git \
    -c user.name=Fixture -c user.email=fixture@invalid \
    -c commit.gpgsign=false -c init.defaultBranch=main "$@"
}

# A fixture repository holding the real script, the real pins and a stand-in
# quickstart example. mode is `clean` (committed) or `snapshot` (an untracked
# file makes the worktree dirty).
isolation_repo() {
  local repo=$1 mode=$2
  mkdir -p "$repo/scripts" "$repo/config" \
    "$repo/crates/swallowtail-adapter-codex/examples"
  cp "$isolation_repo_root/scripts/verify-source-consumer.sh" "$repo/scripts/"
  cp "$isolation_repo_root/config/pins.env" "$repo/config/"
  printf 'fn main() {}\n' \
    > "$repo/crates/swallowtail-adapter-codex/examples/quickstart.rs"
  isolation_git -C "$repo" init -q
  isolation_git -C "$repo" add -A
  isolation_git -C "$repo" commit -q -m 'Fixture'
  if [[ $mode == snapshot ]]; then
    printf 'uncommitted\n' > "$repo/pending.txt"
  fi
}

isolation_fingerprint() {
  (
    cd "$1"
    find . -print | LC_ALL=C sort
    find . -type f -exec cksum {} + | LC_ALL=C sort
  )
}

isolation_cases=0

# isolation_case <mode> <parent> <failure>
#   mode:    clean | snapshot
#   parent:  explicit (parent CARGO_HOME set) | default (only HOME is set)
#   failure: none | generate-lockfile | check | metadata | leak
isolation_case() {
  local mode=$1 parent=$2 failure=$3
  local case_root="$isolation_root/case-$isolation_cases"
  isolation_cases=$((isolation_cases + 1))
  local label="$mode/$parent/$failure"

  local repo="$case_root/repo" run_tmp="$case_root/tmp"
  local sentinel_home="$case_root/home" log="$case_root/cargo.log"
  local output="$case_root/output"
  mkdir -p "$run_tmp" "$sentinel_home/.cargo"
  isolation_repo "$repo" "$mode"

  # Sentinel parent home: a config and credentials that must stay unread and
  # uncopied, plus a cache a shared home would have collected.
  printf 'sentinel config\n' > "$sentinel_home/.cargo/config.toml"
  printf 'sentinel token\n' > "$sentinel_home/.cargo/credentials.toml"
  mkdir -p "$sentinel_home/.cargo/git/db"
  printf 'sentinel cache\n' > "$sentinel_home/.cargo/git/db/existing"
  : > "$log"
  local before
  before=$(isolation_fingerprint "$sentinel_home")

  local fail_name=$failure leak=
  case $failure in
    none) fail_name='' ;;
    leak) fail_name='' leak=1 ;;
    *) ;;
  esac

  local status=0
  (
    cd "$case_root"
    export HOME="$sentinel_home"
    if [[ $parent == explicit ]]; then
      export CARGO_HOME="$sentinel_home/.cargo"
    else
      unset CARGO_HOME
    fi
    export RUSTUP_HOME="$sentinel_home/.rustup"
    export TMPDIR="$run_tmp"
    export PATH="$isolation_fake_bin:$PATH"
    export SWALLOWTAIL_OXIDE_EXEC_CHILD=1
    export FAKE_CARGO_LOG="$log"
    export FAKE_CARGO_FAIL="$fail_name"
    export FAKE_CARGO_LEAK="$leak"
    bash "$repo/scripts/verify-source-consumer.sh"
  ) > "$output" 2>&1 || status=$?

  if [[ $failure == none ]]; then
    ((status == 0)) || isolation_fail "$label: expected success, got $status: $(cat "$output")"
    grep -Fq "external source consumer passed at exact" "$output" ||
      isolation_fail "$label: success line missing"
    local kind=commit
    [[ $mode == snapshot ]] && kind=snapshot
    grep -Fq "at exact $kind " "$output" ||
      isolation_fail "$label: expected source kind $kind: $(cat "$output")"
  else
    ((status != 0)) || isolation_fail "$label: injected failure still passed"
    if grep -Fq "external source consumer passed" "$output"; then
      isolation_fail "$label: failure printed the success line"
    fi
  fi

  # Calls reached, in order, and the arguments the proof relies on.
  local expected_calls
  case $failure in
    generate-lockfile) expected_calls="generate-lockfile" ;;
    check) expected_calls="generate-lockfile check" ;;
    *) expected_calls="generate-lockfile check metadata" ;;
  esac
  local calls
  calls=$(awk -F '\t' '$1 == "call" { printf "%s%s", sep, $2; sep = " " }' "$log")
  [[ $calls == "$expected_calls" ]] ||
    isolation_fail "$label: cargo calls were '$calls', expected '$expected_calls'"
  grep -Eq $'^call\tcheck\t.*--locked' "$log" || [[ $failure == generate-lockfile ]] ||
    isolation_fail "$label: check lost --locked"
  grep -Eq $'^call\tmetadata\t.*--format-version 1 --locked' "$log" ||
    [[ $failure == generate-lockfile || $failure == check ]] ||
    isolation_fail "$label: metadata lost --format-version 1 --locked"

  # One private home, shared by every call, beside the owned target and build
  # directories, under the run's temp root, and never the parent's.
  local homes targets
  homes=$(awk -F '\t' '$1 == "call" { print $3 }' "$log" | sort -u)
  targets=$(awk -F '\t' '$1 == "call" { print $4 }' "$log" | sort -u)
  [[ $(printf '%s\n' "$homes" | wc -l | tr -d ' ') == 1 ]] ||
    isolation_fail "$label: cargo calls used several Cargo homes: $homes"
  case $homes in
    "$run_tmp"/swallowtail-source-consumer.*/cargo-home) ;;
    *) isolation_fail "$label: Cargo home is not under the owned root: $homes" ;;
  esac
  [[ $(dirname "$homes") == "$(dirname "$targets")" ]] ||
    isolation_fail "$label: Cargo home is not beside the private target"
  [[ $homes != "$sentinel_home"* ]] ||
    isolation_fail "$label: Cargo home is inside the parent home"

  # Pinned toolchain and the rest of the parent environment pass through.
  local toolchains rustup_homes
  toolchains=$(awk -F '\t' '$1 == "call" { print $6 }' "$log" | sort -u)
  [[ $toolchains == "$SWALLOWTAIL_CURRENT_STABLE" ]] ||
    isolation_fail "$label: toolchain was '$toolchains'"
  rustup_homes=$(awk -F '\t' '$1 == "call" { print $7 }' "$log" | sort -u)
  [[ $rustup_homes == "$sentinel_home/.rustup" ]] ||
    isolation_fail "$label: RUSTUP_HOME was rewritten to '$rustup_homes'"

  # Nothing copied in: the first call sees an empty home, so no config,
  # credentials or cache came over from the parent.
  local first_entries
  first_entries=$(awk -F '\t' '$1 == "call" { print $8; exit }' "$log")
  [[ $first_entries == 0 ]] ||
    isolation_fail "$label: private home started with $first_entries entries"

  # The cache the fake fetch wrote went into the private home and is gone.
  local wrote
  wrote=$(awk -F '\t' '$1 == "wrote" { print $2 }' "$log")
  [[ -n $wrote ]] || isolation_fail "$label: fake cargo wrote no cache entry"
  while IFS= read -r entry; do
    [[ $entry == "$homes"/* ]] ||
      isolation_fail "$label: cache entry outside the private home: $entry"
    [[ ! -e $entry ]] || isolation_fail "$label: cache entry survived: $entry"
  done <<< "$wrote"
  [[ ! -e $homes ]] || isolation_fail "$label: Cargo home survived the run"
  [[ -z $(ls -A "$run_tmp") ]] ||
    isolation_fail "$label: run temp root kept: $(ls -A "$run_tmp")"

  # The parent's home is byte-identical and the checkout is untouched.
  [[ $(isolation_fingerprint "$sentinel_home") == "$before" ]] ||
    isolation_fail "$label: the parent Cargo home changed"
  if [[ $mode == clean ]]; then
    [[ -z $(isolation_git -C "$repo" status --porcelain) ]] ||
      isolation_fail "$label: the clean checkout was modified"
  fi
}

for isolation_mode in clean snapshot; do
  for isolation_parent in explicit default; do
    for isolation_failure in none generate-lockfile check metadata leak; do
      isolation_case "$isolation_mode" "$isolation_parent" "$isolation_failure"
    done
  done
done

printf 'source consumer isolation fixtures passed: %s cases\n' "$isolation_cases"
