# Codex Prepared Integration

Use the prepared facade for normal Codex integration. Use the low-level drivers
when an application needs a profile the facade does not provide.
New to the shared vocabulary? Read [Key Concepts](key-concepts.md).

## Choose A Route

Both routes are in `swallowtail-adapter-codex`; selection is explicit through
`CodexPreparedDriver`.

| Route | Driver ID and transport | Choose it for | Reject it when |
| --- | --- | --- | --- |
| `codex.exec` | `swallowtail.codex.exec`; structured CLI JSONL over stdio | one bounded structured run, optional reasoning, optional adapter-local model verbosity, one image, JSON Schema output, or host-approved search | the application needs a reusable session, callbacks, discovery/import, reconciliation, or management |
| `codex.app-server` | `swallowtail.codex.app-server`; app-server JSONL RPC over stdio | model and thread catalogues, interactive sessions, tools, questions, plan mode, load/resume, newest-first history pages, reconciliation, or inactive-thread management | the application needs exec-only attachments, structured output, or external search |

There is no fallback between the drivers. A capability on one branch does not
belong to the other.

## Add The App-Server Connection

Only `codex.app-server` currently exports an addable descriptor.
`codex.exec` stays on the prepared-facade path below. Topology is
**installed**. It is not `ExecutionLayer`. Follow
[connection lifecycle](connection-lifecycle.md) before `prepare_codex`.

1. Assemble `AddableRouteCatalog` from
   `codex_app_server_addable_route_descriptor`. The row is `Available` when
   the host exposes the Process service; otherwise
   `Unavailable(HostService)`. Discovery of the executable stays Contract
   008 on the selected driver.
2. `admit_instance` writes the configured instance with opaque config refs
   for `binary_path` and `environment`. Admission does not prepare.
3. There is no credential field. ChatGPT access is cached local login.
   Swallowtail does not extract tokens, open a URL, or run hosted OAuth.
4. `refresh_readiness` writes host-supplied `AccessStatus`. Enablement stays
   independent of 047 `Ready` / `NotReady`.
5. `observe_authenticated_subject` is `Absent`.
6. `observe_instance_update` reuses `codex_app_server_claim` and optional
   Contract 032 installed-executable observation.
7. Codex catalogue rows omit `provider_id`. Overlay keys instance plus
   model. Do not invent a catalogue provider id.
8. Build `CodexPreparationInput::from_admitted` from the admitted record, then
   call `prepare_codex` with its fixed `CodexPreparedDriver::AppServer` path.
   The constructor selects the stored `binary_path` and `environment` refs;
   the host resolves them during Contract 008 discovery.

The compile-tested
[`connection_lifecycle` example](../../crates/swallowtail-adapter-codex/examples/connection_lifecycle.rs)
shows catalog through prepare for `codex.app-server`. The canonical
route-map example remains
[`prepared_discovery`](../../crates/swallowtail-adapter-codex/examples/prepared_discovery.rs).

## Operator Prerequisites

The admitted record supplies the opaque binary-path and environment refs.
Preparation resolves them on the selected execution host, then requires the
configured-instance revision, caller-selected access profile, matching
observed or asserted access evidence, and the task, process, time, credential,
working-resource, and attachment services required by the chosen plan. Local
ChatGPT subscription access uses approved local login state without a
credential lease; API-key and enterprise access remain separate explicit
profiles.

Swallowtail does not install Codex, search `PATH`, log in, choose a model,
select billing, read an auth store, or infer a writable workspace. Exec admits
`0.80.0..=0.81.0`, `0.84.0..=0.107.0`, `0.110.0..=0.155.1`, and
`0.156.0..=0.174.0`; support is deprecated through `0.121.0` and maintained
from `0.122.0`. App-server admits
`0.80.0..=0.81.0`, `0.84.0..=0.107.0`, `0.110.0..=0.130.0`,
`0.131.0..=0.155.1`, `0.156.0..=0.156.1`, `0.157.0..=0.157.1`, `0.158.0`,
and `0.159.0..=0.179.0`; `0.131.0..=0.155.1` retains its maintained status,
`0.156.0..=0.158.0` is deprecated, and `0.159.0..=0.179.0` is maintained.
Earlier supported statuses remain unchanged. Exact feature milestones remain
narrower.
Unpublished `0.149.2`, `0.150.2`, `0.151.1`, `0.152.2`, `0.154.1`, and
`0.155.2` stay incompatible. The tag-only `0.177.2` is excluded from
app-server, thread catalogue, and lifecycle qualification. Later stable versions may remain visible
`UnverifiedNewer` without gaining capabilities.

Exec is qualified through `0.174.0` on the existing
`codex.exec.jsonl-v1` behavior revision. The projectless trust change is
accepted: upstream may skip automatic persisted project trust, and Swallowtail
does not recreate it. System and macOS MDM `application.network` allowlists
remain authoritative and may deny model or search destinations; the adapter
does not set `ignore_managed_requirements` or weaken those rules. The 0.156.0
additive search results remain ignored while query progress is preserved. The
unpublished `0.155.2` point stays a gap. Research 487 closes the Research 463
Linux `bwrap` provenance gate via trusted Sigstore TUF verification (Fulcio CA
chain, trusted Rekor SET key, OIDC extensions) and embedded
`CODEX_BWRAP_SHA256`, classifies the `0.166.0` administrator-enrolled
`[config_server]` managed-configuration path (system/MDM `requirements.toml`
only, identity-matched startup cache, endpoint-restricted bootstrap policy,
non-interactive OAuth, embedded-server retention across auth updates,
`0.166.0`–`0.167.2` first-turn effective-config provider revalidation reverted
to managed-only from `0.168.0`, fail-closed startup/turn refusal), keeps the
`0.165.0`–`0.171.0` ledger, and extends it through `0.172.0`–`0.174.0`
(Research 502). The extension keeps the selected one-shot path unchanged while
rechecking every bwrap bundle, deferring failed config-server discovery to later
reads, and accepting only host/MDM `gateway` shorthand. The exec and
app-server claims stay separate (exec `0.174.1` is `UnverifiedNewer`). Research 452
and Research 410 remain the earlier `0.164.0` and `0.161.0` records.

App-server is qualified through `0.179.0` on
`codex.app-server.v2.protected-aws-workspace-roots`. Research 513 covers the
nine published hops after Research 502, including the Linux `bwrap`
provenance and the offline stdio lifecycle proof. The lifecycle claim keeps
`0.140.0..=0.165.0` on the strict descendant hard-delete revision and
`0.166.0..=0.179.0` on the best-effort descendant restore revision
(`Restore` guarantees `TargetOnly`). App-server `0.179.1` is the
synthetic `UnverifiedNewer` point. The `0.174.0` external-attached-child
delete preflight still refuses a root-only delete before effect and keeps
`ProviderDefinedDescendants` as the affected scope.

The app-server sends one host-approved writable root, keeps read-only defaults,
and sends no trust, config, permission, proxy, Windows sandbox, or
application-network override. Codex-managed policy remains authoritative:
projectless starts skip automatic persisted trust; path aliases and linked
`.git` data stay within the approved root with linked `.git` read-only; an
existing top-level `.aws` directory is read-only from `0.159.0`; managed
provider checks, fail-closed permission materialization, safe bootstrap GET
proxy fallback, explicit ambient MxC, and `application.network` remain subject
to the exact selected policy semantics frozen in Research 388. MxC qualification
makes no Windows runtime-isolation claim. `networkAccess=false` continues to
bound tool traffic independently from `application.network` provider/API
traffic. The `.aws` read-only limitation narrows workspace writes and remains
a separate Contract 036 patch-compatibility gate for v0.5.2.

## Normal Flow

1. The consumer selects the Codex driver: app-server or structured exec.
2. The execution host approves one exact executable and returns an opaque
   `InstalledExecutableTarget`.
3. The consumer supplies its stable instance identity, host identity, saved
   environment reference, access profile, and separate observed or explicitly
   asserted access evidence.
4. `prepare_codex` probes that exact target, classifies its installed version,
   and returns one `CodexPreparedIntegration`.
5. The consumer selects one named operation profile and inspects its evidence,
   plan, and request.
6. The prepared profile invokes its matching typed operation with services
   from the same authoritative host. That method delegates to the existing
   low-level driver.

The compile-tested
[`prepared_discovery` example](../../crates/swallowtail-adapter-codex/examples/prepared_discovery.rs)
shows the public constructors.

Local hosts can approve the target and compose joined services together:

```rust
let (builder, target) = LocalProcessHost::builder(limits)
    .approve_installed_executable(executable_ref, codex_axis, executable_path);
let local = builder.build_services(execution_host_id.clone());
let services = local.services();
```

Pass `services.clone()` to `prepare_codex` when the same service set will
execute the resulting profile. The facade never searches `PATH`, chooses a
credential, or changes host topology.

Custom process services implementing prepared Codex support must provide
the [executable binding](../knowledge/contracts/037-prepared-consumer-integration.md#version-and-compatibility)
used by discovery and dispatch.

When a caller already has an explicit timeout duration, the local composition
can derive the corresponding monotonic deadline without choosing that
duration:

```rust
let deadline = local.deadline_after(Duration::from_secs(15));
```

## Access Profiles

For provider-supported Codex access through a cached ChatGPT login, use
`codex_chatgpt_subscription_access_profile(profile_id)`. It encodes only the
fixed route facts: interactive OAuth, subscription allowance, the `codex`
audience, provider support, and no credential reference.

The helper does not inspect local login state, discover credentials, assert
readiness, or create `AccessStatus`. Supply observed or explicitly asserted
status separately through `PreparedAccessEvidence`. Its profile id must match
the chosen profile.

API-key login and enterprise access tokens remain separate explicit profiles.
The ChatGPT helper does not authorize the public OpenAI API or substitute one
billing route for another. See the compile-tested example for the profile and
status composition.

## Native Trusted Project

Choose `prepare_trusted_project_session(input, approval)` on the exact
qualified **0.179.0** app-server with local unauthenticated access, or
explicitly opt into `prepare_signed_in_trusted_project_session(input, approval)`
with `codex_chatgpt_subscription_access_profile` for an existing first-party
Codex-managed ChatGPT login and a read-write project. For a signed-in
read-only project, select
`prepare_signed_in_read_only_trusted_project_session(input)` with the same
access profile and a host-approved read-only filesystem lease. Startup
requires unmasked account and auth-status observations from Codex (plus
first-party `config/read` provider/endpoint
checks on the signed-in path, rechecked before open, resume, and every turn
dispatch). Approve a stable canonical checkout through the host's
working-resource service. Review user, project and managed settings, including
hooks, native extensions and command rules, before launch. Codex uses its own
project instructions and skills in that checkout. The expanded plan records
ambient configuration and host authority. [Native posture and evidence](../knowledge/operations/codex-trusted-project.md)

For the signed-in read-only posture, the launch must report
`sandbox_mode = "read-only"`, `approval_policy = "never"`, and disabled
`web_search`. Use a launch with hooks, apps, plugins, remote plugins, shell
snapshots, Code Mode, permission escalation features and MCP servers disabled.
Leave login shells and experimental runner overrides disabled, use the user
reviewer or the default, and leave custom permission profiles, automatic
review, alternate execution hosts, interactive computer tools, notifications,
additional writable roots and tool network exceptions unconfigured. The
adapter checks these settings again before each turn and
rejects callbacks that ask to write, escalate or invoke a consumer tool.
Native allow rules and other ambient execution paths must already be ruled
out by the host. Keep the selection unavailable for unreviewed launches.
The policy echo describes Codex's configured sandbox. Filesystem
containment requires independent host evidence. [Read-only project contract](../knowledge/operations/codex-trusted-project.md#explicit-signed-in-read-only-project)

On the ordinary signed-in path, `open_session` and `resume_session` return
`CodexSignedInTrustedProjectSessionHandle`. Inspect `auth_evidence()`
(`CodexSignedInAuthEvidence`) before any prompt: it surfaces redacted
attachment-bound observations (host, instance, profile, working resource,
SHA-256 account/workspace fingerprint, observed plan, and effective provider)
and explicitly reports `account_continuity_verified() == false`,
`proves_entitlement_or_execution() == false`, and
`effective_metering() == EntitlementMetering::Unknown`. Resume requires both
the exact `SessionResumeBinding` and the expected `CodexAccountFingerprint`.
Any observable config, auth, account, workspace, root, or model drift before
open, resume, or dispatch — or `account/updated` / `model/rerouted` while a
turn or approval is pending — fails closed and expires pending grants.

The read-only posture fixes `ProviderApprovalPolicy::Never`. For an Allow
edits selection with initial local command callbacks, pass
`ProviderApprovalPolicy::ConsumerMediated` to the read-write preparation and
match callbacks through
`codex_native_command_approval_extension()`. Display the command as
provider-supplied text alongside the checkout and the ambient authority
disclosure. Use only a decision offered in the callback, referencing
`CODEX_NATIVE_COMMAND_DECISION_ACCEPT`,
`CODEX_NATIVE_COMMAND_DECISION_DECLINE`, or
`CODEX_NATIVE_COMMAND_DECISION_CANCEL` in `{"decision": ...}` as
`CallbackResult::Success` for that live request instead of copying protocol
literals. These public items cover initial local command decisions only, not
general per-command prompting or privilege escalation. They preserve wire
behavior and leave `codex_provider_request_extensions()` and the bounded
workspace profile unchanged. Native policy can execute a command or edit without
issuing a callback.

Render provisional output until terminal settlement. Retain the handle's
resume binding and use the same prepared posture and stable host resource
for replay-free resume. Each pending decision expires on resolution, turn
close, drift, or cancellation. The stricter verified ChatGPT route remains on
the separate credential-free preflight (`preflight_chatgpt_model`), which
still reports MP-06 `Unverified` with zero thread or turn effects. [Consumer example](../../crates/swallowtail-adapter-codex/examples/prepared_discovery.rs)

### Inspect Native Instructions And Skills

On Unix hosts, both signed-in modes can show which project context Codex
found. Call `discover_native_context(request, services)` on the attached
handle, before a prompt or between turns. Nothing runs unless you call it.

1. Build a `CodexNativeDiscoveryRequest` with a deadline.
2. Name each skill to verify with `with_skill(name, references)`. References
   are files inside that skill's directory.
3. Pass the session's host services, including its working-resource I/O
   service. This approves bounded reads of the root instruction file and the
   named skill files.

`CodexNativeDiscoveryEvidence` returns checkout-relative instruction files,
the named skills that are enabled, and a count of other listed skills. Show
it as what Codex discovered. `outside_instruction_source_observed()` reports
only that Codex also listed one leading instruction file outside the
checkout; its path and any attribution to the user stay withheld.
`model_invocation_verified()` is always `false`, and `auth_evidence()` still
owns the separate account unknowns.

Call `revalidate_native_context` before relying on earlier evidence. Discover
again after a refusal or a resume. A refused call returns no partial result
and leaves the session open. Codes start with
`swallowtail.codex.workspace_discovery.`; account drift keeps its
`swallowtail.codex.preflight.` code.

| Code suffix | What to do |
| --- | --- |
| `trust` | Have the user trust this exact checkout path in Codex |
| `instructions` | Reopen the session. Its loaded files no longer match the checkout |
| `skill_missing`, `skill_disabled`, `skill_ambiguous`, `skill_foreign` | Fix the skill in the checkout or Codex, or stop selecting it |
| `skill_metadata` | Stop selecting the skill. Its extra metadata is not supported |
| `stale` | Discover again |
| `turn_active` | Wait for the turn to settle |
| `config`, `list`, `path`, `deadline` | Treat the evidence as unavailable |

Discovery covers the checkout root. Nested `AGENTS.override.md` files are not
reported. [Checks and limits](../knowledge/operations/codex-trusted-project.md#opt-in-instruction-and-skill-discovery-evidence)

## Opt In To Strict Turn Observation

On the exact qualified local `codex.app-server` **0.179.0** interface, add
`.with_strict_turn_observation()` to the `CodexSessionProfileInput` passed
to `prepare_read_only_session` or `prepare_bounded_workspace_session`.
Choose bounded workspace explicitly for one host-approved writable
filesystem resource. Bounded writable preparation refuses consumer tool
declarations. Use the read-only profile to declare consumer tools on
`SessionOptions` at thread start. The consumer owns the authority for each
callback effect, including any separate host-side write. Provider approval
stays `never`. The strict option requires exact 0.179.0 at preparation and
the effective model at open, load and resume. [Contract 013](../knowledge/contracts/013-interactive-session-access-policy.md#codex-opt-in-strict-turn-observation)

Render structured activity and `OutputDelta` as provisional. On
`Completed`, use the terminal output; verify any tool effects separately
in the workspace. On cancellation, timeout or failure, clear provisional
text and retain the failure and cleanup evidence. Text already delivered
before a reroute or account invalidation can have reached the UI. A matching
reroute suppresses subsequent substitute output, withholds terminal output,
and issues no automatic retry. Strict observation returns typed quota, rate
limit, entitlement, account invalidation, interrupt and protocol failures.
Keep the terminal status, diagnostic code and failure classification. Check
the open and resume errors separately from turn outcomes. [Contract 013](../knowledge/contracts/013-interactive-session-access-policy.md#codex-opt-in-strict-turn-observation)

### Prepared Authoring Evidence And Limits

The [scripted journey](../../crates/swallowtail-adapter-codex/tests/workspace_discovery/prepared_authoring.rs)
runs on Unix with `effigy validate:current-codex-app-server`. It makes the
following checks on one disposable Git repository and its leased view.

| Operation | Evidence |
| --- | --- |
| Trusted access | The public prepared account and model preflight and the internal gated open consume scripted account, config and catalogue replies. Preflight returns `Unverified(UnverifiedAuthIdentityContinuity)` (MP-06); gated open refuses. Both connections join after zero thread and prompt requests. The authoring session uses a separate local unauthenticated fixture profile. |
| Discovery and reference | A separately initialized scripted connection supplies effective config and a single canonical linked, passive repository skill. The internal component checks real leased files, the root `AGENTS.md` provenance reported by the scripted thread, and refuses a wrong root and stale snapshot. One exact host grant reads the repository guide on disk and is consumed once. The guide text informs the host-authored draft. |
| Author and review | Bounded writable preparation with tools refuses before launch. The read-only prepared session binds the same opaque resource and carries plan activity, provisional deltas and correlated callbacks from the scripted peer. The consumer owns the separate filesystem lease, runs fixed local `wc -c draft.md`, writes and reads the draft on disk, and revises it through another callback on the same session and thread. |
| Deny, interrupt and fail | The consumer declines an edit, cancels a pending callback via native turn interruption on scripted stdio, and rejects stale responses. A scripted account change fails the active turn and blocks another turn on that handle. A scripted reroute produces no confirmed substitute. All preserve the reviewed file contents. |
| Resume | The prepared `resume_session` call with the issued binding and original tool declaration fails before launch with `swallowtail.codex.preparation.resume_tools_unsupported`, and cross-policy bounded resume fails with `swallowtail.codex.app_server.resume_binding_mismatch`. Preparing the same read-only route and resource without tools attaches to the same scripted thread with `excludeTurns` (no history replay, no silent new thread). When the session opted into `with_user_input_exchange()`, typed `item/tool/requestUserInput` callbacks continue on the resumed conversation under fresh host replies without granting file-editing authority. Any unsolicited call to the former dynamic tool fails with `swallowtail.codex.app_server.callback_tool_undeclared` and preserves the file. The harness also verifies the fail-closed post-resume dynamic-tool rebinding contract across exact session, thread, root, lease, host, provider, model, policy, and full tool-definition identity, fresh host authorization with no carryover, and revocation on drift. |

Trusted ChatGPT authoring remains blocked on account, workspace and effective
provider continuity from preflight through open, resume and turn dispatch.
Post-resume dynamic-tool editing remains blocked on `0.179.0` because
`codex-core` restores persisted `SessionMeta.dynamic_tools` into live session
memory on fresh-process `thread/resume`, but `ThreadResumeParams` accepts no
`dynamicTools` and `ThreadResumeResponse` / `ThreadReadResponse` / `Thread`
expose zero dynamic-tool fields over RPC; Swallowtail therefore cannot validate
provider-retained definitions or safely rebind them without redeclaration.
See [Contract 013](../knowledge/contracts/013-interactive-session-access-policy.md#codex-post-resume-dynamic-tool-editing-boundary).
Model listing supplies catalogue evidence. Entitlement and execution remain
unverified. The bounded workspace discovery and exact-file approval workflow stays
internal. Deployment needs independently
controlled startup inputs and managed layers, effective native command and
patch confinement, and a stable leased view with revocation enforced at use.
The scripted skill and `AGENTS.md` rows establish provenance checks. Native
skill invocation, reference consumption and model compliance remain unproved.
The ordinary consumer callbacks carry only locally selected operations and
grant no native authoring or escalation authority. See the
[trusted preflight contract](../knowledge/contracts/013-interactive-session-access-policy.md#codex-credential-free-account-and-model-preflight)
and [native discovery and host-read evidence](../research/515-codex-native-workspace-context.md).

### Migrate From The Released Tags

Keep all directly used Swallowtail crates on the same source tag or reviewed
commit. The Swallowtail tag and the installed Codex interface version are
separate pins.

| Starting point | Migration |
| --- | --- |
| [`v0.7.0`](../releases/0.7.0.md) / [`v0.7.1`](../releases/0.7.1.md) | Keep the explicit `codex.app-server` prepared route. Move coordinated pins together. The 0.7.1 patch requires no source migration. |
| [`v0.8.0`](../releases/0.8.0.md) | Codex retains its prepared surface through the route cuts. Audit the other adapters and package references in the consumer before moving the shared pins. |
| [`v0.9.0`](../releases/0.9.0.md) | Bind the version probe and the dispatch to the same host-approved executable artifact. The local host handles this with `approve_installed_executable`; a custom `ProcessService` must implement `bind_executable` with equivalent artifact identity. Renew discovery if the target changes. Use the handle-issued `SessionResumeBinding`. When issuing one through a supported path, `new` and `resource_free` now take the issuing `PreflightPlan`; `without_model` was removed. Restore under the exact attachment plan and resource. The accepting driver reissues under that plan after checks; keep the binding returned by the attached handle. |
| [`v0.10.0`](../releases/0.10.0.md) | Codex remains qualified through CLI 0.174.0 at this source tag. Carry forward the 0.9 executable and resume bindings and update any removed non-Codex descriptors the consumer also uses. |
| [`v0.11.0`](../releases/0.11.0.md) | The app-server claim reaches CLI 0.179.0 with the exclusions above. Keep ordinary sessions on their existing profiles, opt in to strict observation, choose `prepare_trusted_project_session` for local unauthenticated native projects at exact 0.179.0, or explicitly opt into `prepare_signed_in_trusted_project_session` with `codex_chatgpt_subscription_access_profile` for an existing first-party Codex-managed ChatGPT login (inspecting pre-prompt `auth_evidence()` with explicit unknown continuity and billing, and passing `SessionResumeBinding` plus `CodexAccountFingerprint` on resume; verified MP-06 preflight remains separate and `Unverified`). Handle provisional deltas, typed failures and the tool redeclaration refusal before adopting the authoring pattern. |

## Named Profiles

| Prepared path | Driver | Consumer choices |
| --- | --- | --- |
| `prepare_catalogue` | app-server | request identity and optional deadline |
| `prepare_session_catalogue` | app-server | catalogue identity, exact working resource, page/traversal/content/reference bounds, optional deadline |
| `prepare_session_history` | app-server | history identity, exact durable binding, page/cursor/snapshot bounds, optional deadline |
| `prepare_read_only_session_import` | app-server | one candidate from the prepared catalogue plus the future model, resource, and read-only session options |
| `prepare_bounded_workspace_session_import` | app-server | the same explicit candidate and future session inputs plus bounded-workspace selection |
| `prepare_read_only_session` | app-server | model route, model, working resource, instructions, reasoning, plan mode, tools, optional resolved selected-skill bundle, optional typed user-input exchange |
| `prepare_bounded_workspace_session` | app-server | the same session inputs plus explicit writable-profile selection and an optional resolved selected-skill bundle |
| `prepare_trusted_project_session` | app-server | exact `0.179.0` local unauthenticated native trusted checkout with `Never` or `ConsumerMediated` initial local command approval |
| `prepare_signed_in_trusted_project_session` | app-server | exact `0.179.0` ordinary signed-in native trusted checkout using existing Codex-managed ChatGPT login, `Never` or `ConsumerMediated` initial local command approval, and pre-prompt redacted auth evidence with explicit unknown continuity, entitlement, and effective metering |
| `prepare_archive_session` | app-server | request identity, inactive management binding, optional deadline, explicit unverified-newer acceptance |
| `prepare_restore_session` | app-server | request identity, inactive management binding, optional deadline, explicit unverified-newer acceptance |
| `prepare_delete_session` | app-server | request identity, inactive management binding, optional deadline, explicit unverified-newer acceptance |
| `prepare_structured_exec` | exec | content, model route, model, working resource, network, search, reasoning, optional adapter-local verbosity, deadline, schema, attachment |

Catalogue, interactive session, and structured run remain different runtime
roles. Read-only and bounded workspace remain different methods. There is no
generic prompt method.

`CodexPreparedCatalogue`, `CodexPreparedSessionCatalogue`,
`CodexPreparedSessionHistory`, `CodexPreparedSessionImport`,
`CodexPreparedSession`, the three lifecycle values, and `CodexPreparedExec`
retain:

- exact installed-version and compatibility evidence
- access status and whether it was observed or caller-asserted
- the expanded immutable `PreflightPlan`
- the matching runtime request

Use `evidence()`, `plan()`, and `request()` before effects. Lifecycle values
retain the prepared environment internally for their typed `execute` method.

## Bound Operations

Prepared profiles expose only the runtime role they implement:

| Prepared value | Bound operation |
| --- | --- |
| `CodexPreparedCatalogue` | `list_models(services)` |
| `CodexPreparedSessionCatalogue` | `list_sessions(services)` and bounded cursor continuation through `next_page_request` plus `list_page` |
| `CodexPreparedSessionHistory` | `page_history(services)` and older-page continuation through `older_page_request` plus `page` |
| `CodexPreparedSessionImport` | `import_session(services)` |
| `CodexPreparedExec` | `start_run(services)` |
| `CodexPreparedSession` | `open_session(services)` |
| `CodexPreparedSession` | `load_session(request_id, imported_binding, services)` |
| `CodexPreparedSession` | `resume_session(request_id, binding, services)` |
| `CodexPreparedTrustedProjectSession` | `open_session(services)` and `resume_session(request_id, binding, services)` |
| `CodexPreparedSignedInTrustedProjectSession` | `open_session(services)` and `resume_session(request_id, binding, expected_account, services)` returning `CodexSignedInTrustedProjectSessionHandle` with pre-prompt `auth_evidence()` and opt-in `discover_native_context(request, services)` |
| `CodexPreparedArchive` | `execute(services)` |
| `CodexPreparedRestore` | `execute(services)` |
| `CodexPreparedDelete` | `execute(services)` |

`load_session` and `resume_session` derive and validate their requests before
returning runtime futures. Unsupported dynamic-tool redeclaration therefore
fails before provider effects.

For a run or turn, take its event stream, optional callback exchange, and
terminal outcome immediately and poll them concurrently. Leaving semantic
events or callbacks undrained can stall or fail a bounded operation. A
terminal outcome does not imply cleanup success; close the run, turn, and
session handles in their documented order and retain cleanup separately.

Exec emits assistant, tool, usage, and terminal evidence for one run.
App-server additionally projects provider activity, plans, task lists, child
topology, consumer-tool callbacks, and the opt-in typed question exchange when
the selected version and profile qualify them. Provider approval observations
do not grant response authority.

## Selected Skill Bundles

`CodexSessionProfileInput::with_selected_skill_bundle(bundle)` binds one
immutable `ResolvedSkillBundle` to a prepared app-server session. Absence
preserves every previous behavior. The bundle is Contract 063's third input:
distinct from session developer instructions and from per-turn user text.

Transport uses the labelled-input surface the route already qualifies for
session developer instructions. The driver delivers the bundle as one
labelled `selectedSkillBundle` object on the `thread/start` parameter
surface — the same parameter object that carries the labelled
`developerInstructions` input (`crates/swallowtail-adapter-codex/src/app_server/session_role.rs`,
rendered by `CodexSessionInput::with_selected_skill_bundle` and `apply_open`
in `crates/swallowtail-adapter-codex/src/session_input.rs`). The labelled
input carries the skill identity, provenance, revision, body digest, the
bounded resolved body, and every resolved required reference, byte-identical
to what Swallowtail validated. It is never merged into instructions or user
text, never written to the working resource, and never carries raw client
paths.

Validation happens before provider work. `SelectedSkillBundle::resolve`
(`crates/swallowtail-runtime/src/registered_tool/selected_skill_resolution.rs`)
fails typed on a changed digest, an oversize against a declared bound, a
missing or inaccessible reference, and foreign content. A payload that is
not UTF-8 text fails typed
`swallowtail.codex.app_server.selected_skill_payload_not_text` before any
connection starts. The bundle is immutable for the session: a resumed or
loaded thread cannot redeclare it
(`swallowtail.codex.preparation.resume_selected_skill_unsupported` /
`swallowtail.codex.preparation.load_selected_skill_unsupported`, refused
again at the driver).

The Contract 061 `registered-tool.selected-skill-bundle` row is available
for this route only (`CODEX_REGISTERED_TOOL_ROUTE` proves
`RegisteredToolSkillDelivery::BoundedSelectedBundle`). A prepared session
that also carries a registered-tool preparation publishes the row with the
bundle's safe identity, provenance, revision, digest, reference count, and
resolved byte total — never a skill or reference body.

## External Thread Import

Codex app-server versions `0.105.0..=0.107.0` and
`0.110.0..=0.155.1` expose the complete selected import chain. Earlier
supported app-server versions keep their existing operations without
advertising catalogue or import. Later versions remain visible as unverified
newer but do not gain this exact capability.

Keep the phases separate:

1. Prepare one catalogue for one exact host-approved working resource and
   explicit bounds.
2. Call `list_sessions`. Present its bounded title, preview, update time,
   activity, and availability downstream. Follow only cursors returned by the
   same prepared catalogue.
3. After explicit user selection, pass the complete opaque candidate to
   `prepare_read_only_session_import` or
   `prepare_bounded_workspace_session_import`. A raw Codex thread id is not
   accepted.
4. Call `import_session`. Swallowtail reads and validates the exact thread id,
   cwd, source, update time, inactive availability, and bounded history before
   returning an `ExplicitlyImported` resume binding.
5. Prepare the matching ordinary session profile and call `load_session` with
   that binding. Load returns ordered history before the handle is ready.
6. Close or continue the loaded handle normally. Later attachments use the
   existing `resume_session` path and return no replay.

The catalogue lists only non-archived `cli`, `vscode`, and `appServer` threads
under the exact materialized cwd. Missing, changed, active, substituted,
wrong-resource, malformed, oversized, cancelled, timed-out, disconnected, or
unclean operations return no binding. Import does not create a consumer thread,
persist history, synchronize databases, send a prompt, or grant archive/delete
authority.

Applicable prepared app-server session handles expose
`management_binding()`. Clone that opaque binding while the handle is
available, close the handle, then pass the binding to one exact lifecycle
preparation method. The binding carries the provider thread identity, exact
driver, instance, host, target, access evidence, interface compatibility,
working resource, origin, and supported lifecycle capabilities. A raw thread
id cannot authorize management.

Archive, restore, and delete do not resume or discover a session and never
auto-close a runtime handle. The caller asserts that its attachment is
inactive by choosing the lifecycle operation after close. A mismatched binding
fails during preparation before app-server work.

Codex lifecycle support remains version-specific:

- archive starts at `0.80.0` and guarantees only the target
- restore starts at `0.92.0`
- matching archive and restore notifications are expected from `0.104.0`
- best-effort descendant archive from `0.123.0` does not widen the guarantee
- hard delete starts at `0.140.0` and reports provider-defined descendants
- best-effort descendant restore from `0.166.0` does not widen the `TargetOnly` restore guarantee (Research 488)

Unknown and repeatedly fully deleted targets remain failures. Swallowtail does
not turn them into already-absent success. A response lost after dispatch,
post-dispatch cancellation or deadline, or a malformed success response
returns unconfirmed effect truth. Cleanup and notification disagreement remain
separate diagnostics.

From `0.165.0` the provider also refuses `thread/delete` before effect while
any delete candidate — the target or one of its descendants — has an attached
child, including one left by another client, an import, a restore, or an
earlier interactive run. The guard belongs to the provider's local thread store
— the default store, and the only one that can create attached children; the
adapter starts one approved executable and sets no Codex configuration. The
provider's ordinary `thread/list` hides attached children and the adapter never
widens that listing, so a hidden child makes deletion refuse terminally through
this route until another Codex client removes it. The refusal carries `swallowtail.codex.app_server.request_failed`
and fails before effect: nothing is deleted, no notification is sent, and no
deletion strength is confirmed. The successful path still deletes exactly the
provider's computed strict descendant subtree. See Research 467.

These methods clone the immutable plan and explicit request, construct the
matching Codex low-level driver from the prepared environment reference, and
delegate execution. They do not change preflight, host validation,
cancellation, deadlines, callbacks, terminal outcomes, or cleanup.

Use these bound operations for normal integration. Catalogue, session, and
exec values retain `into_parts()` for advanced consumers that need to separate
the exact prepared request from its driver. Extracting those parts only to
reconstruct the same low-level role adds integration work and is not a second
normal path.

## History Browse, Restart, Reconciliation, And Management

Persist an app-server `SessionResumeBinding` only through its opaque export
under the same prepared plan. On ordinary attachment, `load_session` returns
bounded ordered replay and `resume_session` returns no replay.

`load_session` needs the provider's turns: a resumption that returns none
fails as `swallowtail.codex.app_server.replay_malformed` instead of reporting
an empty restoration. `resume_session` asks the provider to exclude turns and
continues through the adapter's own history role. On a paginated stored thread
the provider may reuse a model context it already read, but only while the
rollout revision is unchanged — rechecked after config loading and again under
writer ownership — and it reloads otherwise. The adapter sends no history,
path, or page fields, so a resumed thread restores the same model context it
would have read fresh. See Research 467.

For UI scroll-back without treating browse as load readiness, prepare
`CodexSessionHistoryInput` from the exact binding and page bounds, then call
`prepare_session_history` and `page_history`. Later pages use the opaque
older cursor from the same plan. Codex synthesizes newest-first pages over one
bounded `thread/read(includeTurns: true)` under existing replay ceilings; it
does not send turn start, interrupt, resume, archive, restore, or delete.
See [Provider Session History Pages](provider-session-history.md).

When the consumer has durable interrupted-turn evidence, build
`CodexSessionReconciliationInput` from the exact binding and optional exact
provider-turn reference, then call `prepare_session_reconciliation` and
`reconcile`. The operation reads provider state without sending a prompt,
answering a callback, interrupting work, or replacing root turn ownership. A
settled result may compose with the same prepared session through
`prepare_settled_session_restoration`; active or ambiguous work stays
observational. Unknown, stale, cross-instance, cross-resource, and
post-terminal evidence fails closed.

Archive, restore, and delete require the opaque inactive management binding
from a matching app-server handle. They are separate effects, not cleanup on
session close. Exec exposes no continuation, history pages, reconciliation,
or management. See
[Provider Operation Reconciliation](provider-operation-reconciliation.md) and
[Working-State Restoration](working-state-restoration.md).

## Explicit Limits

- A model is always explicit. Catalogue defaults are display evidence, not
  route selection.
- App-server dynamic tools are consumer declarations. Swallowtail transports
  callbacks but never executes the tools.
- `CodexSessionProfileInput::with_user_input_exchange()` opts a session into
  app-server question callbacks. Each turn can expose ordered typed questions
  and accepts correlated typed answers. It does not enable answerable approval
  requests; qualified bounded-workspace sessions may observe namespaced
  approvals, then stop the turn without granting authority.
- `SessionOptions::with_harness_mode(HarnessMode::Plan)` opts the whole
  app-server session into Codex plan mode. The adapter retains the choice and
  sends the exact collaboration-mode preset on every turn. This is qualified
  from Codex `0.88.0`; older prepared versions reject it before provider work.
  It does not change the session access policy or grant approval authority.
- Dynamic tools cannot be redeclared on Codex resume, and Codex `0.179.0`
  exposes no dynamic-tool definitions on `ThreadResumeResponse`,
  `ThreadReadResponse`, or `Thread`; persisted definitions restored into
  provider session memory cannot be validated over RPC and are never rebound
  without redeclaration. See
  [Contract 013](../knowledge/contracts/013-interactive-session-access-policy.md#codex-post-resume-dynamic-tool-editing-boundary).
- App-server session-open deadlines are currently unsupported and fail during
  preparation. Turn deadlines remain available on `TurnRequest`.
- Structured exec supports no declared tools, at most one image attachment,
  JSON Schema structured output, and either offline execution or host-approved
  external search. Host-approved search remains subject to system and macOS
  MDM `application.network` allowlists and policy refresh; provider-managed
  denial remains a bounded provider failure.
- `CodexExecProfileInput::with_model_verbosity()` selects closed adapter-local
  `low|medium|high` on exact published `0.147.0`, `0.148.0`, `0.149.0`, and
  `0.149.1` for exact Research 213 slugs. Omission leaves the current argv.
  Dispatch does not prove provider acceptance, live-catalog support, or
  effective response length. Other versions, models, prefixes, and
  `codex-auto-review` fail before spawn.
- Bounded workspace is version-gated. It never replaces the read-only default.
- Qualified, deprecated, and unverified-newer executable observations remain
  visible. An unverified-newer version is permitted with mileage-may-vary
  evidence; it is not silently promoted into the guaranteed range.
- Destructive lifecycle preparation requires
  `CodexSessionManagementInput::allow_unverified_newer()` before an
  unverified-newer executable may run.
- `CodexPreparedIntegration::preflight_chatgpt_model(request, services)` runs a
  read-only, credential-free account and model preflight against exact qualified
  `0.179.0` local `codex.app-server` (`config/read`, `getAuthStatus` with
  `includeToken=false` and `refreshToken=false`, `account/read` with
  `refreshToken=false`, and `model/list` with `includeHidden=false`). It never
  starts a thread or turn, discards raw tokens and PII, refuses redirected
  endpoint overrides (`openai_base_url`, `model_providers.openai.base_url`, or
  any `chatgpt_base_url` other than Codex's packaged
  `https://chatgpt.com/backend-api/` default, with or without trailing slash)
  without echoing URLs, and re-verifies up
  to a fixed bound on `account/updated(reason=workspaceRoutingReady)`. Because
  Codex `0.179.0` carries no shared auth generation between `getAuthStatus` and
  `account/read` (MP-06), passing checks return
  `CodexChatgptPreflightOutcome::Unverified` with truthful redacted evidence and
  `proves_entitlement_or_execution() == false`; no trusted ChatGPT session mode
  is exposed. Swallowtail requests no token refresh, but cannot guarantee Codex
  `0.179.0` performs zero background token refresh or routing network traffic.
  See [Contract 013](../knowledge/contracts/013-interactive-session-access-policy.md#codex-credential-free-account-and-model-preflight).
- `CodexSessionProfileInput::with_strict_turn_observation()` (and low-level
  `CodexAppServerDriver::with_strict_turn_observation()`) opts an exact
  qualified `0.179.0` app-server session into strict turn observation without
  changing default sessions, relaxing MP-06, or opening a trusted ChatGPT
  session mode. Non-`0.179.0` versions fail before spawn. When opted in,
  `thread/start` and `thread/resume` verify the effective model against the
  planned model (per-turn `effort` is sent on `turn/start` and not asserted on
  thread open or resume), active turns correlate `model/rerouted`,
  `item/completed`, `error`, schema-valid `turn/completed`, and
  `account/updated` with the active `(threadId, turnId)` while keeping admitted
  child threads isolated, substituted or unconfirmed output is never attached
  to `TerminalOutcome`, post-latch `OutputDelta`, `OutputAvailable`, and root
  assistant `Activity` events are suppressed, retryable
  `error(willRetry=true)` stays non-terminal, quota/rate-limit/entitlement/
  interruption/missing-terminal/duplicate-terminal failures carry exact typed
  diagnostics without raw identifiers, and mid-turn account invalidation fails
  the active turn and blocks subsequent `start_turn` calls. Prior `OutputDelta`,
  `OutputAvailable`, or assistant `Activity` snapshots delivered before a
  mid-stream reroute, error, or invalidation latch cannot be unsent from the
  event stream; consumers relying on strict observation must await
  `TerminalOutcome` before treating output as confirmed. See
  [Contract 013](../knowledge/contracts/013-interactive-session-access-policy.md#codex-opt-in-strict-turn-observation).

Codex exposes no portable output-token limit. Exec has no interactive tools or
callbacks; app-server has no image attachment, JSON Schema result, or external
search operation. New claims require an exact provider surface, versioned
behavior evidence, prepared capability and preflight binding, deterministic
corpus coverage, and a route-matrix update. Provider prose or a CLI flag alone
is not a promotion gate.

## Failures

Preparation failures expose a safe stage:

- target selection
- process spawn
- bounded output, cancellation, or timeout
- process exit
- version parse
- compatibility classification
- access evidence
- preflight
- cleanup

Stable formatting excludes raw executable paths, environments, operation
payloads, credentials, and provider payloads. A non-zero version probe keeps
`swallowtail.codex.discovery_exit_failed` and may add its numeric status plus a
bounded sanitized stderr excerpt. Keep `PreparationStage` and the safe
diagnostic code when projecting failures into application errors.

A malformed app-server notification or protocol message keeps its exact
`swallowtail.codex.app_server.malformed_notification` or
`swallowtail.codex.app_server.malformed_message` code and appends the
notification method plus a bounded sanitized excerpt of the raw line. A
protocol terminal failure may also append a bounded sanitized app-server
stderr tail. The offending payload itself stays out of the safe message.

When the host registers a `DiagnosticObserver`, the same malformed-inbound
path also emits correlated restricted
[debug observations](debug-observation.md) (`WireInbound`, `ProtocolParse`,
and `StderrRing` when a stderr tail was retained). Ordinary integrations
leave the observer unregistered; debug emission never changes the safe code,
classification, or poisoned-session behavior.

## Low-Level Escape Hatch

The facade is additive. `CodexExecDriver`, `CodexAppServerDriver`, discovery,
descriptors, claims, request records, preflight, and runtime handles remain
public. Catalogue, session, and exec values also expose `low_level_driver()`
when an advanced consumer needs the exact selected Codex driver. Lifecycle
prepared values delegate to that same public driver's management role.

Use those surfaces when a consumer has a legitimate operation profile that the
named facade does not express. The consumer then owns exact configured-instance
construction, access and interface-version bindings, requirements, immutable
request agreement, and drift rejection. Do not bypass a preparation failure by
rebuilding a weaker low-level plan.

## Deterministic Validation

The compile-tested
[`prepared_discovery` example](../../crates/swallowtail-adapter-codex/examples/prepared_discovery.rs)
covers the public prepared branches. Validate without provider work:

```sh
effigy validate:focused swallowtail-adapter-codex
effigy check:examples
```

Authenticated Codex prompts, destructive lifecycle calls, and account checks
are optional operator-gated evidence, never deterministic acceptance.

## Codex Trust, Workspace And Managed Network Changes

Tom, 2026-10-07: "Yeah that's fine", accepting separate provider-free
`codex.app-server` and `codex.exec` adaptations for the following upstream
changes discovered in the pre-v0.5.2 sweep:

- both routes may accept skipped automatic persisted trust for projectless
  working directories; Swallowtail must not restore that persistence;
- app-server may accept path normalization and linked `.git` read-only
  protections within approved writable roots; Swallowtail must not bypass
  those protections or expand consumer-approved access;
- exec may honour host-managed application network restrictions, including
  system and macOS MDM allowlists; Swallowtail must not disable or weaken them
  with `ignore_managed_requirements`.

This is adaptation authority, not qualification evidence. Each route needs
its own frozen source and deterministic regression proof before a claim
moves. Prove projectless and marked-directory startup, app-server root and
alias boundaries, and exec allowed/denied network-policy outcomes as
applicable. Preserve read-only defaults, existing qualified points, and honest
failure projection. A provider restriction is not proof of process containment
or a new isolation posture.

Return any unproven boundary, further authority change, consumer-contract
narrowing, or public API/lifecycle change for a separate ruling. This authority
includes no live provider turns, credentials, installations, host or workflow
mutation, or release/tag action. The exec findings are retained in
[Research 370](../research/370-codex-exec-currentness-stop.md); app-server
has a separate evidence record and qualification path.

### Codex App-Server Protected AWS Directory

Tom, 2026-10-07: "Approve", accepting Codex app-server `0.159.0`'s
read-only protection for an existing top-level `.aws` directory inside the
consumer-approved writable root. Document that exact version-specific
workspace-write limitation; do not add a write exception or bypass the
protection. Upstream protects AWS configuration because it can select
executable credential helpers.

Preserve earlier qualified behaviour and segments, read-only defaults, and
the approved-root boundary. Qualification must prove ordinary root writes,
protected `.aws` write denial, no access expansion, and honest failure
projection, alongside the previously authorized startup/alias proofs and
remaining per-hop semantic review. Name any necessary behaviour revision
from that evidence. This accepts the specified consumer-visible limitation;
it does not settle Contract 036 patch compatibility or waive any release
gate. Further authority changes, consumer narrowing, public API/lifecycle
changes, or live-proof needs still return for a separate ruling. The existing
exclusions on live work, credentials, host/workflow mutation and release/tag
actions remain in force.

## Codex App-Server Managed Policy Qualification

Tom ruled on 2026-10-08, answering “Accept and approve all” to decision
`d9a1fe6e-6481-433c-b643-ada177613e07` in the seven-decision batch.
Provider-free qualification may accept these selected upstream boundaries:

- managed model-provider revalidation can refuse `model/list` or `turn/start`,
  including retained threads;
- unresolved home-relative denials and invalid deny globs fail closed without
  materializing write grants;
- safe-to-replay bootstrap GET requests may fall back to the host system proxy,
  subject to applicable provider-network policy;
- explicitly configured Windows MxC may be inherited only within the approved
  host/resource and managed-policy boundary, without automatic setup or a
  stronger isolation claim;
- `application.network` restricts provider/API HTTP independently of the tool
  sandbox's `networkAccess=false`.

Each path requires exact selected-route proof, truthful refusal and joined
cleanup, with no bypass or access expansion. Source-only Windows evidence does
not qualify runtime isolation. Preserve older qualified points and document
justified private milestones. Further narrowing, public API/lifecycle changes,
unpreserved authority or live-proof needs return for a separate ruling.
Contract 036 patch compatibility, including the protected `.aws` limitation,
remains a separate assessment.
