# Connection Lifecycle

Use this flow to list addable routes, admit a configured instance, collect or
skip credentials, refresh readiness, and then reuse the existing prepared
facade. New to the shared vocabulary? Read [Key Concepts](key-concepts.md)
first.

Swallowtail stays a library. It does not become a connection server, UI,
router, secret store, or login client. Consumers assemble catalogs, own
persistence, UI, and selection policy, and keep secret bytes on the host.

## Route Applicability

Five production routes currently export an `AddableRouteDescriptor`:

| Route | Topology | Host service for Available | Credential |
| --- | --- | --- | --- |
| `codex.app-server` | installed | Process | none; cached local ChatGPT login |
| `claude-agent.acp` | installed | Process | none; inherited local Claude subscription |
| `claude-agent.sdk` | installed | Process and Credential | secret delegated subscription field `delegated_subscription`; `Unsupported` on Windows, where retained descendant-tree ownership cannot be proved |
| `pi.sdk-sidecar` | installed | Process and Credential | secret delegated harness credential field `harness_credential` |

Topology grouping is hosted / installed / local-runtime. It is not
`ExecutionLayer` and must not be collapsed onto harness versus direct
inference.

Every other production route, including `codex.exec` and `openai-compatible.chat`,
stays on the [prepared-facade](provider-selection-and-preparation.md) path.
Absence of a descriptor means that adapter was not linked, not that the
route is unsupported. Hosted interactive OAuth is not a realized consumer
path.

## Ordering

1. Assemble `AddableRouteCatalog` from adapter-local descriptors.
2. `admit_instance` writes an `AdmittedInstanceRecord` through the store.
3. Collect a `CredentialRef` where the descriptor advertises a field, or skip
   credentials where it does not.
4. `refresh_readiness` writes host-supplied `AccessStatus`. Optionally
   `observe_authenticated_subject`.
5. Build the route-local `*PreparationInput::from_admitted` from the admitted
   record and call the existing `prepare_*` entry.
6. Assemble the Contract 047 snapshot from prepared evidence and project
   `apply_stored_model_presentation_overlay`.

Preparation stays after admission. Enablement is not 047 `Ready` /
`NotReady`. Overlay copies readiness and cannot change it.

## Assemble The Catalog

Call the adapter-local constructor with the same `HostServices` the later
prepare will use:

- `codex_app_server_addable_route_descriptor`
- `claude_agent_acp_addable_route_descriptor`
- `pi_sdk_sidecar_addable_route_descriptor`

Then `AddableRouteCatalog::from_descriptors`. There is no umbrella registry
and no runtime inventory of every production route. Duplicate route ids fail
closed.

A descriptor names driver identity, topology, availability, credential-field
descriptors, config-field descriptors, and advertised `SignInAction` values.
`SignInAction` is an advertisement, not permission to execute. Listing
addable routes does not authenticate, persist, or prepare.

Availability:

- `Available` — the route can be admitted on this host
- `Unavailable(Install | Runtime | HostService)` — the descriptor can name
  what is missing
- `Unsupported` — the adapter will not offer that route on this host

A Contract 008 discovered candidate is not an addable-route row and cannot
be admitted.

## Admit An Instance

`InstanceAdmissionRequest` takes a consumer-owned `ConfiguredInstanceId`,
`IntegrationFamilyId`, and addable-route id. Optional opaque
`CredentialRef` and `ConfigFieldRef` values, `InstanceEnablement`, and an
`InstanceLabel` may be supplied. Several instances of one family remain
distinct ids.

`admit_instance` requires the route to be in the catalog and `Available`.
Unknown credential or config field ids fail closed. Admission does not
prepare, select a model, or change 047 readiness.

Config-field descriptors are `BinaryPath`, `ApiEndpoint`, or `Environment`.
Values stay host-private behind `ConfigFieldRef`. Public records do not
carry paths, URLs, or env bodies.

## Credentials And Sign-In

A credential field has a label and a secret or public visibility. The host
stores credential values and passes opaque `CredentialRef` records.

The library-owned loop is `start_sign_in`, `poll_sign_in`,
`submit_sign_in_credential_field`, `complete_sign_in`, `cancel_sign_in`.
Attach an access-profile lookup with `SignInStartRequest::with_credential_authority`.
It must report the actual profile for each scoped credential reference.
See [Contract 057](../knowledge/contracts/057-route-readiness-and-connection-admission.md#sign-in-loop)
for the authority checks.

Both completion paths and synchronous cancellation return the session with
their failure. When synchronous host cleanup is pending, pass the returned
session to the async variant to finish the release or process stop.
API-key collection writes opaque refs and does not need URL-open, loopback,
or device-code ports. Presence of a port does not start sign-in. Missing
ports fail the loop that requires them.

Codex app-server and Claude Agent ACP advertise no credential field. Do not extract ChatGPT tokens or Claude
keychain bytes, or invent a local-runtime secret.

Hosted interactive OAuth through URL-open and loopback is not a realized
consumer path. It is parked until a named production route requires that
loop. Do not treat Claude subscription or Codex ChatGPT cached login as
that path.

## Store Port

`ConnectionLifecycleStore` holds admitted instance records, secret
references, enablement, optional labels, and overlay markers. It never
requires raw secrets.

`MemoryConnectionLifecycleStore` and `JsonFileConnectionLifecycleStore` are
optional host-local adapters for tests and small apps. Consumers may supply
SQLite, keychain-backed, or product stores under consumer authority.

Share one JSON store handle per document on a host-controlled local
filesystem. Opening a second handle, including from another process,
returns `swallowtail.connection_lifecycle.json_writer_in_use` until the
first closes. Keep the sibling `.<name>.lock` and `.<name>.tmp` paths
reserved for the store. The lock file may remain after close.

A write commits when the synced staging file is renamed over the document.
Failures before rename leave the prior state in place. On Unix the store
then syncs the containing directory. If that sync fails, the store returns
`swallowtail.connection_lifecycle.json_durability_unconfirmed`. The new
state is visible in the handle and on disk, and its survival across a crash
is uncertain. The open handle uses that committed state for subsequent writes.

Enablement is a host preference. A disabled instance may still be 047
`Ready`. An enabled instance may be `NotReady`.

## Refresh, Subject, And Updates

`refresh_readiness` writes host-supplied `AccessStatus` onto one admitted
record: credential, entitlement, endpoint authorization, runtime readiness,
and support authority. It does not invent an aggregate ready boolean, probe
unrelated instances, or write enablement. After refresh, the consumer
replaces the 047 snapshot. Refresh is not a watcher inside 047.

`observe_authenticated_subject` is optional, redacted by default, and is
not stored on the admitted record or a 047 snapshot. Adapters report only
what the provider discloses. Realized addable routes report `Absent`. The
subject is never a configured-instance id, never a 047 selection field,
never a default diagnostic, and never a routing key.

`observe_instance_update` reuses a Contract 029 claim and optional Contract
032 installed-executable observation. It does not install, upgrade,
authenticate, or admit. Codex app-server can reuse `codex_app_server_claim`
plus a prepared 032 observation. Claude Agent ACP reuses
`claude_agent_acp_claim` the same way.

## Overlay And Prepared Handoff

`apply_stored_model_presentation_overlay` projects hide, ordinal,
consumer-default, and favourite markers onto one bound 047 catalogue
result. Markers key to exact configured-instance and model ids. When a
row reports a provider id, the marker must match that provider id. When a
row omits a provider id, the marker keys instance plus model and must not
invent a provider id. Provider
catalogue defaults stay distinct from the consumer-default marker.
Unknown models and cross-instance markers fail closed. Overlay copies
`Ready` / `NotReady` and cannot make `NotReady` selectable.

Build the route-local preparation input from the admitted record. Each
constructor selects the exact route fields, retypes their opaque references for
the adapter's host service, and leaves resolution to that host boundary:

- `CodexPreparationInput::from_admitted` then `prepare_codex` with
  `CodexPreparedDriver::AppServer`
- `ClaudeAgentPreparationInput::from_admitted` then `prepare_claude_agent`
- `PiSdkSidecarSessionPreparation::from_admitted` then
  `prepare_pi_sdk_sidecar_session`; the admitted launch recipe, environment,
  and credential references stay opaque

Stored `ConfigFieldRef` values feed only this exact route-local handoff; their
path, URL, or environment body never enters a portable record or diagnostic.
After prepare, continue through the route guide and
[provider selection](provider-selection-and-preparation.md).

## Consumer Responsibilities

Consumers:

- link the adapters they want and assemble the catalog
- own persistence, UI chrome, accent color, and selection policy
- keep secret bytes, paths, URLs, and env bodies on the host
- replace 047 snapshots after refresh rather than mutating them
- map a selected catalogue record back to the original prepared adapter value

Forbidden inferences:

- Swallowtail is not a server, router, fallback, or login client
- enablement is not readiness
- overlay is not a catalogue and does not change selection readiness
- subject is not an instance id or routing key
- a discovered candidate is not an addable row
- admission authority is specific to each exported descriptor

## Failures

Catalog, admission, sign-in, refresh, subject, overlay, and store failures
carry a redacted `SafeDiagnostic`. Use
[portable failure handling](portable-failure-handling.md). Do not parse
secret bytes, endpoint URLs, ChatGPT tokens, or provider prose in consumer
code. Terminal, cancellation, and cleanup remain on the prepared operation
after this handoff; this facade does not start a session.

## Examples And Validation

Compile-tested Contract 057 examples:

- [Codex app-server](../../crates/swallowtail-adapter-codex/examples/connection_lifecycle.rs)

Realized addable-route sequences:

- [Codex app-server](codex-prepared-integration.md); `codex.exec` is not
  addable
- [Claude Agent ACP](generic-acp-prepared-integration.md#claude-agent-claude-agentacp);
  `claude-code.headless` and `claude-code.response-only` are not addable

Those route guides keep their existing prepared-facade examples as the
canonical route-map examples.

Deterministic acceptance:

```sh
effigy check:examples
effigy qa:guides
effigy qa:docs
```
