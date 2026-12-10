# 050 Working-State Restoration Facade

Status: active
Owner: Tom
Updated: 2026-12-10

## Purpose

Provide a prepared facade for read-only session reconciliation and
fresh-session replacement after a runtime handle is lost.

## Boundary

Consumers prepare the exact route and provide its required input. Preparation
fixes the method before provider work. The facade reports that method and is
consumed by a single execution.

- `ProviderSessionReconciliation` returns `SessionReconciled` with its
  original attribution, state, replay, bounds, and cleanup evidence.
  `codex.app-server` and `opencode.http` implement this method.
- `FreshSessionReplacement` returns `SessionReplaced` with the interrupted
  consumer turn id and one newly opened session. The generic ACP adapter
  prepares this method from its ordinary session plan. A replacement loses
  provider context and leaves the interrupted turn unresolved.

Reconciliation grants observation only. Replacement grants the ordinary
new-session authority. Both leave the lost operation's control and durable
presentation with the consumer. A failed restoration returns its own failure
and dispatches no fallback, prompt replay, or callback answer.

## Settled Observe Then Attach

Some reconciliation routes can return a usable live session only after the
read-only observation proves that provider work is no longer active. This is
a separate consuming sequence, not another
`WorkingStateRestorationMethod`.

`PreparedSettledSessionRestoration` owns two independently prepared bound
operations before provider work begins:

1. one exact provider-session reconciliation
2. one exact attachment for the same durable session binding

The second operation is either load with its own bounded replay or replay-free
resume. The reconciliation outcome cannot create, modify, or substitute its
binding, plan, request, cancellation, deadline, host, resource, access,
version, model, or provider-session authority. Adapter preparation must reject
any mismatch before the sequence exists.

The sequence consumes itself once. It always finishes reconciliation before
deciding whether attachment may start.

## Settled Eligibility

Attachment is eligible only for these validated reconciliation states:

- `Completed`
- `Failed`
- `Cancelled`
- `InactiveUnresolved`

Terminal states already require exact provider-turn attribution under
Contract 048. `InactiveUnresolved` may be exact-turn or provider-session
attributed; it authorizes attachment only because qualified route evidence
proved the session inactive. It does not settle the interrupted consumer turn.

These states never start attachment:

- `Active`
- `WaitingForProviderInput`
- `Unknown`

Waiting does not grant callback-answer authority. Unknown does not degrade to
inactive. Replay completeness, transcript shape, idle-looking prose, or a
terminal-looking replay item cannot change eligibility.

## Settled Sequence Outcomes

`SettledSessionRestorationOutcome` preserves one of two successful paths:

- `Observed(ProviderSessionReconciliationOutcome)` when the validated state is
  ineligible for attachment
- `Attached(SettledSessionAttachmentOutcome)` when attachment succeeds

`SettledSessionAttachmentOutcome` retains the complete reconciliation outcome
beside one distinct `SettledSessionAttachment`:

- `Loaded(LoadedSession)` preserves the attachment operation's bounded ordered
  replay and live handle
- `Resumed(InteractiveSessionHandle)` explicitly carries no replay

The first-phase replay and load replay remain separate snapshots. Swallowtail
does not merge, deduplicate, or promote either into consumer transcript truth.

`SettledSessionRestorationFailure` preserves failure phase:

- `Reconciliation(RuntimeFailure)` means no attachment operation started
- `Attachment { reconciliation, failure }` retains the successful complete
  reconciliation outcome beside the second-phase failure

An attachment failure does not erase or weaken observed provider truth. It
returns no live handle. The consumer may persist or present the reconciliation
outcome, then explicitly prepare a later action under current evidence.

## Settled Sequence Lifecycle

Reconciliation and attachment retain their own prebound cancellation and
deadline rules. Cancellation, deadline, cleanup failure, disconnect, stale
binding, or provider failure in phase one returns reconciliation failure and
starts no attachment. The same conditions in phase two return attachment
failure beside the completed reconciliation outcome.

The sequence adds no retry, prompt, callback answer, provider request,
cancellation of provider work, import, management, cleanup, child control,
route fallback, or credential fallback. It issues no attachment after a first-
phase failure or ineligible state.

The first production mappings are:

- Codex app-server reconciliation followed by bounded load/replay
- Durable owned OpenCode HTTP reconciliation followed by bounded load/replay.
  The prepared binding fixes the store generation and the exact attachment
  plan. Both phases use one isolated server under exclusive host store custody.
  Closing the live handle stops the server and preserves the store. Subsequent
  prompts use the owned gateway and its per-prompt budget.
  [OpenCode recovery ruling](042-harness-managed-recovery-and-active-turn-reattachment.md#opencode-http).

Attached OpenCode HTTP and imported external sessions remain observational.
An ephemeral owned session loses its isolated home on close.

## Conformance

Portable and route tests must prove:

- the facade reports its selected method before execution
- execution consumes the prepared facade
- reconciliation preserves its original exact outcome
- exact binding, plan, attachment, and route drift fail closed
- reconciliation failure cannot invoke load
- replacement reports provider-context loss and performs no prompt replay
- unsupported routes are not silently promoted
- both settled-sequence operations are fully prepared before provider work
- eligible state dispatches exactly one attachment after reconciliation
- active, waiting, and unknown state dispatch no attachment
- first-phase failure dispatches no attachment
- attachment failure preserves the complete reconciliation outcome and returns
  no handle
- loaded and resumed attachments retain distinct replay truth
