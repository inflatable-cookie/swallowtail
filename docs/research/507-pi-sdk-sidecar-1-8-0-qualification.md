# Research 507 — Pi SDK sidecar qualification through 1.8.0

## Checkpoint

| Route | Local observation | Official current point | Entering claim | Result |
| --- | --- | --- | --- | --- |
| `pi.sdk-sidecar` | Pi CLI `1.8.0`, Node on PATH `26.11.0` | npm `1.8.0`, GitHub `v1.8.0` on 2026-12-08 | Exact SDK points through `1.1.0` on v1 and exact `1.1.0` on v2 | Material candidate. All ten published points qualified after the sidecar fixes below. |

The local CLI provided a version observation only. Qualification used
the official npm tarballs and the two qualified Darwin arm64 Node
artifacts from [Research 396](./396-pi-sdk-sidecar-node-22-23-3-identity-and-qualification.md).
npm and GitHub agreed on the latest stable at the start and final recheck.

The published hops after `1.1.0` are `1.2.0`, `1.3.0`, `1.4.0`, `1.5.0`,
`1.5.1`, `1.5.2`, `1.6.0`, `1.6.1`, `1.7.0` and `1.8.0`. Each passes on
both wires with Node `22.23.2` and `22.23.3`. SDK `1.1.0` passes the
same scenario on the new assets. [Research 400](./400-pi-sdk-sidecar-1-1-0-identity-and-qualification.md)
retains the earlier points for v1. Unpublished points such as `1.1.1`,
`1.5.3` and `1.8.1` stay incompatible, as do prereleases.

| Wire | Shipped source identity | SHA-256 |
| --- | --- | --- |
| `swallowtail-pi-sdk-jsonl-v1` | `swallowtail-pi-sdk-sidecar@0.8.0` | `42cbd63fb7f5b6de5051e8388fc7544646b0cdb117ad36b58992728454a8bc8e` |
| `swallowtail-pi-sdk-jsonl-v2` | `swallowtail-pi-sdk-sidecar-v2@0.8.0` | `a54f7f4319614b68f8ffbf48ec0983330d402cb48249c2bca8479a7b16a8e0af` |

The package claims extend by exact points on the existing wire behavior
revisions. The prepared default advances to SDK `1.8.0`. The source bindings
move with the shipped assets. On v2, bootstrap checks the selected source
tag, SHA-256, Node version and SDK allowlist before import, then verifies
the imported SDK reports the exact bound version.

## Artifact and selected paths

The [frozen fixture](../../crates/swallowtail-adapter-pi/tests/fixtures/pi-sdk-sidecar-1.8.0/README.md)
covers the SDK, Pi Agent Core and Pi AI at every point, including the
`1.1.0` anchor from Research 400. The downloaded files match the registry's
SHA-512 integrity and SHA-1. npm's SLSA statements bind each tarball digest
to the matching GitHub tag commit. The retained statements are registry
correlation evidence. The executable npm trees are the behavior evidence.
The fixture records complete path hashes and adjacent changes, then
classifies the compiled paths and source maps that feed selected behavior.
The installed files used by the proof matched the extracted tarballs.

| Published hop | Selected changes |
| --- | --- |
| `1.1.0` → `1.2.0` | Start-up preflight now holds the SDK busy earlier. The acknowledgement still follows the SDK's started callback. The personalized OpenRouter catalogue stays behind offline mode. |
| `1.2.0` → `1.3.0` | Pi siblings switch from caret ranges to exact pins on the run path. The SDK can restore active tools from a session, but the sidecar passes a literal tool list and verifies it after attach. |
| `1.3.0` → `1.4.0` | Provider attribution moves into Pi AI. It does not feed the sidecar event shape. Extension and restored-tool changes stay under the existing resource flags and fixed tool list. |
| `1.4.0` → `1.5.0` | The bundled catalogue changes and usage gains billed-total provenance. The real offline catalogue preserves the selected model, and wire usage still reports four counters. |
| `1.5.0` → `1.5.1` | Pi adds idle cache warming and Anthropic message threads. Explicit `cacheWarming: "off"` still bypasses warming. Threading is inside the provider transport. Grep takes context from the read-only ripgrep results. |
| `1.5.1` → `1.5.2` | Missing-directory fork and failed-import cleanup change. The sidecar uses the approved session directory and selected switch with a leased cwd. It exposes neither fork nor import. |
| `1.5.2` → `1.6.0` | Abort handling and session reads change, including read-tool and queued-tool cancellation. The fixture verifies normal settled cancellation across the new SDK. |
| `1.6.0` → `1.6.1` | Larger session projections avoid stack overflow. The sidecar's 1,024-item and 4 MiB replay limits still bound delivery. Additional local notices and billing fields stay outside its projection. |
| `1.6.1` → `1.7.0` | Model diagnostics reach SDK construction. The sidecar retains its bounded diagnostic record. Terminal resume and new image/codemode routes remain outside the selected SDK calls. |
| `1.7.0` → `1.8.0` | SDK runtime switch preserves the custom session directory and disposal waits for pending credential writes. The fixture uses explicit custom storage. Extension-only usage append, the new MCP protocol and Windows shell transport stay off the selected path. |

Both sidecars verify the installed Pi dependency graph for SDK `1.1.0`
and later before importing the SDK. They resolve each declared
`@earendil-works` package from its importer, including nested dependencies.
The expected sibling versions come from the frozen fixture locks. The
`1.1.0` and `1.2.0` fixtures use Pi Telemetry `1.8.0`, and `1.1.0` also
uses Chord and its Pi Schema dependency at `1.8.0`. Other Pi packages
match the root SDK version. A missing or different dependency is
`sdk_dependency_mismatch`. Verification reads installed package manifests.
The approved application still supplies the official files and controls
the Node launch environment.

The selected authority remains an approved process, input environment,
delegated credential and read-only working resource. The sidecar constructs
an offline model runtime and in-memory settings, disables extension and
resource discovery inputs, and passes only `read`, `grep`, `find` and `ls`.
Provider transports can change independently. The proof makes no claim
about live authentication, provider endpoints, or service-side billing.

## Adaptations and proof

The existing sidecars treated the SDK's `preflightResult` as a Boolean.
The official `1.1.0` artifact reproducibly returned `"started"`, which the
sidecar rejected after Pi had accepted the turn. Every newer point emits
the same status. Both sidecars now recognize `"started"`. v1 also retains
the Boolean path for historical points. An early settlement without
acceptance rejects the command.

The real SDK also persists system messages containing prompt sections and
tool declarations. These messages previously caused `replay_unknown_message`.
Both sidecars skip system entries and check the projected item count before
emitting any replay records. The exact boundary allows 1,024 visible items
with internal system entries present and rejects a 1,025th visible item. Other unknown replay roles still fail closed. SDK start events
for non-assistant messages now project as progress, so they cannot open an
assistant activity before the real assistant message.

Every recorded SDK, Node and wire tuple ran a fresh offline catalogue,
created a durable session, accepted and settled a synthetic turn with
projected text and usage, reattached with and without replay, then aborted
a second synthetic turn and joined process teardown. Network access was
denied by the operating system. The synthetic stream replaced provider
I/O while the exact shipped SDK still performed prompt preflight, event
emission, persistence, replay, and abort. The real-Node wire fixture
separately covers the replay item boundary and dependency mismatches on both
wires, plus v2 framing and image input.
No live provider work or paid spend occurred.

- [Official npm releases](https://www.npmjs.com/package/@earendil-works/pi-coding-agent?activeTab=versions)
- [Pi GitHub releases](https://github.com/earendil-works/pi/releases)
- [Contract 029](../knowledge/contracts/029-interface-version-qualification-and-compatibility.md)
