#!/usr/bin/env bash
set -euo pipefail

# Hosted CI builds the consumer and courier first. Local builds use Oxide's
# reported executable paths, including when the target is outside the checkout.
sdk_root=$(cd "$(dirname "$0")/.." && pwd)
cd "$sdk_root"
sdk_target="${CARGO_TARGET_DIR:-$sdk_root/target}"
sdk_driver="${SDK240_PREPARED_DRIVER:-$sdk_target/debug/examples/sdk240-trusted-prepared}"
sdk_courier="${SDK240_REGISTERED_COURIER:-$sdk_target/debug/swallowtail-registered-tool-courier}"

if [[ "${GITHUB_ACTIONS:-}" != true && ( -z "${SDK240_PREPARED_DRIVER:-}" || -z "${SDK240_REGISTERED_COURIER:-}" ) ]] ||
   [[ ! -x "$sdk_driver" || ! -x "$sdk_courier" ]]; then
  sdk_paths=$(bash "$sdk_root/scripts/oxide-rust.sh" build --locked \
    -p swallowtail-adapter-claude-agent --example sdk240-trusted-prepared \
    -p swallowtail-host-local --features swallowtail-host-local/mediated-stdio-proxy \
    --bin swallowtail-registered-tool-courier --message-format=json |
    python3 -c '
import json
import sys
paths = {}
for line in sys.stdin:
    item = json.loads(line)
    if item.get("executable") and item.get("reason") == "compiler-artifact":
        paths[item["target"]["name"]] = item["executable"]
    if item.get("reason") == "compiler-message":
        print(item["message"].get("rendered") or item["message"]["message"], file=sys.stderr)
print(paths["sdk240-trusted-prepared"])
print(paths["swallowtail-registered-tool-courier"])')
  sdk_driver="${SDK240_PREPARED_DRIVER:-${sdk_paths%%$'\n'*}}"
  sdk_courier="${SDK240_REGISTERED_COURIER:-${sdk_paths#*$'\n'}}"
fi
test -x "$sdk_driver"
test -x "$sdk_courier"

export SDK240_PREPARED_DRIVER="$sdk_driver"
export SDK240_REGISTERED_COURIER="$sdk_courier"
exec python3 -B "$sdk_root/scripts/claude-agent-sdk-trusted-native.py" "$@"
