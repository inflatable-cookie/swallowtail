# Provider Operation Reconciliation

Use this path when a consumer persisted a turn as active, then lost its
Swallowtail runtime handle through process exit or crash. New to the shared
vocabulary? Read [Key Concepts](key-concepts.md) first.

Do not send another prompt first. Do not import the session again. Do not infer
completion from an idle provider session.

## Consumer Sequence

1. Persist the consumer `RuntimeTurnId` and
   `PersistedSessionResumeBinding` before provider dispatch can be forgotten.
2. On restart, prepare the same route and restore the binding against the
   ordinary matching session plan.
3. If the prepared route advertises `ProviderSessionReconciliation`, prepare a
   bounded reconciliation request for that binding and runtime turn.
4. Replace the consumer's provider-history snapshot only when the returned
   replay is complete. Merge conservatively when it is incomplete.
5. Interpret state with its attribution:
   - exact provider turn plus terminal state is provider terminal evidence
   - session-scoped `Active` means provider work still exists
   - session-scoped `InactiveUnresolved` stops live presentation but proves no
     terminal class
   - `Unknown` keeps uncertainty visible
6. Use a separately qualified reattachment or cancellation operation if the
   operator chooses control. Reconciliation itself exposes none.

For a settled session, Codex app-server can compose reconciliation with a
separately prepared load through `prepare_settled_session_restoration`. The
load starts only after the observation proves the session settled. OpenCode
HTTP admits no load, so its attachment phase fails and only the observation
remains. See [working-state restoration](working-state-restoration.md).

## OpenCode

`OpenCodePreparedIntegration::prepare_session_reconciliation` accepts
`OpenCodeSessionReconciliationInput`. The input carries:

- a new request id for the observation
- the same explicit `OpenCodeModelSelection`
- the restored `SessionResumeBinding`
- the original consumer `RuntimeTurnId`
- `ProviderSessionReconciliationBounds`
- an optional deadline

Call `OpenCodePreparedSessionReconciliation::reconcile`. Supply the turn
handle's `provider_turn_ref()` with `with_provider_turn_ref` to enable exact
terminal attribution. The route checks the latest delivered user message,
the idle record, and the stable session snapshot. Without an exact
reference, the result is session-scoped.

## Codex App-Server

`CodexPreparedIntegration::prepare_session_reconciliation` accepts
`CodexSessionReconciliationInput`. Supply the exact `TurnRef` exposed by the
original turn handle when it was persisted. The result then uses
`ExactProviderTurn` attribution and can report provider terminal truth. If the
provider turn reference was not captured, the same operation remains
session-scoped and cannot report a terminal state.

The driver performs one exact `thread/read` with turns included. Missing exact
turns fail closed. It sends no turn start, interrupt, thread resume, archive,
restore, or delete request.

## Route Availability

`codex.app-server` and `opencode.http` implement session reconciliation. Use the
selected prepared facade to determine the exact qualified behavior.

## Example And Validation

The [working-state restoration guide](working-state-restoration.md)
shows the prepared facade and its outcome match with an inline example.

Validate without provider work:

```sh
effigy check:examples
effigy qa:docs
```

Live reconciliation and cleanup against provider state remain separately
operator-gated probes, never deterministic acceptance.
