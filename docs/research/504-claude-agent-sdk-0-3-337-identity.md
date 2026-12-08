# Research 504: Claude Agent SDK 0.3.337 identity

On 2026-12-07 npm `latest` and `next` both identified SDK `0.3.337`,
matching Anthropic's GitHub stable tag. npm published it on 2026-12-04 at
17:11:02 UTC. All 15 patch points `0.3.323..=0.3.337` are published. Each
wrapper selects its exact native partner `2.1.323..=2.1.337`.

The entering claims are qualified-only through SDK `0.3.322` and native
`2.1.322`, with 35 coupled pairs. Each of the 15 new pairs passed its
selected route cases on both platforms, extending v2 through `0.3.337`/
`2.1.337`. At 18:20 UTC on 2026-12-07, npm still listed `0.3.337` as
`latest` with the frozen tarball integrity, and GitHub listed `v0.3.337`
as the latest stable release. The [trusted-runner receipt](../knowledge/operations/claude-agent-sdk-trusted-qualification.md)
binds the results to their artifacts and tested checkouts.

## Subscription authority

Rechecked on `2026-12-07` at 17:18 UTC. Anthropic's October 30 Help Center
article retains the June update on subscription-backed use: “Claude Agent
SDK, `claude -p`, and third-party app usage still draw from your subscription
limits.” Its October update also describes linked Console API credits.
The route still uses the first-party Claude plan and delegated reference.
[Anthropic Help Center](https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan)

## Artifact identity

The [fixture](../../crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-0.3.337/README.md)
binds all 15 wrapper tarballs to npm SHA-512 and computed SHA-256. The
wrapper tarballs also matched npm's published SHA-1. Each complete wrapper
tree has 28–32 files. Its complete file hashes and adjacent path changes are
frozen against the previously accepted `0.3.322` tree. The seven overlapping
wrapper tarballs and complete trees match [Research 493](./493-claude-agent-acp-0-113-0-evidence.md):
`0.3.322`, `0.3.323`, `0.3.325`, `0.3.326`, `0.3.328`, `0.3.330`
and `0.3.331`. ACP's own behavior proof is scoped to its separate route.

Each wrapper pins all eight optional native packages to its own version.
Its shipped manifest binds the native build commit, date, size and SHA-256
for each target. The fixture retains the Darwin arm64 and Linux x64
payload bindings and their npm archive integrities for original execution.
The manifest commits refer to private native source. The npm trees and
binary digests are the identity authority. Public releases help locate
changes.

## Selected changes and proof boundaries

The sidecar imports the root `sdk.mjs` entry and supplies the native path
and spawn hook explicitly. That module changes at each hop. Its static
imports reach Node builtins only, with no external dynamic import. Rotating
core chunks, browser and bridge entries, extraction helpers and declarations
stay outside the imported path. The optional native packages and manifest
metadata participate in exact identity. The sidecar already checks the
selected package, manifest and native version before opening.

| Published hops | Selected scope |
| --- | --- |
| .323–.325 | New managed-settings initialization is opt-in. The sidecar supplies neither a managed settings override nor user setting sources. Native managed denial, callbacks, tool activity and startup need original controls. The .325 in-process MCP filtering change concerns a different transport. |
| .326–.330 | `.326` adds opt-in forwarding of external MCP declarations in initialize. The selected custom spawn still defaults to argv through .330. JSON-RPC ID and reconnect changes to SDK-created servers do not apply to the sidecar's declared stdio servers. Hook and agent option validation sees the sidecar's existing empty hook and agent sets. |
| .331–.332 | The SDK sets `BUN_ENABLE_CRASH_REPORTING=0` by default in its requested child environment. The sidecar retains its child environment policy. The prepared route still ignores the value returned by `setPermissionMode` and consumes the established result and effective-mode evidence. Managed sideload refusal remains native policy. |
| .333–.335 | External MCP declarations now travel during initialize by default. The paired native releases understand it. The selected proof must check connected stdio MCP, both permission outcomes, continued output and close with this default. In-process MCP, browser, transcript, optional hooks and auto-mode extensions stay outside this route's selected options. |
| .336–.337 | Additional directory initialize and permission classifications are unselected. The terminal classification and cancellation cases cover the exact changed native executables. Restore, fork and auto-mode behaviors are outside the prepared fresh/default-mode scenario. |

All native binaries change, so wrapper inspection alone supplies no
qualification. The original proof used the approved disposable
Linux x64 and Darwin arm64 workflow, exact Node 22.23.3, owned model and MCP
peers and the actual prepared SDK route. The scope is permissions before
effect, denial continuation, initialization and MCP delivery, usage and
typed failure, cancellation, deadline and recipient reuse, and actual
native and driver waits. The prior evidence retains its exact source scope.

### Native MCP status

The first [Linux original run](https://github.com/inflatable-cookie/swallowtail/actions/runs/47849203293/job/146733068795)
completed all 165 cases. The 135 cases without declared MCP passed. The
30 stdio MCP cases stopped before a turn with `mcp_status_invalid`.

All 60 passing MCP cases on Linux x64 and Darwin arm64 observed
`transport: "stdio"` as the sole field outside the SDK declaration. The
root SDK entry returns those native `mcp_status` rows directly. For the
new pairs, the sidecar accepts and discards the exact stdio transport
field. On those pairs, a native row containing `error_code` or
`capabilities` causes session open to fail with `mcp_status_invalid`.
Owned fakes test each key separately. Other undeclared keys and non-stdio
transport values also fail the open. The 60 recorded rows meet this gate.
The 135 earlier Linux cases exercised paths without declared MCP servers.

The v1 package/native boundary, unpublished gaps, default
`0.3.293`/`2.1.293`, independent Node/wire/source axes and registered-tool
live evidence remain separate. A new authenticated Bovine live projection
requires a separately authorized run.

## Sources

- [Official npm package metadata](https://registry.npmjs.org/@anthropic-ai/claude-agent-sdk)
- [Anthropic's SDK releases](https://github.com/anthropics/claude-agent-sdk-typescript/releases)
- [Contract 029](../knowledge/contracts/029-interface-version-qualification-and-compatibility.md)
