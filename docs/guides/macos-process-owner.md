# macOS Parent-Aware Process Owner

A local host on macOS 10.15 or later can bundle the Swallowtail process owner
to clean up its process groups when the host exits, including after SIGKILL.
Use the default owner when the host relies on the pinned Darwin idle-component
Seatbelt policy, which permits only the existing `/bin/sleep` owner. See
[Contract 010](../knowledge/contracts/010-execution-host-services-and-inputs.md#process-service).

## Build and bundle

Build the native executable from the same pinned Swallowtail source revision
as the library. In that checkout, run this command for each macOS build
architecture you ship.

```sh
cargo build --locked --release -p swallowtail-host-local \
  --features macos-parent-aware-owner --bin swallowtail-macos-process-owner
```

Bundle `target/release/swallowtail-macos-process-owner` as a private executable
with regular executable permissions in the consumer's deployment. After any
signing or packaging step that changes its bytes, record its SHA-256 in the
host's trusted deployment metadata. Protect the file and its canonical path against change
through spawn. The helper feature builds the executable. Library consumers can
use the builder method without enabling the binary feature in their dependency.

## Approve and select

Resolve the installed helper to an absolute canonical path inside the host's
bundle, then pin it against the digest from trusted deployment metadata.
The host already owns the builder and approves each payload independently.

```rust
use swallowtail_host_local::LocalTrustedRuntime;

let owner = LocalTrustedRuntime::capture(&canonical_helper_path, approved_sha256)?;
let local = builder.with_macos_parent_aware_owner(owner).build();
```

Use absolute approved payload executable paths on this host. Compose with
`build_services` instead of `build` when the host already uses the composed
service registry. Use a fresh approval for an intentional helper update.
A selected owner that fails verification, spawn, or readiness prevents payload
admission. Keep the default configuration on other platforms.

During ordinary cleanup, close input for a cooperative protocol or request
stop, then await the process result to join the root, the owner, and the I/O
readers. After host exit the owner signals its group. A descendant that moved
to another group can survive, so the host still publishes root-only completion
evidence. The host must own reaping of its direct children.
