# Provider Session Catalogue And Explicit Import

Use this flow when a consumer wants to browse harness-origin sessions under one
approved working resource, import one explicitly and read it. Where the route
admits load and resume, the consumer can also replay and continue it.
Swallowtail does not synchronize harness and consumer databases.
New to the shared vocabulary? Read [Key Concepts](key-concepts.md) first.

## Supported Routes

The [route matrix](provider-route-matrix.md) owns the classification. Only
`codex.app-server` has the complete production profile:

| Route | Catalogue | Import | Replay | Continue |
| --- | --- | --- | --- | --- |
| `codex.app-server` | prepared cwd-scoped thread catalogue | read-before-bind exact revalidation | ordinary `load_session` | ordinary `resume_session` |
| `opencode.http` | prepared directory-scoped v2 HTTP catalogue | identity, lookup, and activity revalidation | history pages only; no `load_session` | not admitted |

An imported `opencode.http` binding grants history and reconciliation.
Durable owned restoration applies to sessions created under the owned
profile and its exact store generation.
[OpenCode prepared integration](opencode-attached-prepared-integration.md#durable-owned-sessions).

Another transport from the same provider does not inherit support. In
particular, Codex exec does not become an import route, and generic ACP routes
such as `kimi-code.acp` map no catalogue, load or resume.

## Prepared Flow

1. Prepare one adapter integration with explicit host, target, access, and
   exact version evidence.
2. Prepare one `ProviderSessionCatalogue` operation with an opaque catalogue
   id, one working resource, portable page/traversal/content bounds, and an
   optional deadline.
3. Call `list_sessions`. Follow only cursors created by that prepared
   catalogue. Treat every candidate as display evidence, not authority.
4. Let the consumer select one candidate whose import availability is
   `Available`.
5. Prepare the route-specific import operation with that catalogue, that
   candidate, an explicit future model route, the same working resource, and
   the intended session policy.
6. Call `import_session`. A changed, missing, active, archived, incompatible,
   cross-resource, cross-host, or cross-version candidate returns no binding.

Steps 7 to 9 apply to `codex.app-server`:

7. Pass the returned ordinary `SessionResumeBinding` to the matching prepared
   session's `load_session` for bounded ordered replay.
8. After the consumer persists its local projection, export the loaded
   handle's `resume_binding()` with
   `export_persisted(prepared_session.plan())` and store the returned opaque
   bytes with the local thread mapping. The imported binding itself is frozen
   to the import plan, so it does not export under the session plan.
9. Continue through the loaded handle or call `resume_session` when replay is
   not needed.

On `opencode.http`, pass the imported binding to `prepare_session_history` for
[history pages](provider-session-history.md) or to
`prepare_session_reconciliation`. To keep it across restarts, move it to the
session plan with `binding.accepted_by(prepared_session.plan())` and export that.

After a consumer restart, parse the stored bytes with
`PersistedSessionResumeBinding::from_bytes`, then call
`SessionResumeBinding::restore_persisted` with the newly prepared exact plan,
working resource, and access policy. Pass only the restored binding on. A
malformed, corrupted, unsupported, or drifted record is a closed failure:
refresh or re-import explicitly. Never fall back to creating a new provider
session for the same local thread.

The route-specific, compile-tested prepared examples are:

- [Codex browse, import, and load](../../crates/swallowtail-adapter-codex/examples/prepared_discovery.rs)
- [OpenCode browse, import, and history pages](../../crates/swallowtail-adapter-opencode/examples/prepared_opencode_attached.rs)

## Consumer Boundary

The consumer owns:

- refresh timing and user selection
- local thread creation, title, persistence, and provider-binding mapping
- atomic storage of the local thread mapping and opaque persisted binding
- replay/event deduplication and duplicate-import policy
- unsupported, stale, incomplete-history, and reauthorization presentation
- authorization for any later provider-session management action

Swallowtail owns bounded observation, exact revalidation, the imported binding,
ordered replay transport, continuation transport, diagnostics, cancellation,
deadlines, and joined cleanup.

Never construct a binding from a copied session id. Never widen a catalogue
from one working resource to an account, state root, project set, or filesystem
scan. Never treat import as archive, delete, locking, active-writer detection,
or automatic synchronization.

## Operation Separation

| Operation | Result | Does not imply |
| --- | --- | --- |
| catalogue | bounded candidates and optional cursor | attachment authority |
| import | one exact route-bound resume binding | history replay or provider mutation |
| load | bounded replay plus ready handle | background synchronization |
| resume | ready handle without replay | local persistence |
| provider management | route-specific archive, restore, or delete result | import, consumer deletion, or UI policy |

Discovery-only and attachment-only routes remain visible as partial rather
than being flattened into support. See the provider route matrix for their
exact promotion gates.

Nucleus adoption should follow the bounded
[external-thread import handoff](../releases/0.1.0-nucleus-provider-session-import-handoff.md).
It defines the binding map, replay-to-live boundary, duplicate and restart
posture, deterministic fixtures, and unsupported-route UX without moving
consumer persistence into Swallowtail.
