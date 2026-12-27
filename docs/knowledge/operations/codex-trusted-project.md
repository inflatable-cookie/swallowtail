# Codex native trusted project

The explicit native project posture targets qualified local
`codex.app-server` **0.179.0**. A host-approved canonical checkout is the cwd
and sole declared runtime workspace root. This selects Codex's normal project
instructions and skills. The host reviews and authorizes the checkout and
the native launch configuration before starting app-server.

Public unauthenticated native preparation (`prepare_trusted_project_session`)
requires the `LocalUnauthenticated` credential mechanism. A ChatGPT
subscription access profile is refused on that unauthenticated path.
After initialization, both open and resume first require `account/read` to
report an explicit null account, with user ID and workspace routing absent or
null. Only then does the adapter call `getAuthStatus`, which must report an
explicit null auth method and token. Both replies must report
`requiresOpenaiAuth: true`. Codex can return a null account for header-based
auth and mask the auth method for a provider that does not require OpenAI
auth. Missing, conflicting, masked or authenticated evidence refuses the
launch before thread RPCs. The requests set `refreshToken: false` and
`getAuthStatus` sets `includeToken: false`. The host owns startup inputs and
network authority. The pump must have seen no account update or decode
invalidation at each auth check and when attaching the trusted session.
An observed account update can invalidate an active turn or block the next
dispatch. Native launch does not run the preflight configuration or endpoint
checks. The unauthenticated observations establish no atomic account
continuity.
[Account projection](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/model-provider/src/provider.rs#L710-L750).
[Auth status projection](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/request_processors/account_processor.rs#L1141-L1212).

The plan binds `Ambient` configuration, `AmbientHost` isolation, a read-write
filesystem lease, ambient host network authority and disabled external search.
The route requests Codex's native workspace-write defaults with network and
scratch exceptions disabled. The startup response must echo the selected cwd,
root, approval policy and sandbox settings, and return the selected model.
Resume also reads the bound thread without history and checks its retained
cwd before attaching. This is policy configuration evidence. It gives no
filesystem, child-process or network containment guarantee under
[Contract 013](../contracts/013-interactive-session-access-policy.md)
and [Contract 017](../contracts/017-provider-owned-session-load-replay-and-host-containment.md).

Under [Contract 033](../contracts/033-harness-configuration-posture.md),
Codex can inherit system, managed, user and trusted-project settings.
Project trust, native AGENTS sources, skills and their references, hooks,
extensions, MCP, execution rules and credentials can affect startup or turns.
A native allow rule can admit a command without prompting and can select a
different executor sandbox. Host approval of this ambient route includes the
authority of those reviewed inputs. The adapter neither writes trust settings
nor enables extensions or injects tools or skill text.

The native posture can retain `Never` or explicitly select
`ConsumerMediated`. The mediated form selects the user reviewer and disables
the granular sandbox, rules, skill, permission and MCP approval categories.
The pinned command policy can still offer review for a dangerous command under
its current permissions. The adapter accepts only the initial local command
callback at the checkout cwd. Consumers match the callback through the public
`codex_native_command_approval_extension()` accessor (sourced from the single
internal `native_command_approval::namespace()` definition) and answer using
the public `CODEX_NATIVE_COMMAND_DECISION_ACCEPT`,
`CODEX_NATIVE_COMMAND_DECISION_DECLINE`, and
`CODEX_NATIVE_COMMAND_DECISION_CANCEL` constants rather than copying protocol
literals. Those public items add no protocol, authority, or wire change, keep
internal approval helpers private, and leave
`codex_provider_request_extensions()`,
`codex_bounded_workspace_access_policy()`, first-party managed login, MP-06
refusal, unknown metering, unverified continuity, native trust, and all
defaults unchanged. They cover initial local command decisions only, not
general per-command prompting or privilege escalation. The command is the
provider's display text. The decision covers the pending callback once. It
carries no immutable executor digest or sandbox attestation. A new retry
approval ID, additional permissions, managed network context, a policy
amendment, an ambiguous command or a session grant remains outside the
exchange. The file request supplies no patch body or effective policy and stays
closed. Ordinary native patches follow the effective launch policy. A denial
of a callback cannot undo effects that occurred before the request.

[Research 515](../../research/515-codex-native-workspace-context.md) records
the pinned discovery observations and the command, patch and retry source
traces. Bounded approval still needs executor-bound one-action evidence in
Contract 013. MP-06 still blocks a verified ChatGPT plan route.

## Operator ruling for ordinary native sign-in (2026-12-25)

Tom answered “Yes” on 2026-12-25 to “Do you approve this ordinary signed-in
Codex route?”. That ruling authorizes a distinct, explicitly opted-in native
trusted-project path (`prepare_signed_in_trusted_project_session`) on exact
qualified local `codex.app-server` **0.179.0** for an existing first-party
Codex-managed ChatGPT sign-in, while leaving the stricter verified MP-06
subscription route, the `LocalUnauthenticated` native path, and all defaults
unchanged. This ruling grants no release approval, no login or account-switch
authority, and no verified continuity, entitlement, or billing claim.

The ordinary signed-in native posture reuses the same ambient host authority,
canonical trusted checkout, native project instructions and skills, direct
edits, and initial local command approval exchange under
[Contract 017](../contracts/017-provider-owned-session-load-replay-and-host-containment.md)
and [Contract 033](../contracts/033-harness-configuration-posture.md). It
requires:

- **Explicit ChatGPT subscription profile selection.** Preparation requires
  `InteractiveOauth`, `SubscriptionAllowance`, the `codex` endpoint audience,
  `ProviderSupported` authority, and no credential reference. Local
  unauthenticated, API-key, or alternate profiles are refused with no silent
  fallback.
- **First-party config and coherent unmasked managed auth.** Before open
  (`thread/start`), before resume (`thread/read` and `thread/resume`), and
  before every turn dispatch (`turn/start`), the adapter runs `config/read`
  (`includeLayers: false`, bound checkout `cwd`), `getAuthStatus`
  (`includeToken: false`, `refreshToken: false`), and `account/read`
  (`refreshToken: false`). Effective `model_provider` must be first-party
  OpenAI with no endpoint URL override (`openai_base_url`,
  `model_providers.openai.base_url`, or non-default `chatgpt_base_url`).
  `getAuthStatus` must report unmasked `requiresOpenaiAuth: true` and
  `authMethod: "chatgpt"`. `account/read` must report `requiresOpenaiAuth: true`,
  a ChatGPT account, a non-empty `userId`, and `workspaceRouting.chatgptAccountId`
  for workspace and unknown plans. Missing, mixed, masked, external-token,
  API-key, non-OpenAI, or redirected observations fail closed with joined
  cleanup.
- **Attachment binding and drift refusal.** The opened or resumed session binds
  execution host, configured instance, canonical root, access profile, observed
  redacted account/workspace fingerprint, and observed plan. Resume requires
  both the exact `SessionResumeBinding` (verifying its issued attachment
  fingerprint, including access profile, credential mechanism, endpoint
  audience, and revisions) and the expected `CodexAccountFingerprint`; on
  resume, `plan` is re-observed from `account/read` and pinned for subsequent
  turns on that handle. `thread/start` and `thread/resume` must echo the
  bound checkout, native policy, model, and first-party `modelProvider`. Any
  observable drift before open, resume, or dispatch — or `account/updated` or
  `model/rerouted` while a turn or command approval is active — fails closed
  and immediately expires pending approval grants.
- **No secrets or raw identifiers; explicit unknowns before prompt.** The
  handle exposes `auth_evidence()` (`CodexSignedInAuthEvidence`) before any
  prompt is sent. It reports only redacted/opaque observations (host, instance,
  profile, working resource, SHA-256 account/workspace fingerprint, observed
  plan, and effective provider) and explicitly reports
  `account_continuity_verified() == false`,
  `proves_entitlement_or_execution() == false`, and
  `effective_metering() == EntitlementMetering::Unknown`. No balance gate,
  token request, credential custody, explicit refresh, login, account switch,
  or silent fallback is performed.

Verified MP-06 remains unchanged: it requires a credential-free provider
binding from one snapshot of managed auth mode, stable person, selected
workspace and effective provider route. It must reject stale or mismatched
bindings before open, resume and prompt dispatch, including after refresh,
relogin or workspace switch. An execution host would need to attest and enforce
equivalent properties for the process and request lifetime. Any stronger plan
or metering claim needs evidence of entitlement or effective charging tied to
that binding. The [MP-06 contract](../contracts/013-interactive-session-access-policy.md#codex-credential-free-account-and-model-preflight)
owns the upstream evidence and the read-only preflight boundary, which continues
to return `Unverified` with zero thread or turn effects.

## Explicit signed-in read-only project

On exact app-server **0.179.0**, choose
`prepare_signed_in_read_only_trusted_project_session(input)` to use that
same existing managed sign-in with native project context and a read-only
intended resource. The immutable plan and request bind `ResourceAccess::Read`,
`AmbientHost`, `Ambient`, and `Never` approval with all callbacks rejected.
The driver requires an exact read-only filesystem lease for the canonical
checkout. Open and replay-free resume send `read-only`, `never` and the sole
workspace root. They refuse mismatched roots, sandbox, approval policy,
reviewer, or any reported permission profile other than the built-in
`:read-only`. The legacy sandbox can omit its default-false `networkAccess`.
Each turn, including after resume and cancellation, rechecks config and
account evidence and explicitly selects the same local root, `never` and
`readOnly` with tool network disabled. The issued attachment binding is
mode-specific. Neither mode can resume the other's attachment.

The read-only mode refuses observable inherited write or escalation settings,
custom permission profiles, and enabled hooks, apps, plugins, shell snapshots
or MCP servers. The 0.179.0 configuration check also inspects top-level
settings independently from the feature flags. It rejects configured Code
Mode, hooks, apps, automatic review, alternate execution hosts or interactive
computer tools, enabled login shells or unified-exec overrides, and a
reviewer other than the user. It accepts native instructions and skills under the
reviewed launch. The adapter declares no consumer tools and supplies no file,
command, permission, or escalation grant. A forbidden provider callback
fails the exchange closed. Use the existing signed-in workspace-write
preparation with `ConsumerMediated` for direct edits and the initial local
command exchange. The native account gate applies to interactive attachments
only. History and reconciliation inspect provider-owned thread state under
their own existing plans and dispatch no native account checks.

The lease and policy exchange describe adapter authority and Codex
configuration. The host must review the launch and exclude native allow
rules and other ambient execution paths that can write outside the selected
policy. In 0.179.0 a native allow rule may select a different executor sandbox
without requesting approval. `config/read` and the thread policy echo do
not attest the loaded rules or the executor's permissions on each action.
Keep this selection closed for launches whose ambient write authority cannot
be ruled out. A consumer requiring enforced read-only filesystem isolation
needs independent host containment and evidence of descendant enforcement
under Contract 017. Managed sign-in, provider state, and network remain
ambient host authority. The stricter MP-06 route still returns `Unverified`.

## Opt-in instruction and skill discovery evidence

Both signed-in modes can call `discover_native_context` on the attached
handle, before a prompt or between turns. The
[discovery contract](../contracts/013-interactive-session-access-policy.md#opt-in-evidence-on-a-signed-in-trusted-project)
owns the checks. The call rechecks the account, then reads configuration and
forces one skills reload on the session's own connection. It reuses the
instruction sources that `thread/start` or `thread/resume` reported.

| Evidence | Meaning |
| --- | --- |
| `instruction_sources` | Checkout-relative files the thread reported loading, matched to the leased files |
| `outside_instruction_source_observed` | One instruction file at an absolute path outside the checkout was also reported; its path and any user provenance are withheld |
| `skills` | Caller-named skills Codex lists as enabled, with canonical descriptor and verified references |
| `unselected_skill_count` | Other rows Codex listed, without names or paths |
| `model_invocation_verified` | Always `false` |

`revalidate_native_context` repeats the checks against the same evidence. File
edits, link changes, trust revocation, account drift and `skills/changed`
refuse it. The session stays usable after a discovery refusal, and its
ordinary turn checks still apply.

The outside-instruction flag recognizes only an absolute leading path named
`AGENTS.md` or `AGENTS.override.md` outside the checkout. It does not establish
that the file belongs to the user or attribute it to any other owner.

Limits:

- The thread cwd is the checkout root. A nested `AGENTS.override.md` is
  absent from this evidence. Showing it would need a separate nested thread.
- Trust must be recorded under the exact checkout path. A linked worktree
  that inherits trust from another path is refused.
- The effective trust value does not show who recorded it.
- Instruction paths date from attachment. File fingerprints date from
  discovery, so an edit between the two is not detectable.
- Lease revocation is seen only when the host refuses a file read. Discovery
  with no instruction file and no selected skill performs no read.
- Skills with `agents/openai.yaml`, tool dependencies, interface or plugin
  metadata are refused. A list-level load error refuses the whole result.
- Discovery is unavailable on the local unauthenticated native path and on
  non-Unix hosts.

## Executable evidence

The [external-consumer native command approval fixture](../../../crates/swallowtail-adapter-codex/tests/app_server_native_command_approval.rs)
runs in the integration test binary using only the public crate API against an
owned scripted `0.179.0` peer. It matches callbacks via
`codex_native_command_approval_extension()` and responds using
`CODEX_NATIVE_COMMAND_DECISION_ACCEPT`,
`CODEX_NATIVE_COMMAND_DECISION_DECLINE`, and
`CODEX_NATIVE_COMMAND_DECISION_CANCEL` without copying protocol literals, while
keeping `codex_provider_request_extensions()` and bounded-workspace policy
unchanged. It exercises exact typed request IDs (signed integer and text),
denial without side effect, cancel as an offered decision and via turn
interruption, unoffered and malformed decisions, duplicate/stale/foreign
responses, resolution via `serverRequest/resolved`, and retry refusal when
`approvalId` is present.

The [signed-in native session fixture](../../../crates/swallowtail-adapter-codex/tests/workspace_discovery/native_signed_in_session.rs)
exercises the public `prepare_signed_in_trusted_project_session` path through
the real prepared driver on one disposable Git checkout with a scripted
`0.179.0` peer. It verifies that `prepare_trusted_project_session` still
refuses ChatGPT profiles and `preflight_chatgpt_model` still returns MP-06
`Unverified` with zero thread or turn effects. On the opted-in signed-in path,
it checks redacted pre-prompt `auth_evidence()` (explicit unknown continuity,
entitlement, and effective metering), native project context, direct draft
creation, denied CLI approval without effect, fresh approval and verification,
revision, turn interruption with expired pending grant, and replay-free resume
with fresh authority. Separate negative tests cover wrong profiles and
versions, default low-level refusal, missing/mixed/masked/redirected auth,
wrong provider/model/root, resume account/workspace drift, pre-dispatch drift,
while-pending `account/updated` and `model/rerouted` grant expiration,
redaction, and joined cleanup. This scripted proof stays distinct from both
offline native startup and live provider activation; it performs no live login,
no real account call, and establishes no Codex executor or billing behavior.

The [signed-in read-only fixture](../../../crates/swallowtail-adapter-codex/tests/workspace_discovery/native_signed_in_read_only.rs)
uses the public preparation with an owned scripted peer. It checks the
read-only lease, local workspace and sandbox, normal reads, cancellation
and reuse, replay-free resume, cross-mode refusal, top-level and feature-flag
config drift, policy drift,
and rejection of file, command, permission and consumer-tool requests.
The signed-in workspace-write control checks mediated approval and denial
and observes a provider file-change event after a scripted edit. The
0.179.0 Darwin arm64 artifact matching Research 515 generated the JSON
schema used to check the read-only wire fields. The artifact ran offline
for schema extraction. This supplies no native turn-execution evidence.

The [discovery evidence fixture](../../../crates/swallowtail-adapter-codex/tests/workspace_discovery/native_context_evidence.rs)
drives the public call in both signed-in modes against an owned scripted
peer and real leased files. It covers root and override instructions, linked
and plain skills, ambiguous, foreign, disabled and missing skills, wrong
roots, untrusted omission, revocation, drift, fresh resume and unchanged
defaults. The native wire shapes come from Research 515. It runs no native
Codex process.

The [sign-in fixture](../../../crates/swallowtail-adapter-codex/tests/workspace_discovery/native_sign_in.rs)
uses synthetic `0.179.0` replies through public preparation. A managed
ChatGPT account projection refuses both open and resume with a binding
issued by a previous successful native attachment. The refusal occurs at
`account/read`, before `getAuthStatus` or any thread or turn RPC. Other
refusals cover conflicting, missing or masked auth status with a null
account, a wrong provider account, and an interleaved account update.
The fixture checks redaction,
joined cleanup and exact RPC and process counts to rule out fallback.

The [public prepared authoring fixture](../../../crates/swallowtail-adapter-codex/tests/workspace_discovery/native_authoring.rs)
pairs synthetic managed sign-in preflight with native authoring in one
disposable Git checkout, using separate app-server connections and profiles.
The read-only connection reports `chatgpt` and a team plan, returns a
redacted MP-06 `Unverified` result with zero thread or turn effects, and
joins. The native connection uses unauthenticated observations and the
production approval exchange. Its scripted peer reports the workspace,
writes a first draft, asks for a local check that is declined without
creating the marker, then asks for a fresh check whose accept runs a local
marker command. It revises the draft in the same conversation and exercises
replay-free resume. The peer owns discovery replies, command execution and
edits. The fixture exercises neither a live login nor authenticated native
execution. It establishes no Codex executor or billing behavior.

The [pinned native startup fixture](../../../crates/swallowtail-adapter-codex/tests/workspace_discovery/native.rs)
uses the Research 515 independent offline guard and the exact Darwin arm64
artifact. It opens and closes both native policies through public preparation
with zero model turns. Research 515 retains discovery and provenance evidence.
The startup observation and pinned command-policy source support the chosen
wire configuration. Native tool execution, model approval behavior and
confinement remain outside this proof.
[Granular rule handling and first-attempt selection](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/exec_policy.rs#L434-L508).
