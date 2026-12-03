# Pi SDK Sidecar Wire v2 Evidence

## Qualified combinations

Wire v2 is a private sidecar milestone under [Contract 029](../knowledge/contracts/029-interface-version-qualification-and-compatibility.md#first-pi-mapping).
It qualifies exact SDK `@earendil-works/pi-coding-agent@1.1.0` with each of
Node `22.23.2` and `22.23.3`. The three v2 claims are
`pi.sdk-sidecar.wire-v2`, `pi.sdk-sidecar.sidecar-v2`, and
`pi.sdk-sidecar.package-wire-v2`, all on behavior `pi.sdk-sidecar-v2`.
The Node axis uses the maintained claim from
[Research 396](./396-pi-sdk-sidecar-node-22-23-3-identity-and-qualification.md).

| Wire | Source identity | Entry point | SHA-256 |
| --- | --- | --- | --- |
| `swallowtail-pi-sdk-jsonl-v1` | `swallowtail-pi-sdk-sidecar@0.7.1` | `pi-sdk-sidecar.mjs` | `10f308151743d528f865e7ec334ab68cb5a8641d6252af2765ed9eaa63685cec` |
| `swallowtail-pi-sdk-jsonl-v2` | `swallowtail-pi-sdk-sidecar-v2@0.7.1` | `pi-sdk-sidecar-v2.mjs` | `8e28d565cb9dd4d9972f9f501b4e68350bf5c3d07b0c5c03dd19dac65ac1dfdf` |

The v1 hash matches tag `v0.7.1` and
[Research 400](./400-pi-sdk-sidecar-1-1-0-identity-and-qualification.md).
The v1 asset, corpus, driver descriptor, and prepared bindings retain their
released identities and the 18 exact SDK points. The new descriptor
selects v2 explicitly under the same adapter identity. Both open and
catalogue reject cross-wired assets before SDK import. V2 also compares the
source tag and the digest of its entry point before import and returns
both for the driver to verify. V1 continues to use the approved host
recipe for source custody and checks the identity fields present on v1.

## Wire proof

The [v2 corpus](../../crates/swallowtail-adapter-pi/tests/fixtures/pi-sdk-sidecar-v2/README.md)
runs the shipped Node asset with a task-owned fake SDK. A valid 1 MiB PNG
passes from the Rust attachment path to the fake SDK, which verifies the
decoded digest. Both ends count UTF-8 bytes and include LF in the 2 MiB
command bound. The Node harness exercises an exact-limit multibyte command
and the first oversized record with and without LF, with an observed
stdin chunk split inside a code point. The first malformed line in a
single write containing several bad lines emits exactly one terminal record.

The fake SDK rejects a prompt before calling `preflightResult`. The driver's
typed `prompt_rejected` result arrives with the caller clock parked, and
session close observes process settlement before releasing the resource
and credential. The proof also checks the 1 MiB output record cap, the
1,024 replay item cap, and rejection and joined cleanup when replay
content exceeds 4 MiB.

## Evidence boundary

The real processes used the official Darwin ARM64 Node binaries from
Research 396 in task-owned scratch. Both archive and executable SHA-256
values matched that ledger. The fake supplies the existing SDK export
shapes, construction options, prompt callback, rejection, and event
projection inputs. Research 400 supplies the frozen upstream
`1.1.0` package and selected dependency evidence. The v2 changes stay at
the sidecar bootstrap, JSONL framing, and prompt acceptance boundary.
No upstream SDK package or provider ran for this proof. It adds no
package release, Node runtime, or Pi RPC qualification.
