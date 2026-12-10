# OpenCode HTTP Prepared Integration

`opencode.http` uses two prepared entries in `swallowtail-adapter-opencode`.
`prepare_opencode_attached` reads an approved external server and provides a
separate inactive-delete operation. `prepare_opencode_owned` launches the
frozen OpenCode 2.4.5 or 2.4.6 Darwin arm64 binary for prompting with explicit
`ProviderRecoveryPolicy::ManagedAllowed`. Both use `swallowtail.opencode.http`.

## Attached Inputs

Preparation requires:

- one configured-instance identity and revision
- one execution host and host-approved endpoint target
- one maintainer-supported delegated-auth access profile, credential
  reference, and access evidence
- one probe scope, cancellation control, and host-monotonic deadline

The access profile describes the selected host arrangement. Preparation does
not inspect OpenCode configuration, discover `OPENCODE_SERVER_PASSWORD`,
extract provider credentials, select an account, or inject an authentication
fallback.

Call `prepare_opencode_attached` with `OpenCodePreparationInput`,
`OpenCodePreparationProbe`, and the selected host services. Preparation
authorizes only the opaque endpoint target, acquires and releases one scoped
delegated credential lease, and observes exact `GET /api/info` output.
It performs no catalogue request, session creation, prompt, inference, or
attached-service lifecycle action.

The result retains external-attached ownership, ambient harness configuration,
the exact server binding and compatibility assessment, access provenance, and
the low-level driver escape hatch.

Operation plans additionally bind task, time, HTTP, credential, attachment,
and working-resource services as needed. Ambient access is not a sandbox or
host-containment claim.

## Version Posture

The attached route accepts exact OpenCode `2.4.5` and `2.4.6` on
`opencode.server`. Preparation binds the observed qualified version and the
host-approved endpoint. Operations recheck
`GET /api/info` before using the selected wire. The advertised server URLs
and filesystem paths grant no authority.

Every other version, newer ones included, fails preparation with
`swallowtail.opencode.version_unsupported`. There is no unverified-newer
opt-in; `allow_unverified_newer` on the management input changes nothing.
[Shipped qualification for 2.4.5](../research/504-opencode-http-2-4-5-qualification.md) and [2.4.6](../research/508-opencode-http-2-4-6-qualification.md).

## Session Open Failures

If a failed open finds that the server created a session under a different ID
than the requested private ID, it never deletes that session because it may
belong to someone else. The open failure carries a valid foreign ID as a typed
`RuntimeFailure::provider_session_ref()` value. Unsafe IDs are omitted. This
evidence grants no deletion authority; use the separately prepared inactive
delete operation when deletion is authorized.

See the [owned startup cleanup contract](../knowledge/contracts/042-harness-managed-recovery-and-active-turn-reattachment.md#opencode-http)
for cancellation, deadline expiry, and cleanup diagnostics.

## Catalogue

`prepare_catalogue` accepts a request identity and optional deadline. It reads
the attached server's default location. The route waits for the location's initial
plugin inventory before reading `/api/model` and `/api/model/default`.
It offers enabled chat models and verifies the default against that snapshot.

An OpenCode variant is native configuration. The shipped proof confirms an
exact configured variant applies its reasoning setting to the selected model
transport. The route exposes no portable reasoning selection.

## Owned Interactive Sessions

Prepare one new session with an `OpenCodeOwnedTarget` from the local host's
approved executable and private storage root. Supply the caller's working
resource, model route, startup deadline and cancellation control. The owned
access profile uses a host-approved Chat Completions origin and API-key lease.
Select `ManagedAllowed` and optionally pass a positive request maximum. The
default is three total provider requests per prompt, including the first
request and ordinary model steps after callbacks.

Target registration binds the exact version by executable digest. Launch
checks the private copy against the same pin, uses an isolated home, disables
project config discovery and title generation, and verifies the effective
configuration after plugin activation. A local network sandbox permits the
process to contact only the gateway. The gateway forwards to the approved
provider audience and holds the API key.

The earlier of the preparation and session deadlines bounds the whole open,
including the host's endpoint authorization, credential and working-resource
requests. The preparation cancellation control stops the same steps.

A session runs one turn at a time. A turn holds that slot until its handle or
the session closes. After its terminal outcome resolves, the next `start_turn`
also takes the slot, so closing a finished turn first is optional. A handle
that has lost the slot cannot touch the newer turn: a first
`cancellation().request()` fails with `swallowtail.opencode.v2.turn_released`
and sends no interrupt, and `close()` releases only its own resources. While an
interrupt is unanswered, `start_turn` fails with
`swallowtail.opencode.v2.turn_active`.

`ProviderObservation::ManagedRecovery` reports the gateway's request count
and the native next-retry timestamp. An excess request is refused before
forwarding and the turn settles as failed. Close joins the active turn and
gateway, stops the owned server and releases local access.

PNG input and permission or form exchanges are explicit session options.
By default the owned launch removes its isolated home on close.
[Exact retry evidence](../research/506-opencode-http-2-4-5-retry-queue.md).

### Durable Owned Sessions

Opt in on the exact Darwin arm64 2.4.5 or 2.4.6 artifact. On the execution
host, approve a private root for the configured instance with
`LocalProcessHostBuilder::approve_durable_store` and provision its
`DurableStoreIdentity` with `DurableStoreService::open`. Supply that root and
identity to `OpenCodeOwnedTarget::with_durable_store` before calling
`prepare_opencode_owned`. Keep the store root outside the working resource.

1. Open a session and export its `resume_binding()` under the prepared
   session plan. Keep the persisted binding with the exact store identity.
2. After losing the handle, prepare the same durable profile with that
   generation, resource, version, and gateway policy. Restore the persisted
   binding under the new plan with `SessionResumeBinding::restore_persisted`.
3. Use the session input for load's request ID and deadline. Pass the restored
   binding, model, interrupted turn and observation bounds in
   `OpenCodeSessionReconciliationInput`. Call
   `prepare_settled_session_restoration` on the owned prepared session with a
   separate observation probe, then consume the facade with `restore`.
4. An eligible settled result returns a live handle and a separate bounded
   load replay. Start a new turn explicitly on that handle. The same owned
   gateway enforces the prepared request limit for each new prompt.

The host holds exclusive store custody across observation, load, and the
life of the server. A predecessor holding the store blocks restoration.
Close stops the process and keeps the durable home. Deleting its generation
takes separately authorized host control.
[Host durable stores](../knowledge/contracts/010-execution-host-services-and-inputs.md#host-owned-durable-stores).

The durable profile offers settled load with replay. Replay-free resume,
active-turn detachment, and stream reattachment stay unavailable.

## External Session Catalogue And Import

`prepare_session_catalogue` derives a separate read-only, resource-scoped
catalogue plan. `OpenCodePreparedSessionCatalogue::list_sessions` uses only the
approved endpoint and resolved directory. It returns bounded candidates with
opaque references, titles, update times, activity state, and explicit import
availability. Pagination cursors remain bound to the exact catalogue plan.

`prepare_session_import` accepts only an available candidate from that
catalogue plus an explicit model route and the same working resource. Import
repeats the exact identity, lookup, directory, title, update-time, server
revision, root, archive, and idle-status checks before issuing a normal
`SessionResumeBinding`. Import and history remain available, but interactive
load and resume refuse under the attached admission policy.

Child, active, archived, changed, or missing sessions issue no import
binding. The catalogue cursor is bound to the logical plan and resolved
endpoint and directory.

The catalogue is not synchronization. A provider reference is not attachment
authority, and a consumer must not construct a binding from a raw OpenCode
session id. The consumer owns selection, persistence, duplicate handling, and
when to repeat discovery. Swallowtail never scans other projects or
directories and never starts, stops, or updates the attached server.

For restart continuity, move the issued binding to the session plan with
`binding.accepted_by(prepared_session.plan())`, export it with
`export_persisted(prepared_session.plan())` and store the opaque bytes with the
consumer thread. The binding as imported is frozen to the import plan and does
not export under the session plan. After restart, re-prepare the exact
OpenCode route and restore with `SessionResumeBinding::restore_persisted` using
that plan, working resource, and access policy. Compaction retains the same
OpenCode session identity. Invalid or drifted records fail before HTTP work and
must not trigger fresh-session fallback.

For an interrupted attached turn, build
`OpenCodeSessionReconciliationInput` with that exact binding, model, runtime
turn, optional provider turn, bounds, and deadline. Then call
`prepare_session_reconciliation` and `reconcile`. The read-only operation
classifies retained session state without prompting, aborting, answering a
callback, or granting attachment or management authority. The attached
entry exposes observation for settled, active, and ambiguous results.
Pass the exact inbox reference to attribute a terminal result. Without it,
reconciliation reports session-scoped observations. Imported bindings
stay observational even when an owned durable profile is configured.

For newest-first history browse without attaching a handle, build
`OpenCodeSessionHistoryInput` with that exact binding, model, history id,
page/cursor/snapshot bounds, and optional deadline. Then call
`prepare_session_history` and `page_history`. Older pages use
`older_page_request` plus `page`. The path walks session messages through the
same replay helper as reconciliation, slices portable pages in-process, and
uses read-only session and message operations. See
[Provider Session History Pages](provider-session-history.md).

## Structured Run

Both qualified versions lack inline JSON Schema input and schema retry control.
Structured-run preparation fails before dispatch. The limitation is reopened
when a shipped API provides the required input.
[Research 508](../research/508-opencode-http-2-4-6-qualification.md#structured-run-provider-limitation).

## Delete, Failures, And Unsupported Capabilities

Use an exact external session management binding with
`prepare_delete_session`; a raw OpenCode session
ID cannot authorize deletion. The typed effect reports provider-data deletion
with provider-defined descendant scope. Unknown, active, drifted,
cross-instance, and cross-resource bindings fail closed.

Handle failures through portable classification and retain the exact
`swallowtail.opencode.*` diagnostic for support. Do not parse HTTP bodies, SSE
frames, server logs, question text, permission display, or provider prose to
infer retry, auth, terminal, or cleanup truth.

The prepared route exposes no archive, restore, native session close, external
search, consumer-tool exchange, output-token limit, billed-cost evidence or
public subagent control. New claims
require an exact server surface, qualified release evidence, prepared-plan and
access binding, bounded fixtures, lifecycle tests, and route-matrix coverage.

## Transport Separation

OpenCode HTTP/SSE is a provider-specific harness interface. It is not ACP.
`swallowtail-transport-acp-remote` remains a separate explicit transport for
provider adapters that implement ACP over a selected HTTP/SSE or WebSocket
endpoint. Neither route probes, upgrades, falls back to, or recovers through
the other.

`plan`, `request`, `evidence`, `server`, `low_level_driver`, and `into_parts`
remain available for inspection and advanced use.

See the compile-tested
[`prepared_opencode_attached` example](../../crates/swallowtail-adapter-opencode/examples/prepared_opencode_attached.rs).

## Deterministic Validation

```sh
effigy validate:current-opencode-http
effigy check:examples
```

The unit suite uses fakes. The shipped-artifact proof runs the digest-checked
Darwin arm64 executable with an isolated home and a loopback-only model.

```sh
SWALLOWTAIL_OPENCODE_V2_EXECUTABLE=/path/to/extracted/opencode \
  effigy validate:opencode-http-v2-shipped
```
