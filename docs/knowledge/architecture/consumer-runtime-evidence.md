# Consumer Runtime Evidence

Status: active
Owner: Tom
Updated: 2026-12-07

## Purpose

Record the realized runtime shapes in the first two consumers. This is not a
final Swallowtail trait design.

## Usability Audit

The first package candidate proved that Nucleus and Soundcheck compile against
Swallowtail. It did not prove that their normal Codex setup reaches a valid
runtime plan.

Nucleus exposed missing exact-version preparation, installed-discovery
diagnostics, explicit ambient harness-configuration agreement, and request/
plan access-policy drift. Its working repair duplicates adapter-owned setup.
Soundcheck carries a second low-level setup path that can compile with an
incomplete plan.

Research 034 records the evidence. Contract 037 now fixes a two-layer response:
the low-level roles stay public, while adapter-specific prepared profiles bind
adapter-owned facts, retain honest access provenance, and derive immutable
plan echoes. The shared layer and Codex prepared facade are now realized.
Consumer migrations remain separate repository-owned work.

## Nucleus: Interactive Session

Nucleus currently wraps a Codex app-server child in a blocking live-session
trait. One process remains alive across turns. The adapter starts or resumes a
provider thread, sends turns, parses message deltas and tool calls, waits for a
terminal turn event, and kills the child when the session drops.

The server layer resolves project resources, supplies developer instructions
and tool declarations, executes tool calls under Nucleus policy, stores product
session mappings and receipts, and decides whether a provider thread may be
resumed.

Current gaps include active-turn interruption, host-visible progressive event
delivery, typed diagnostics, and topology-neutral host ports.

The current interactive UI path is narrower and gives adoption a clean seam:

- `nucleus-agent-adapters/src/codex_runtime.rs` owns Codex process launch,
  JSONL-RPC, model catalog parsing, session/turn transport, and dynamic-tool
  callback envelopes behind Nucleus's `AgentSessionRuntime` facade.
- `nucleus-server/src/local_codex_chat/runtime.rs` owns developer instructions,
  the two Nucleus task portals, tool execution, receipts, stored-session
  mapping, and reply projection. Those remain Nucleus behavior.
- `nucleus-server/src/project_resource_target.rs` resolves product resource ids
  under server authority. Adoption maps that authority to opaque Swallowtail
  host references; it does not send raw client paths into Swallowtail.
- the broader `codex_supervision` persistence and admission surfaces are not a
  wholesale extraction target. They remain Nucleus control-plane evidence and
  may consume normalized Swallowtail events and provider references later.

Swallowtail now has provider-neutral records for session instructions,
reasoning selection, dynamic-tool declarations, callback request/response
correlation, callback wait state, deadline, abandonment, and model reasoning
metadata. The Codex app-server driver now translates those records into the
current provider protocol. Its local and remote-authoritative topology proof
now fixes host identity, resume binding, callback lifecycle, and joined cleanup.
The bounded downstream handoff is now recorded. It targets the existing live
registry and keeps Nucleus records unchanged. The first slice is explicitly
embedded-host only; remote-authoritative resources wait for a real Nucleus
host-invocation route. Stored tool-enabled chats open a fresh provider session
with transcript context because current provider schema evidence cannot safely
redeclare tools on resume.

## Soundcheck: Structured Run

Soundcheck now routes each bounded Codex operation through Swallowtail. It
supplies a host-approved executable, environment, temporary working directory,
schema, optional screenshot, model, reasoning effort, search policy, and
deadline. Swallowtail owns app-server and exec process/protocol mechanics,
normalized progress, cancellation, timeout, and cleanup.

Soundcheck then decodes and validates the result, performs one bounded repair,
runs optional product-specific comparison calls, and applies the proposal only
through separate product commands.

The connector mechanics are reusable. Evidence collection, taxonomy schemas,
validation, repair, ranking, and application are not.

The realized adoption seam is:

- `src-tauri/src/swallowtail_codex.rs` maps Soundcheck operations onto public
  Swallowtail model-catalogue and structured-run roles.
- focused host and preflight modules construct capability-scoped local services
  and immutable plans without importing product types into Swallowtail.
- `src-tauri/src/assistant_tagging.rs` still owns product evidence, prompts, taxonomy validation,
  one repair, peer ranking, companion selection, and proposal application.
  Those remain Soundcheck behavior.
- `src-tauri/src/app_settings.rs` keeps selected model and reasoning settings
  while projecting Swallowtail catalogue records into existing DTOs.

Swallowtail now covers that shared transport seam: schema and image leases,
exact reasoning and search policy, host deadlines, ordered progress, terminal
output, cancellation, cleanup, and catalog display/default/reasoning metadata.
The direct model RPC and `codex exec` implementations are removed. Automated
consumer tests, authenticated local catalogue discovery, and native operator
acceptance pass.

## Adoption Order

| Consumer | First replaceable mechanism | Shared gaps before handoff | Consumer-owned remainder |
| --- | --- | --- | --- |
| Soundcheck | Codex model discovery and bounded exec transport | adopted and natively accepted | evidence, prompts, validation, repair, ranking, proposal review/application |
| Nucleus | `AgentSessionRuntime` Codex implementation behind the existing facade | adopted; automated parity and authenticated catalogue pass, native callback acceptance remains | projects/resources, tools and authority, receipts, persistence, tasks/goals/memory, UI |

Soundcheck went first because its one-shot boundary does not require callback
exchange or durable multi-turn continuity. Swallowtail covers the shared
Nucleus callback, session-option, and host-topology boundary. Nucleus now uses
the sibling Swallowtail workspace for local development; version pinning waits
for versioned distribution. Both adoptions require a second pass through the
prepared facade before replacement release-candidate evidence.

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

Nucleus supplied the accepted first vertical and sustained evidence because it
combines long-lived harness sessions, callbacks, app persistence, read-only
chat, interruption, and recovery. Soundcheck supplies a materially different
bounded structured-run integration and deterministic backend evidence. Its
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

- clones each consumer at its pinned revision into a scratch root (shared
  objects; the checkout is only read)
- adds a `[patch]` for every Swallowtail git package the consumer locks,
  pointing at this tree, and drops those lock entries
- fails if any Swallowtail package still resolves from git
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

Longhorn pin: the fixture at Longhorn `main` fails on any Swallowtail
release, including v0.7.1. Since Longhorn `7f8d9cf4` (2026-11-22) its
dispatcher enforces the fixture's deadline, and the fixture passes an
absolute Swallowtail tick as a remaining duration. The proof pins the parent
revision, where the dispatcher and fixture match the accepted g02.036 shape.
Repairing the fixture is Longhorn's work.

## Common Boundary

```text
consumer intent and authority
  -> execution request + model route + capabilities
  -> Swallowtail runtime mechanism on authorized host
  -> provider adapter / owned or external runtime
  -> ordered safe events + terminal outcome + opaque refs
  -> consumer persistence, validation, receipts, and consequences
```

Both consumers need discovery, readiness, model catalogs, execution context,
process or connection lifecycle, deadlines, cancellation, correlated events,
safe diagnostics, and cleanup. Only interactive sessions require durable
multi-turn continuity and callback exchange. Only structured runs require a
bounded result contract with optional schema and attachments.

## Topology Evidence

Nucleus explicitly supports embedded, sidecar, remote authoritative, and remote
worker host forms. Soundcheck currently runs blocking connector work in the
Tauri host rather than the renderer. The shared conclusion is host placement,
not server placement: provider work executes where binary, credential,
filesystem, and network authority exists.

Clients identify product resources and operation intent. They do not establish
authority by sending arbitrary local paths or secret material.
