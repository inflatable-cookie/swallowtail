# Provider Solution Activity Matrix

The
[machine-readable matrix](provider-solution-activity-matrix.csv)
indexes observable activity by provider solution, route, and operation shape.
It is a compiled consumer reference. The exact
`PreparedOperationEvidence::observable_activity()` returned for a prepared
operation remains the runtime source of truth.

Interactive-session rows share one lifecycle rule outside the activity cells:
session close requires exact host services and a caller-selected absolute
cleanup deadline. That boundary covers all post-expiry interruption, joins,
credential release, and resource release; deadline expiry cannot be reported
as clean.

The CSV holds one row per production route and operation shape, plus one per
auxiliary hosted catalogue identity when one exists. Read the row set, its
`activity_profile` split and the route identities from the CSV rather than from
counts quoted here. Route QA pins the totals and fails when the rows drift from
the [route inventory](provider-solution-feature-matrix.csv), read through
[`route_inventory.py`](../../scripts/provider_route_matrix/route_inventory.py).

Three kinds of row exist:

- `available` — an ordinary structured-run or interactive-session profile with
  inspectable activity
- `not-applicable` — a catalogue, inventory, provider-session-management, or
  serving operation outside ordinary agent activity
- `unavailable` — a whole operation that exposes no portable activity; every
  activity cell is `unavailable` and unknown events fail closed

Each whole-operation `unavailable` row has a reason owned elsewhere:

- `openai-compatible.chat` structured runs return ordered text events only
  ([text direct route profiles](observable-activity.md#text-direct-route-profiles))
- `opencode.acp` has no qualified release, so preparation fails closed
  ([route matrix](provider-route-matrix.md))

Any other `unavailable` result in a row marked `available` means the operation
is usable but its exact prepared activity profile does not promise that
activity.

The sections below define every column and every allowed value. Read them as
the legend for the CSV; the CSV itself is machine-read and deliberately terse.

## Row Identity

`provider` and `solution` are display grouping fields. `route_id` and
`operation_shape` select the technical profile. `route_scope` distinguishes
production routes from auxiliary catalogue branches.

`assistant_intermediate` and `assistant_final` describe semantic channels, not
streaming deltas. A direct-inference final answer may have many updates while
`assistant_intermediate` remains `unavailable`.

The Claude Agent SDK sidecar has two text timings within its interactive
session row. The default emits text from complete assistant messages.
Explicit preparation on SDK `0.3.337` with native `2.1.337` can emit
incremental `OutputDelta` through the `claude-agent.sdk.incremental-text-v1`
extension, which appears in the prepared activity interface basis. Both
profiles carry provider-unspecified assistant identity with text on
`OutputDelta`. The assistant phase and tool disclosure cells apply to both.

Its `consumer_tool_lifecycle` is `profile-dependent`: a session opened with a
registered-tool selection reports those tools with a complete consumer-owned
lifecycle, and a session without one reports none. Inspect the typed profile
with `prepared.evidence().observable_activity()`. The `provider-item`
correlation is the opaque tool call id shared by start and result. The
bounded tool name is a display label. The input and result bodies are
unavailable on activity events.
[Contract 044](../knowledge/contracts/044-observable-agent-activity-and-disclosure.md#prepared-claude-sdk-activity-profile)

The Codex app-server interactive row includes native project sessions on exact
`0.179.0`. The managed sign-in read-only posture rejects all callbacks.
The read-write posture with `ConsumerMediated` exposes initial local command
requests, and provider-reported file-change activity can prompt a workspace
refresh. Read the terminal outcome and refresh through the host to verify
what changed. The file-change observation supplies provider display evidence.
Opt-in instruction and skill discovery is a separate session call. It emits
no activity and is no sign that a model used a skill.
[Native project evidence](../knowledge/operations/codex-trusted-project.md#executable-evidence)

## Activity And Content Values

`activity_profile` uses:

- `available` — inspectable semantic activity exists for this operation
- `not-applicable` — the operation is not an ordinary agent run or turn
- `unavailable` — the operation is usable, or fails closed at preparation, and
  promises no portable activity

Content and feature columns use:

- `provider-display` — bounded provider-intended readable display content
- `adapter-summary` — a bounded summary derived from public lifecycle or
  status fields, never hidden reasoning
- `identity-lifecycle` — identity, phase, status, label, or correlation only;
  no portable content body
- `profile-dependent` — exact admitted version or selected sub-profile decides;
  inspect prepared evidence
- `unavailable` — the available operation profile makes no portable promise
  for this feature
- `not-applicable` — the whole operation is outside ordinary agent activity

`tool_display_input` and `tool_display_output` cover only content carried on
activity events. Callback arguments, approval questions,
and results remain on their existing typed exchanges. An
`identity-lifecycle` tool cell must not be upgraded by parsing a provider
label or native envelope.

`plan` and `tasks` continue to describe the broad activity kind and disclosure
level. Some exact profiles additionally advertise typed task-list replacement
snapshots through
`ObservableActivityTaskListSnapshots(ActivityKindClass::Plan | Task)`.
This avoids adding another matrix column dominated by permanent negative
cells. Inspect the prepared profile when a sidebar checklist is mandatory.
Current positive projections are Codex app-server plan updates and Codex exec
todo-list items. Generic ACP routes do not project plan updates into a
checklist. Other routes retain their existing plan or task activity without
parsing opaque display text into a checklist.

## Child Topology And Control

The broad `subagents` column says whether the operation exposes subagent or
collaboration activity at all. Five exact columns preserve the stronger
Contract 045 distinctions:

- `subagent_observation` — identity and lifecycle, parent plus metadata,
  attributed child activity, profile-dependent, unavailable, or not applicable
- `subagent_parentage` — unknown, operation root, nested and operation,
  profile-dependent, unavailable, or not applicable
- `child_activity_attribution` — whether ordinary activity can name a stable
  child actor
- `provider_collaboration_actions` — visible spawn, send-input, resume, wait,
  and close actions performed by the harness or main agent
- `operator_control` — direct consumer-issued control through a bound
  Swallowtail role

Two operation rows expose qualified topology:

- Codex app-server interactive sessions are version-profile-dependent and can
  expose parentage, metadata, child-authored activity, and visible
  collaboration actions
- Codex exec structured runs expose version-profile-dependent parentage,
  metadata, and visible collaboration actions but no durable child activity
  inspection channel

No current operation exposes direct operator child control. Visible Codex
collaboration actions describe provider-owned behavior; they are not command
methods. Generic Task, agent, or delegate tool names remain `unavailable`
unless the selected wire supplies stable child identity and lifecycle.

## Lifecycle And Correlation Values

Tool lifecycle and `lifecycle_fidelity` use:

- `complete` — start, updates where emitted, and completion
- `update-completion` — updates and completion without a portable start
- `completion-only` — one terminal observation
- `mixed-by-kind` — activity kinds within the profile have different fidelity
- `profile-dependent` — the admitted version or selected sub-profile decides
- `unavailable` or `not-applicable` — as defined above

Tool correlation uses:

- `provider-item` — provider-owned item or tool identity
- `provider-request` — provider request identity
- `consumer-callback` — the callback exchange identity
- `operation-local` — no stronger portable identity than the current run or
  turn
- `profile-dependent`, `unavailable`, or `not-applicable`

The matrix records `consumer-callback` as an allowed vocabulary even though no
current route has it as its sole route-wide correlation posture. Codex
app-server reports `profile-dependent` because callback-correlated consumer
tools are version-qualified beside other correlation forms.

## Disclosure And Unknown Events

`disclosure_fidelity` uses the content values plus `mixed-by-kind`.
`unknown_event_posture` uses:

- `preserve-namespaced` — safe, correlated unknown semantic activity may be
  preserved under a bounded provider namespace
- `fail-closed` — unqualified native events do not become activity
- `profile-dependent` — inspect the exact prepared profile
- `not-applicable`

Neither posture permits exposing raw provider envelopes.

## Consumer Projection

Inspect the prepared profile before starting effects. Add exact
`ObservableActivity` requirements when a feature is mandatory; otherwise
render only the activity kinds the inspected profile promises.

Treat all readable activity content as sensitive application data. Swallowtail
bounds and classifies it but does not decide retention, encryption, export,
redaction, or audience. Consumers should:

1. preserve runtime event order
2. project activity by `ActivityKey`; never by `activity_id` or provider
   reference alone
3. apply delta or replacement semantics from the typed content update
4. replace a sidebar checklist on each typed task-list snapshot; an empty
   snapshot clears it
5. replace repeated child snapshots by operation-local child id without
   treating omission as deletion
6. keep callback bodies on their typed exchanges
7. keep final operation output distinct from final-assistant activity
8. render identity-only and namespaced-unknown activity conservatively

Transcript persistence, retries in the UI, collapsed tool groups, display
labels, and thread ownership remain consumer concerns. A consumer may discard
activity after rendering or persist a product-specific projection. Swallowtail
does not create a transcript store or prescribe a chat schema.

For `profile-dependent` cells, never infer the richer value from this CSV.
Use the profile returned by the exact prepared operation. Unverified-newer
provider versions do not widen the last qualified profile.

## Evidence

Every row links:

- `prepared_entry` — the public prepared source path
- `conformance_test` — the prepared-facade proof
- `evidence_ref` — the exact machine-checked route inventory

These links make positive and negative cells auditable without downstream
provider-native parsing. Route QA checks row order, value vocabulary, counts,
operation applicability, file references, and production plus auxiliary route
identity coverage against the [route inventory](provider-solution-feature-matrix.csv),
read through [`route_inventory.py`](../../scripts/provider_route_matrix/route_inventory.py).
