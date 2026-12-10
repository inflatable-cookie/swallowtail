# Consumer Runtime Evidence

Status: active
Owner: Tom
Updated: 2026-12-07

## Purpose

Record who depends on Swallowtail today, what each uses, and the realized
runtime shapes. This is not a final Swallowtail trait design.

## Current Consumers

Verified against sibling checkouts on 2026-12-07.

| Consumer | Pin | Packages | Routes and seams |
| --- | --- | --- | --- |
| Soundcheck | tag `v0.7.1` | core, runtime, host-local, adapter-codex | `codex.exec` structured runs through `LocalProcessHost`; `codex.app-server` catalogue for model discovery |
| Bovine Desktop (`acowtancy/apps/bovine-desktop/src-tauri`) | tag `v0.7.0` | core, runtime, host-local, adapter-codex, adapter-claude-agent | `codex.app-server` catalogue and read-only or bounded-workspace sessions with resume; `claude-agent.sdk` sessions with registered tools (registered-only binding) and the Longhorn `agent-control` MCP carrier over stdio |
| Longhorn fixture `longhorn/fixtures/agent-tool-dispatch-provider-free` | source SHA `d7e93e55` (pre-`v0.4.4`), path dependencies | core, runtime, host-local, testkit | provider-free registered-tool dispatch bridge; no provider route |

Nucleus and Monkey do not depend on Swallowtail. Nucleus holds the plan and
tasks; an earlier Nucleus Codex adoption was not retained.

Route tier and retention for each consumer route:
[Route Dispositions](route-dispositions.md).

## Usability Audit

The first package candidate proved that Nucleus and Soundcheck compiled
against Swallowtail. It did not prove that their normal Codex setup reached a
valid runtime plan. Research 034 records the evidence: missing exact-version
preparation, installed-discovery diagnostics, ambient harness-configuration
agreement, and request/plan access-policy drift.

Contract 037 fixed a two-layer response: the low-level roles stay public,
while adapter-specific prepared profiles bind adapter-owned facts, retain
honest access provenance, and derive immutable plan echoes. Current consumers
use the prepared facades.

## Soundcheck: Structured Run

Soundcheck routes each bounded Codex operation through Swallowtail. It
supplies a host-approved executable, environment, temporary working directory,
schema, optional screenshot, model, reasoning effort, search policy, and
deadline. Swallowtail owns exec and catalogue process/protocol mechanics,
normalized progress, cancellation, timeout, and cleanup.

Soundcheck then decodes and validates the result, performs one bounded repair,
runs optional product-specific comparison calls, and applies the proposal only
through separate product commands.

Adoption seam:

- `src-tauri/src/swallowtail_codex.rs` and its `host`, `preparation` and `run`
  modules map Soundcheck operations onto the prepared Codex catalogue
  (`CodexPreparedDriver::AppServer`) and exec (`CodexExecProfileInput`) roles
  over `LocalProcessHost`.
- `src-tauri/src/assistant_tagging.rs` owns product evidence, prompts,
  taxonomy validation, one repair, peer ranking, companion selection, and
  proposal application.
- `src-tauri/src/app_settings.rs` keeps selected model and reasoning settings
  while projecting Swallowtail catalogue records into existing DTOs.

## Bovine Desktop: Interactive Sessions

Bovine Desktop opens interactive agent sessions on two routes:

- `codex.app-server` through the prepared Codex facade: model catalogue,
  read-only and bounded-workspace sessions, and provider-thread resume. Codex
  has no registered-tool editing in Bovine.
- `claude-agent.sdk` through the prepared SDK facade, with a managed SDK and
  Node runtime. A registered-edits permission mode binds Bovine's mediated
  editing tools through `ClaudeAgentSdkRegisteredOnlyBinding` and a
  host-approved courier. With the `agent-control` feature, the session
  declares Longhorn's stdio carrier as a required consumer MCP server.

Adoption seam: `src-tauri/src/agent/` (`route.rs`, `host.rs`,
`registered_editing.rs`, `agent_control_carrier.rs`). Bovine owns prompts,
tool schemas and policy, permission UX, persistence, and projection.

## Longhorn: Provider-Free Fixture

Longhorn's provider-free fixture proves the registered-tool operation bridge
(Contract 063) against `LocalProcessHost` and testkit's
`RegisteredToolHarness` without a provider. Longhorn's
`scripts/verify-agent-tool-dispatch-source-consumer.ts` stages it against an
exact clean Swallowtail source SHA.

## Layered Application Evidence

Packaged fixtures prove the public integration mechanisms. They do not prove a
working application across sustained provider use, process turnover, product
persistence, callbacks, cancellation, recovery, or bounded workspace effects.

Evidence is split by ownership:

1. adapter-local deterministic scenarios prove preparation, transport,
   normalized events, cancellation, deadlines, callbacks, materialization,
   and joined cleanup
2. consumer backend scenarios prove prompts, policy, validation, persistence,
   and projection at the command or service boundary
3. a small native and authenticated smoke proves final wiring, installed
   target selection, access, current protocol acceptance, and UI projection

Repetition runs at the first two layers. The native application is not the
default load harness. Repeated native operations are justified only when app
restart, product persistence, or another native lifecycle is itself the
claim.

Bovine Desktop supplies long-lived harness sessions, registered tools, MCP
carriage, app persistence, and interruption. Soundcheck supplies a materially
different bounded structured-run integration and deterministic backend
evidence. Its
fixed agent-review workflow does not need repeated native provider calls to
re-prove Swallowtail lifecycle mechanisms already covered below the UI.

The consumer owns workload meaning, prompts, test data, provider spend,
workspace mutation, UI acceptance, and persisted product outcomes.
Swallowtail owns safe adapter evidence, lifecycle truth, cleanup, diagnostics,
fixture-first regressions, and corrected candidate artifacts.

Scale is an accepted scenario envelope, not an implicit concurrency target.
Each layer records exact versions, repetitions, process/session turnover,
allowed concurrency, state and cost bounds, failure cases, and stop
conditions. Live calls and writes remain separately authorized.

## Consumer Proof

`effigy proof:consumers` checks real consumers against the current tree at
behaviour level, not only compile. Run it on the baseline, after every
reframe cut, and on a release candidate SHA.

Local-only. Bovine Desktop is a private repository, so the proof reads
sibling checkouts and refuses to run on hosted CI. Pinned revisions live in
[`config/consumer-proof.json`](../../../config/consumer-proof.json); bump one
deliberately, never to a moving branch.

How it runs:

- named selection is exact: `scripts/verify-consumers.sh <id> ...` fails on
  an unknown name instead of silently proving the known subset
- clones each consumer at its pinned revision into a scratch root (shared
  objects; the checkout is only read)
- adds a `[patch]` for every Swallowtail git package the consumer locks,
  pointing at this tree, and drops those lock entries
- fails unless every locked Swallowtail package resolves to this tree by
  name, source and version: no remote `source`, and the exact tree version
  (a patch the resolver ignored fails here even when the git prefix is gone)
- runs the consumer's own provider-free tests over its Swallowtail paths
- first runs Swallowtail-side `consumer_call_shapes` tests that mirror
  consumer call sequences the consumers do not test themselves

| Consumer | Pin | Proof |
| --- | --- | --- |
| Soundcheck | v0.7.1 | `soundcheck-app` lib tests for `swallowtail_codex`, `assistant_tagging`, `app_settings`: exact-version exec and catalogue preparation, schema and attachment binding, progress projection, cancellation registry |
| Bovine Desktop | v0.7.0 | `bovine-accelerator-desktop` lib tests for `agent::` and `managed_tools::`, default features and the packaged `agent-control` feature; registered-tool courier built from this tree |
| Longhorn fixture | path | `agent-tool-dispatch-provider-free` fixture over the Contract 063 registered-tool bridge; exact safe outcome line |
| Swallowtail mirror, codex | — | Soundcheck schema exec to completion and cancel; Bovine persisted binding export, restore, drift refusal and `thread/resume` |
| Swallowtail mirror, Claude SDK | — | Bovine registered-only edit session (ReadWrite lease, effort, courier) and native profiles with the required Longhorn carrier, prepared and opened |

Cannot prove:

- live provider behaviour, protocol acceptance of a current CLI or SDK, model
  output, or spend
- authenticated app smoke, signed or packaged bundles, installed target
  selection, or UI projection
- Nucleus, which follows the sibling tree and is not pinned here
- consumer paths that need installed tools: Bovine's carrier binary and
  Soundcheck's `node_modules` come from the checkout, so a checkout without
  them fails setup, not Swallowtail; the two Bovine carrier-resolution tests
  are skipped (named in the data file) because they look for the installed
  Longhorn carrier beside the test binary
- mirror cases drift from their consumer unless kept in step at each pin bump

Longhorn pin: the proof pins Longhorn `54137c05` (#665). Since Longhorn
`7f8d9cf4` (2026-11-22), its dispatcher enforces the fixture's deadline.
Longhorn #262 then made the fixture derive the remaining duration from a
shared fake clock instead of passing an absolute Swallowtail tick.

## Common Boundary

```text
consumer intent and authority
  -> execution request + model route + capabilities
  -> Swallowtail runtime mechanism on authorized host
  -> provider adapter / owned or external runtime
  -> ordered safe events + terminal outcome + opaque refs
  -> consumer persistence, validation, receipts, and consequences
```

Both consumer shapes need discovery, readiness, model catalogs, execution context,
process or connection lifecycle, deadlines, cancellation, correlated events,
safe diagnostics, and cleanup. Only interactive sessions require durable
multi-turn continuity and callback exchange. Only structured runs require a
bounded result contract with optional schema and attachments.

## Topology Evidence

Bovine Desktop and Soundcheck both run connector work in the Tauri host rather
than the renderer. Earlier Nucleus evidence covered embedded, sidecar, remote
authoritative, and remote worker host forms. The shared conclusion is host placement,
not server placement: provider work executes where binary, credential,
filesystem, and network authority exists.

Clients identify product resources and operation intent. They do not establish
authority by sending arbitrary local paths or secret material.
