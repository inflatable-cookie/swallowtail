# Working-State Restoration

Use this facade when a consumer persisted an operation as active, lost its
runtime handle, and wants the strongest qualified route-local path back to a
usable state. New to the shared vocabulary? Read
[Key Concepts](key-concepts.md) first.

Do not choose between reconciliation and continuation recovery in the UI or
persistence layer. Restore the exact provider facade and route-specific input,
then call that adapter's `prepare_working_state_restoration`. Every supported
route returns `PreparedWorkingStateRestoration`:

```rust
let method = restoration.method();
let outcome = restoration.restore(host_services).await?;

match outcome {
    WorkingStateRestorationOutcome::SessionReconciled(observation) => {
        // Apply exact-turn or session-scoped provider truth.
    }
    WorkingStateRestorationOutcome::SessionReplaced(replaced) => {
        // Continue in a fresh usable session. Provider context from the lost
        // session is gone and the interrupted turn remains unresolved.
    }
}
```

The facade is consumed by `restore`. It cannot dispatch twice.

## Reconcile Then Attach A Settled Session

Codex app-server exposes a two-phase path for consumers that need a live
session after observation. First
prepare the ordinary session and reconciliation independently. Then consume
the prepared reconciliation through `prepare_settled_session_restoration`,
supplying the prepared session and a new attachment request id.

The returned `PreparedSettledSessionRestoration` always reconciles first. It
attaches only for `Completed`, `Failed`, `Cancelled`, or
`InactiveUnresolved`. `Active`, `WaitingForProviderInput`, and `Unknown`
return `SettledSessionRestorationOutcome::Observed` without issuing an
attachment request.

The route returns `SettledSessionAttachment::Loaded` with bounded ordered
replay. An attachment-phase failure retains the successful observation in
`SettledSessionRestorationFailure`.

Durable owned OpenCode HTTP returns the same two-phase facade. Prepare the
owned session for the exact store generation, then call its
`prepare_settled_session_restoration` with the retained binding, observation
bounds, and observation probe. The loaded handle continues through the
prepared host gateway. Attached OpenCode uses the observation-only facade.
[Durable owned sessions](opencode-attached-prepared-integration.md#durable-owned-sessions).

This path does not replace `prepare_working_state_restoration`. Use the common
facade for observation-only recovery across routes. Use the consuming
two-phase path only after the application has independently selected and
prepared one of these exact attachment-capable routes.

## Preparation

Codex app-server and OpenCode HTTP accept their ordinary reconciliation input.
A prepared generic ACP session accepts the interrupted consumer turn id and
opens a fresh session. The consumer persists the exact route identity and any
session binding that its prepared input requires.

| Method | Effect | Lost-operation truth |
| --- | --- | --- |
| `ProviderSessionReconciliation` | bounded read-only observation | exact turn or session-scoped |
| `FreshSessionReplacement` | new usable session | unresolved, with prior provider context lost |

## Failure

Method selection is fixed during preparation. A failed reconciliation returns
that failure. It never falls back to another route, retries the prompt, answers a callback, or cancels provider work.

Routes without a prepared interactive restoration mapping fail during
route-specific preparation. Do not infer stronger support from provider
family, durable retention, session import, or ordinary load support.
