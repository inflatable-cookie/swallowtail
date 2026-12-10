#!/usr/bin/env bash
set -euo pipefail

release_repo_root=$(cd "$(dirname "$0")/.." && pwd)
cd "$release_repo_root"

source "$release_repo_root/config/pins.env"

# Temporary-workspace proof: this driver enters once through the shared
# helper's host-tool mode, one `oxide exec --` lease. The consumer workspace it
# generates is not this checkout, so it also keeps its own build directory:
# another workspace's intermediates never enter this project's shared slot, and
# the run-owned root below is the only directory cleaned up.
if [[ ${SWALLOWTAIL_OXIDE_EXEC_CHILD:-} != 1 ]]; then
  SWALLOWTAIL_OXIDE_EXEC_CHILD=1 exec bash "$release_repo_root/scripts/oxide-rust.sh" \
    --host-tool bash "$release_repo_root/scripts/verify-source-consumer.sh" "$@"
fi

release_tmp_root=${TMPDIR:-/tmp}
release_tmp_root=${release_tmp_root%/}
release_tmp=$(mktemp -d "${release_tmp_root}/swallowtail-source-consumer.XXXXXXXX")
trap 'rm -rf "$release_tmp"' EXIT
export CARGO_TARGET_DIR="$release_tmp/target"
export CARGO_BUILD_BUILD_DIR="$release_tmp/build"

release_consumer_root="$release_tmp/consumer"
mkdir -p "$release_consumer_root/src"

if [[ -z $(git status --porcelain) ]]; then
  release_source_root="$release_repo_root"
  release_source_commit=$(git rev-parse HEAD)
  release_source_kind=commit
else
  release_source_root="$release_tmp/swallowtail-source"
  mkdir -p "$release_source_root"
  release_source_list="$release_tmp/source-files.txt"
  while IFS= read -r -d '' release_source_path; do
    if [[ -e "$release_source_path" || -L "$release_source_path" ]]; then
      printf '%s\0' "$release_source_path"
    fi
  done < <(git ls-files --cached --others --exclude-standard -z) \
    > "$release_source_list"

  tar --null -T "$release_source_list" -cf - |
    tar -xf - -C "$release_source_root"

  (
    cd "$release_source_root"
    git init -q
    git add -A
    GIT_AUTHOR_DATE=2000-01-01T00:00:00Z \
      GIT_COMMITTER_DATE=2000-01-01T00:00:00Z \
      git \
      -c user.name=Swallowtail \
      -c user.email=source-gate@invalid \
      commit -q -m 'Source consumer verification snapshot'
    test -z "$(git status --porcelain)"
  )

  release_source_commit=$(git -C "$release_source_root" rev-parse HEAD)
  release_source_kind=snapshot
fi

release_source_url="file://$release_source_root"

cat > "$release_consumer_root/Cargo.toml" <<EOF
[package]
name = "swallowtail-source-consumer"
version = "0.0.0"
edition = "2024"
publish = false
rust-version = "$SWALLOWTAIL_MSRV"

[dependencies]
swallowtail-core = { git = "$release_source_url", rev = "$release_source_commit" }
swallowtail-runtime = { git = "$release_source_url", rev = "$release_source_commit" }
swallowtail-host-local = { git = "$release_source_url", rev = "$release_source_commit" }
swallowtail-adapter-codex = { git = "$release_source_url", rev = "$release_source_commit" }
EOF

cat > "$release_consumer_root/src/main.rs" <<'EOF'
// User-path proof (docs/guides/quickstart.md, sections 5-6): the drain and
// close pattern must compile from an external consumer crate. `close`
// resolves to `CleanupOutcome`, not a `Result`, so returning it as a
// `CleanupOutcome` fails to compile if the published shape ever drifts.
use swallowtail_core::CancellationScope;
use swallowtail_runtime::{
    BoxEventStream, BoxFuture, CancellationControl, CleanupOutcome, ImmediateCancellation,
    RequestId, RunHandle, RuntimeRunId, TerminalOutcome,
};

struct QuickstartHandle {
    request_id: RequestId,
    run_id: RuntimeRunId,
    cancellation: ImmediateCancellation,
}

impl RunHandle for QuickstartHandle {
    fn request_id(&self) -> &RequestId {
        &self.request_id
    }

    fn run_id(&self) -> &RuntimeRunId {
        &self.run_id
    }

    fn take_events(&mut self) -> Option<BoxEventStream> {
        None
    }

    fn cancellation(&self) -> &dyn CancellationControl {
        &self.cancellation
    }

    fn take_terminal_outcome(&mut self) -> Option<BoxFuture<'static, TerminalOutcome>> {
        None
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, CleanupOutcome> {
        Box::pin(async { CleanupOutcome::Clean })
    }
}

async fn drain_and_close(mut handle: Box<dyn RunHandle>) -> CleanupOutcome {
    let _events = handle.take_events();
    let _terminal = handle.take_terminal_outcome();
    handle.close().await
}

fn main() {
    let _ = swallowtail_adapter_codex::codex_exec_descriptor();
    let _ = core::mem::size_of::<swallowtail_core::AdapterId>();
    let _ = core::mem::size_of::<swallowtail_runtime::RuntimeFailure>();
    use swallowtail_host_local as _;
    let _ = drain_and_close;
    let _ = QuickstartHandle {
        request_id: RequestId::new("consumer-quickstart").expect("request id is valid"),
        run_id: RuntimeRunId::new("consumer-quickstart-run").expect("run id is valid"),
        cancellation: ImmediateCancellation::new(CancellationScope::StructuredRun),
    };
}
EOF

RUSTUP_TOOLCHAIN="$SWALLOWTAIL_CURRENT_STABLE" cargo generate-lockfile --manifest-path "$release_consumer_root/Cargo.toml"
RUSTUP_TOOLCHAIN="$SWALLOWTAIL_CURRENT_STABLE" cargo check --manifest-path "$release_consumer_root/Cargo.toml" --locked

release_metadata="$release_tmp/metadata.json"
RUSTUP_TOOLCHAIN="$SWALLOWTAIL_CURRENT_STABLE" cargo metadata \
  --manifest-path "$release_consumer_root/Cargo.toml" \
  --format-version 1 \
  --locked \
  > "$release_metadata"
# Every Swallowtail package except the throwaway consumer itself must carry a git
# source at the exact commit.
#
# `select(.source != null)` *excluded* a path-resolved package instead of
# failing on it -- the leak being hunted became invisible, leaving only the
# count. Swallowtail's workspace crates outnumber the 4 direct probes (resolved
# dynamically from Cargo metadata below), so transitive crates could leak to
# path and a count-only guard would still clear. Measured on signal
# by pointing one probe at a path: the old filter printed "external source
# consumer passed"; this one fails. `cargo check` succeeded in both, which is
# exactly what a consumer with sibling checkouts sees.
#
# Selecting by name and excluding only the throwaway consumer package -- which
# is itself prefixed and legitimately sourceless, and is why the old filter
# reached for `.source != null` -- removes the slack. The count stays as a guard
# against the probe list silently shrinking.
jq -e --arg commit "$release_source_commit" '
  [
    .packages[] |
    select(.name | startswith("swallowtail-")) |
    select(.name != "swallowtail-source-consumer")
  ] as $packages |
  ($packages | length) >= 4 and
  all($packages[];
    (.source // "") | startswith("git+file://") and endswith("#" + $commit)
  )
' "$release_metadata" > /dev/null

printf 'external source consumer passed at exact %s %s\n' \
  "$release_source_kind" \
  "$release_source_commit"
