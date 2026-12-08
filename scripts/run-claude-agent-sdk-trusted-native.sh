#!/usr/bin/env bash
set -euo pipefail

# Local entry for the SDK240 trusted-native owned self-test. The declared
# build selector puts the prepared example through Oxide, which may place it
# outside this checkout's target directory; this route builds it when it is
# missing and wires the driver path explicitly instead of failing inside
# sandbox-exec with exit 71.
#
# Usage:
#   bash scripts/run-claude-agent-sdk-trusted-native.sh
#
# SDK240_PREPARED_DRIVER wins when set and executable. CI keeps its normal
# output path: plain Cargo builds into <checkout>/target and the driver
# default resolves there without this variable. A checkout whose Oxide build
# lands outside its own target directory names the variable instead of
# failing inside the sandbox.

sdk_root=$(cd "$(dirname "$0")/.." && pwd)
cd "$sdk_root"

sdk_explicit="${SDK240_PREPARED_DRIVER:-}"
sdk_driver="$sdk_explicit"
if [[ -z "$sdk_driver" ]]; then
  sdk_target="${CARGO_TARGET_DIR:-$sdk_root/target}"
  sdk_driver="$sdk_target/debug/examples/sdk240-trusted-prepared"
  if [[ ! -x "$sdk_driver" ]]; then
    bash "$sdk_root/scripts/oxide-rust.sh" build --locked -p swallowtail-adapter-claude-agent --example sdk240-trusted-prepared
  fi
fi

if [[ ! -x "$sdk_driver" ]]; then
  if [[ -n "$sdk_explicit" ]]; then
    printf 'sdk240 trusted self-test: SDK240_PREPARED_DRIVER is not executable: %s\n' "$sdk_driver" >&2
  else
    cat >&2 <<MESSAGE
sdk240 trusted self-test: no prepared driver at $sdk_driver.
The Oxide build placed it outside this checkout's target directory; export
SDK240_PREPARED_DRIVER with the Oxide-built example path, or run
effigy build:claude-agent-sdk-trusted-prepared first.
MESSAGE
  fi
  exit 1
fi

SDK240_PREPARED_DRIVER="$sdk_driver" exec python3 -B "$sdk_root/scripts/claude-agent-sdk-trusted-native.py" "$@"
