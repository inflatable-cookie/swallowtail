# 013 Interactive Session Access Policy

Status: active
Owner: Tom
Updated: 2026-12-25

## Purpose

Let an interactive harness session represent ambient or bounded execution
without turning `writable`, a working directory, or a sandbox preference into
a hidden bundle of filesystem, approval, network, or host-placement authority.

## Core Rule

Every interactive session carries one explicit, preflight-bound session access
policy. Its dimensions are independent:

- working-resource access through host services: `Read` or `ReadWrite`
- filesystem boundary: absent, or the one host-resolved working-resource lease
- harness isolation: `AmbientHost`, `ProviderEnforced`, or `HostEnforced`
- provider approval posture: `Never`, or explicit `ConsumerMediated`
- provider-side external network: ambient, denied, or separately host-approved
- external search: disabled or separately enabled under Contract 009
- unexpected provider-request handling: reject, observe-and-stop, or exchange
  for an explicitly declared provider extension

No boolean or preset may be the durable public contract. Named profiles may be
convenience constructors only when their expanded policy remains inspectable
and is checked exactly.

Harness isolation applies only when a local harness process exists. Direct
hosted inference and remote services with no local harness process bind no
harness-isolation posture. Isolation is opt-in: `AmbientHost` is the generic
default, while either enforced posture requires exact driver or host support.
No posture may silently substitute for another.

## Initial Profiles

### Ambient Harness

The generic local-harness profile expands to:

- `ResourceAccess::Read` or `ReadWrite` for host-mediated working-resource
  services
- no filesystem boundary claim
- `HarnessIsolation::AmbientHost`
- ambient execution-host process and network authority
- explicit approval, search, and provider-request policy

The working resource may select a project location and scope ACP or other host
callbacks. It does not limit direct filesystem, shell, child-process, or
network access by the harness. The consumer owns whether this route is offered
or enabled and how its ambient authority is disclosed.

### Read-Only Interactive

The provider-enforced Agent Chat profile expands to:

- `ResourceAccess::Read`
- working-resource-only filesystem visibility
- `HarnessIsolation::ProviderEnforced`
- approval posture `Never`
- provider-side network denied
- external search disabled
- only declared tool callbacks accepted
- all other provider requests rejected safely

This remains the explicit Codex Agent Chat profile. Adding ambient or bounded
write support must not change its preflight plan or Codex request shape.

### Bounded Workspace Task

The first task-execution profile expands to:

- `ResourceAccess::ReadWrite`
- exactly one working-resource lease as the writable root
- `HarnessIsolation::ProviderEnforced` in the first Codex mapping
- approval posture `Never`
- provider-side network denied
- external search disabled
- no consumer product-tool declarations
- Codex approval and user-input namespaces declared only for explicit
  observe-and-stop or exchange handling
- one explicit host-monotonic turn deadline

Observing an approval or user-input request does not grant authority, answer
the provider, or keep a provider session resumable. The consumer may persist a
waiting record after Swallowtail closes and joins the provider scope.

The consumer-tool exclusion is a property of the claimed filesystem boundary,
not of `ReadWrite` access. A bounded profile excludes consumer tools because
they could bypass its one writable root. An ambient profile claims no
boundary, so it may combine `ReadWrite` with consumer-mediated tool calls;
the consumer sees each call before it runs and owns the decision. Shared
preflight must key that exclusion on the boundary claim.

## Resource And Host Binding

The consumer supplies an opaque `WorkingResourceRef`. The execution host
resolves it with the exact access requested by the preflight plan, under the
session operation scope. The driver receives only the host-authorized lease
representation, and rejects a lease minted for another scope before process
start.

For a bounded path-oriented driver, the one materialized working resource may
become the provider working directory and sole writable root. A client path,
ambient current directory, secondary root, symlink escape, or provider-
configured root does not gain authority.

For `AmbientHost`, the same materialized value may select the working
directory, but it is location only. The harness and descendants retain the
execution host user's ambient authority outside it. The working-resource lease
still scopes host callbacks and cleanup; it does not manufacture containment.

Working-directory selection and client-mediated filesystem callbacks are not
process containment. Under Contract 017, a harness that can bypass the
callback through local filesystem or child-process operations needs an exact
provider or execution-host mechanism only before it claims a bounded profile.
The same harness may use an explicit ambient profile without that claim.

`ReadWrite` requires explicit driver support, a matching parameterized
capability in the immutable plan, and a host service able to resolve that
resource with `ResourceAccess::ReadWrite`. Any mismatch fails before process
start. Multiple writable roots require a later contract.

The host-service execution id, configured-instance execution host, preflight
plan, resource lease, session, and turn must agree. A local process service
labelled with a remote host id is not remote execution.

## Approval And Provider Requests

Approval posture and callback handling are separate:

- posture `Never` tells the harness not to request approval
- posture `ConsumerMediated` allows only declared provider approval callbacks
  to be answered through Contract 012
- a provider request that still arrives is an observation, not authorization
- `observe-and-stop` is allowed only for declared, bounded, redacted provider
  extensions such as Codex approval or user input
- `exchange` is allowed only for declared, bounded, redacted provider
  requests and grants response transport, not permission to choose a result;
  a losslessly representable question may use Contract 012's typed common
  user-input record
- Swallowtail preserves provider request, session, and turn correlation
- Swallowtail does not execute an approval, prompt the operator, fabricate a
  response, or translate the request into a common tool call

Tool declarations and tool responses remain governed by Contract 012. A
task-session access policy cannot implicitly add tools.

## Network Boundary

Provider transport access and provider-side workspace network access are
different. Starting a local harness may use the configured provider route or
its delegated authentication. A bounded task profile may still set provider-
side network access to denied and external search to disabled.

Proxy, certificate, credential, or provider configuration is host-owned and
does not enlarge the session policy. A driver must not inherit ambient settings
that weaken an enforced network or filesystem posture. An `AmbientHost` route
instead records ambient network authority explicitly; it cannot claim denied
provider-tool network access merely because search or web tools were omitted.

## Deadline, Outcome, And Cleanup

- session open and turn execution may carry separate host-monotonic deadlines
- only a host deadline observation produces a timed-out terminal result
- observed approval or user-input requests remain distinct from completion,
  cancellation, timeout, and failure
- every terminal or observed-stop path abandons pending callbacks, closes the
  provider session, joins reader/process work, and releases operation-scoped
  leases
- provider completion plus failed cleanup is not clean completion
- drop remains best-effort only; awaited close owns the result

## Provider Mapping

For Codex app-server, the initial exact mapping is:

| Policy dimension | Read-only interactive | Bounded workspace task |
| --- | --- | --- |
| harness isolation | `ProviderEnforced` | `ProviderEnforced` |
| thread sandbox | `read-only` | `workspace-write` |
| turn sandbox type | `readOnly` | `workspaceWrite` |
| writable roots | none | resolved working-resource lease only |
| provider network | denied | denied |
| approval policy | `never` | `never` |
| undeclared requests | reject | reject except declared observe-and-stop extensions |

### Codex command and file approval target

The separate [native trusted-project posture](../operations/codex-trusted-project.md)
binds ambient authority and supports initial local command decisions on exact
`0.179.0`, including both the local unauthenticated path and the separately
opted-in ordinary signed-in ChatGPT path approved by Tom on 2026-12-25.
`swallowtail-adapter-codex` publishes the typed extension namespace accessor
and decision constants for those initial local decisions only—not general
per-command prompting or privilege escalation—without adding protocol or
authority, altering wire behavior, or widening either provider-enforced profile
or `codex_provider_request_extensions()`. The bounded approval prohibition
below governs both existing provider-enforced profiles.

Tom's target is trusted repository authoring through both Claude Agent SDK and
ChatGPT-backed Codex app-server. The Codex profiles above keep approval at
`never`. Their fake app-server fixtures exercise refusal, cancellation,
correlation, stale replies, and simulated ordinary work. The fixture shell and
file edit run in a disposable directory and supply no Codex sandbox evidence.

In Codex 0.174.0 and 0.179.0, `accept` maps to `ReviewDecision::Approved` for
the pending action. Command approval can cover an already escalated command or
a network request. `availableDecisions` lists the choices the client may present
and can be absent. Seeing `accept` in that list gives no guarantee about the
sandbox or network on the attempt. The reply uses the original JSON-RPC request
ID, including its scalar type. Codex routes the pending command decision to the
event turn and `approvalId` when present, falling back to `itemId`. File approval
routes to the pending patch's `itemId`. Its request has no `availableDecisions`
and carries no patch body or effective sandbox. The patch approval path passes
`grantRoot: null` in both versions. A non-null `grantRoot` asks for a session-long
write root and must be refused for bounded workspace access.
[0.174.0 protocol](https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/app-server-protocol/src/protocol/v2/item.rs),
[0.179.0 protocol](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server-protocol/src/protocol/v2/item.rs),
[0.179.0 response handlers](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/bespoke_event_handling.rs#L1994-L2115),
[0.179.0 patch approval](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/tools/approvals.rs#L934-L974).

The 0.174.0 retry path can carry a human or hook decision into a retry with the
sandbox removed. In 0.179.0 a sandboxed command requires a fresh decision before
an unsandboxed retry, using a distinct `approvalId` on the same item. The same
patch or an already escalated command can still reuse approval under the retry
conditions. A fresh decision therefore identifies a separate action without
establishing that action's containment.
[0.174.0 retry](https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/core/src/tools/orchestrator.rs#L457-L522),
[0.179.0 retry](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/tools/orchestrator.rs#L455-L519).

Bounded opt-in is blocked on exact-route evidence that one decision covers an
immutable command or patch and that the executor retains the one leased root,
denied network, and the same sandbox on every attempt. The decision would have
to bind the live session, turn, item, typed request ID and any `approvalId`, be
consumed once, and expire on resolution, cancellation or turn close. Reject
unknown scope, unsandboxed execution, additional permissions, root widening,
network approval, policy amendments and session grants. The approval envelopes
in these releases do not establish the required authority for either method.

The pinned Darwin offline context observations and ordinary command and patch
executor traces are recorded in
[Research 515](../../research/515-codex-native-workspace-context.md).

### Codex credential-free account and model preflight

On the exact qualified `0.179.0` local `codex.app-server` route, the adapter
exposes an explicit, read-only, credential-free RPC preflight
(`CodexPreparedIntegration::preflight_chatgpt_model`) on the real prepared/RPC
connection without altering existing default read-only or bounded-workspace
session request shapes:

1. `config/read` (`includeLayers: false`, optional working-directory scope) to
   verify the effective `model_provider` is first-party OpenAI (`"openai"` or
   omitted default) and that no endpoint URL override redirects it
   (`openai_base_url` or `model_providers.openai.base_url` non-empty, or
   `chatgpt_base_url` set to anything other than Codex's packaged first-party
   `https://chatgpt.com/backend-api/` default, with or without trailing slash).
2. `getAuthStatus` with `includeToken: false` and `refreshToken: false` to
   observe `authMethod` and `requiresOpenaiAuth` without requesting or
   retaining `authToken`.
3. `account/read` with `refreshToken: false` to observe account type,
   `requiresOpenaiAuth`, `userId`, `planType`, and experimental
   `workspaceRouting.chatgptAccountId`.
4. `model/list` (`includeHidden: false`, bounded pagination with repeated-cursor
   and page-limit rejection) to observe whether the requested model and
   optional reasoning effort are listed.

Rules and boundaries:

- **No secrets or raw identifiers.** The preflight sends `includeToken: false`
  and `refreshToken: false`, discards `authToken`, and never persists or emits
  `account.email`, `account.workspaceName`, raw `userId`, raw
  `chatgptAccountId`, or custom endpoint URLs in public records or default
  diagnostics. Stable account identity is represented solely as a
  domain-separated SHA-256 fingerprint whose diagnostic form is a truncated
  redacted token (`sha256:...`). Swallowtail requests no token refresh and
  dispatches no prompt, but cannot guarantee that Codex `0.179.0` performs zero
  background token refresh (via `auth_manager.auth()` inside `getAuthStatus`)
  or zero routing network traffic (via `account/read` workspace routing
  discovery).
- **Bounded typed outcomes.** Preflight distinguishes unauthenticated state,
  API-key auth, externally supplied token modes (`chatgptAuthTokens`,
  `agentIdentity`, `personalAccessToken`, and `headers` including its real
  `account: null` projection), non-OpenAI providers (third-party
  `model_provider`, `requiresOpenaiAuth: false`, `amazonBedrock`, `gcp`, and
  `bedrock*` including when `account/read` returns an RPC error under an
  OpenAI-auth provider), redirected endpoint overrides (`openai_base_url`,
  `model_providers.openai.base_url`, or non-default `chatgpt_base_url`, without
  echoing the URL), missing `userId`, workspace or unknown plans lacking
  `workspaceRouting.chatgptAccountId`, conflicting `getAuthStatus` and
  `account/read` evidence, pinned-account mismatch, `account/updated`
  invalidation, `account/updated` or inbound decode failures, unlisted model,
  unsupported reasoning effort, RPC rejections, and malformed wire payloads.
- **Listing is not entitlement.** A `model/list` hit records catalog visibility
  and declared reasoning effort options only; it never proves account
  entitlement, quota, or effective execution.
- **Pump-level invalidation and `workspaceRoutingReady` re-verification.** The
  app-server RPC pump tracks `account/updated` notifications and decode
  failures continuously (during preflight, between turns, and during active
  turns) rather than dropping them. Because Codex `0.179.0` emits
  `account/updated(authMode=chatgpt, reason=workspaceRoutingReady)` on normal
  startup routing resolution, preflight restarts the read sequence on the same
  connection up to a fixed bound, compares non-PII identity across reads, and
  fails closed if identity diverges or the bound is exhausted. All other
  `account/updated` notifications and decode failures invalidate immediately.
- **MP-06 continuity blocker on `0.179.0`.** In pinned `openai/codex`
  `rust-v0.179.0` (`def35dcf1e9d26e96d542cbe87d9db15d088cb6b`),
  `v2/account.rs` `GetAccountResponse` carries no `authMode` or auth
  generation, `model-provider/src/provider.rs` projects managed ChatGPT,
  `chatgptAuthTokens`, `agentIdentity`, and `personalAccessToken` into the
  same `Account::Chatgpt` variant, and `v1.rs` `GetAuthStatusResponse` carries
  no `userId`, workspace ID, or auth generation; `account_processor.rs` and
  `account_processor/workspace_routing.rs` serve the two RPCs independently.
  Swallowtail must not infer atomic same-account continuity from RPC ordering,
  repeated reads, or absence of `account/updated` notifications.
  [0.179.0 account types](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server-protocol/src/protocol/v2/account.rs#L659-L667),
  [0.179.0 auth status](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server-protocol/src/protocol/v1.rs#L194-L214),
  [0.179.0 getAuthStatus](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/request_processors/account_processor.rs#L1141-L1213),
  [0.179.0 account/read](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/request_processors/account_processor/workspace_routing.rs#L270-L315),
  [0.179.0 provider projection](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/model-provider/src/provider.rs#L725-L742).
- **Login constraints leave MP-06 open.** Stdio startup validates auth
  configuration and constructs an auth manager. Managed loads and external
  auth validation apply the allowed methods and the intersection of forced
  and managed workspace allow-lists. `forced_login_method = "chatgpt"`
  selects the Codex-backend family, which includes external ChatGPT tokens,
  headers, Agent Identity and personal access tokens. A singleton
  `forced_chatgpt_workspace_id` limits the eligible workspace, which can
  contain multiple people. `config/read` reports merged configuration
  without binding it to a current owner or later turn.
  [0.179.0 stdio startup](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/lib.rs#L607-L612),
  [0.179.0 policy intersection](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/config/src/auth_policy.rs#L10-L60),
  [0.179.0 auth checks](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/login/src/auth/manager.rs#L1450-L1504),
  [0.179.0 auth family](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/protocol/src/auth.rs#L53-L63),
  [0.179.0 config read](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/config_manager_service.rs#L157-L172).
- **Plan, dispatch and resume.** A fresh `account/read` provides plan metadata
  from the effective provider's cached account for that observation.
  `turn/start` checks the retained provider against current managed
  requirements. Inference resolves auth and workspace routing per request,
  with separate runtime auth and provider bearer paths. First-party managed
  preparation retries credential rotation and refuses an owner change within
  preparation. Its starting owner comes from Codex's current auth state.
  Stored and running resume use a creator check restricted to
  `cli_resume_account_check`, `codex-tui` or `codex_exec`, a local rollout,
  creator tags and comparable cached ChatGPT auth. Swallowtail's client is
  outside that check. The check compares cached auth at resume time.
  [0.179.0 turn admission](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/request_processors/turn_processor.rs#L658-L677),
  [0.179.0 request auth](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/model-provider/src/request_setup.rs#L29-L79),
  [0.179.0 request routing](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/model-provider/src/request_setup.rs#L139-L192),
  [0.179.0 request preparation](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/model-provider/src/request_preparation.rs#L12-L51),
  [0.179.0 native resume check](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/request_processors/thread_resume_account.rs#L12-L45).
- **Enforcement and recovery can change state.** TUI and exec startup
  enforcement can sign out on a forced-method or forced-workspace mismatch,
  clearing ephemeral and configured credential stores. Stdio startup uses the
  auth manager path above. Managed refresh can reload by workspace account ID,
  publish changed auth or persist a rotation. External refresh validates
  method and workspace before committing new auth. Native workspace switching
  checks the active managed session and eligible target, pauses admission and
  unloads threads before a change, and can persist, reload or roll back
  credentials. Swallowtail leaves these controls unused for the gate.
  [0.179.0 CLI sign-out](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/login/src/auth/manager.rs#L1544-L1683),
  [0.179.0 guarded reload](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/login/src/auth/manager.rs#L3131-L3167),
  [0.179.0 refresh and persistence](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/login/src/auth/manager.rs#L3930-L4054),
  [0.179.0 switch eligibility](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/login/src/auth/manager/workspace_switching.rs#L113-L152),
  [0.179.0 switch handling](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/request_processors/account_processor/workspace_switching.rs#L305-L360).
- **Required continuity capability.** The provider needs to expose a
  credential-free binding from one auth snapshot covering managed ChatGPT
  mode, stable person, selected workspace and effective provider route. It
  must reject stale or mismatched bindings before open, resume or prompt
  dispatch, including after refresh, relogin or switch. An execution-host
  equivalent would need to attest and enforce those same properties for the
  actual process and request lifetime. Matching login constraints, pinned
  identity, observed plan and model listing still leave the gate unverified.
- **No public always-failing verified session mode.** While MP-06 remains
  unprovable, Swallowtail exposes no public *verified* trusted ChatGPT
  session-open mode. That prohibition governs the stricter verified
  subscription route, which remains unchanged: the production behavior on the
  verified path is the public read-only preflight (`preflight_chatgpt_model`)
  and continuous pump-level tracking in `RpcConnection`. Preflight returns a
  bounded typed `Unverified` outcome carrying only truthful non-PII observed
  evidence and naming the MP-06 blocker, closes and joins the connection, and
  produces zero `thread/start`, `thread/resume`, or `turn/start` effects.
  Refusal, cancellation, and deadline paths likewise close and join the
  connection with zero prompt effects. Session-open/resume gating, turn-start
  account guards, and client-side resume drift checks for the verified route
  remain test-only scaffolding (`#[cfg(test)]`) pending upstream MP-06 closure
  and are not connected to production verified session open, resume, or turn
  dispatch.
- **Approved ordinary signed-in native project route (2026-12-25).** Tom
  answered “Yes” on 2026-12-25 to “Do you approve this ordinary signed-in Codex
  route?”. This authorizes a separate, explicitly opted-in ordinary signed-in
  native trusted-project session path on exact qualified `codex.app-server`
  `0.179.0` using an existing first-party Codex-managed ChatGPT login, native
  project context and initial local command approvals under
  [Contract 017](017-provider-owned-session-load-replay-and-host-containment.md)
  and [Contract 033](033-harness-configuration-posture.md). It must require
  first-party effective config and endpoint, coherent unmasked account and
  managed auth observations, recheck before open, resume and turn dispatch,
  bind host, instance, root, profile, observed identity and workspace to the
  attachment, refuse conflicting auth, silent fallback and observable drift
  (including expiring stale grants while pending), perform no token requests,
  credential custody, explicit refresh, login or account switch, and surface
  truthful redacted observations with explicitly unknown account continuity,
  entitlement and effective metering before any prompt. It leaves the stricter
  verified subscription route (`preflight_chatgpt_model` returning MP-06
  `Unverified` with zero thread/turn effects), the local unauthenticated
  native path, and all defaults unchanged, and carries no release approval.
  Operational details live in
  [codex-trusted-project.md](../operations/codex-trusted-project.md).
- **Explicit signed-in native read-only configuration.** The same first-party
  managed sign-in can select an ambient native checkout with a read-only
  filesystem lease, native read-only sandbox and `Never` approval. The
  adapter checks the effective policy, refuses observable inherited authority
  that can widen it, and issues a mode-specific resume binding. Host launch
  review covers ambient rules that app-server cannot attest. See the
  [read-only project contract](../operations/codex-trusted-project.md#explicit-signed-in-read-only-project).

### Codex native workspace discovery

The internal discovery component targets the exact `codex.app-server` 0.179.0
wire contract. Its caller owns an already initialized, independently isolated
connection and a live, host-issued read-write filesystem lease for the
operation. The lease, host-approved canonical repository root and explicit
canonical cwd must agree. Cwd may be a descendant of the root through ordinary
directories. A nested repository marker, alias or unrelated path is refused.
The caller owns process cleanup and lease release, including closing the
connection after an interrupted RPC.

Read effective configuration for that cwd before forcing one `skills/list`
reload. The effective configuration must match the host's reviewed startup
configuration, including an explicit model from session flags, `never`
approval, workspace-write with no extra roots or temp exceptions, denied
network, disabled search, hooks, apps and plugins, and explicitly disabled MCP
entries. Repository recognition accepts the implicit marker or the pinned
release's explicit singleton `[".git"]` default. Other marker lists are
refused. Unknown or unreviewed settings and inherited model selection block
admission. This inspection assumes the host has already controlled startup
inputs and config layers. It cannot undo effects of starting a process with
ambient settings.

The list must contain one error-free entry for the bound cwd and exactly the
approved enabled repository descriptors. The initial scope covers root
`.agents/skills/<name>/SKILL.md` and a single direct directory link from
`.agents/skills/<name>` to in-root `system/skills/<name>`. The provider must
report the canonical descriptor. Relative references are explicit host-selected
inputs, resolved beneath that canonical skill directory. Parent traversal
is refused even when its destination stays within the leased repository.
Reject duplicate, escaped, retargeted, dangling or unverifiable entries.
Bound path depth and length, descriptor and reference counts, text size,
and RPC waits.

An offline fixture demonstrates a separate exact-file host manifest bound to
the lease and discovery snapshot. It returns approved repository text to the
host and leaves descriptor-local discovery authority intact. The integration
boundary and remaining host requirements are recorded in
[Research 515](../../research/515-codex-native-workspace-context.md#individually-approved-host-reads).

This profile accepts descriptor-only skills. Verify the absence of
`agents/openai.yaml` under the canonical skill directory before and after
discovery and again before use or resume. Refuse a present file or an
unverifiable path, including a linked `agents` directory. Codex can load tool
dependencies and invocation policy from that file. Independently refuse list
rows with tool dependencies, interface or plugin metadata, or unknown fields.
An omitted or null dependency field and an explicit empty tools list carry
no dependency authority. [Pinned skill loader](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/ext/skills/src/loader/discovery.rs#L182-L206),
[pinned list projection](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/request_processors/catalog_processor.rs#L20-L64).

Capture local file identity and bounded text fingerprints through the lease
before and after discovery. Before any use or resume, repeat the check against
the original snapshot, including a fresh config read and list. The
`skills/changed` notification invalidates that snapshot even during discovery.
An absent notification supplies no freshness evidence. A fresh snapshot after
invalidation is a new discovery result and does not repair the old one.

Project instruction provenance follows root-to-cwd order, with
`AGENTS.override.md` taking precedence over `AGENTS.md` in each directory.
An empty selected file shadows its sibling and contributes no source.
Discovery refuses paths or totals outside its bounded instruction profile.
Existing thread evidence can be checked for the exact cwd, one runtime root
and ordered `instructionSources`. These sources report provenance. They supply
no evidence of prompt delivery, invocation, native relative-resource use or
model compliance. Session admission must check the effective thread approval
and sandbox policy separately.

The component creates no provider trust and grants no capability. The host
must independently confine native filesystem and process access and keep the
leased discovery inputs stable across checks and use. Filesystem snapshots
and RPC listings cannot enforce either boundary. Bounded trusted session enablement
still requires executor containment evidence. The separate ambient
[trusted-project posture](../operations/codex-trusted-project.md) uses native
project context under explicit host trust.

#### Opt-in evidence on a signed-in trusted project

An attached signed-in native session on exact 0.179.0 can inspect its own
connection through `discover_native_context`. Both read-write and read-only
modes offer it on Unix hosts. Opening, resuming and prompting perform no
discovery. The isolated-connection preconditions above do not hold for this
ambient launch, so the evidence makes a narrower claim:

- Reuse the leased file capture, canonical descriptor, reference, metadata
  and invalidation rules above. The cwd is the leased checkout root.
- Accept one link from `.agents/skills/<name>` whose lexical target is a
  directory inside the checkout, and read only that lexical path. The
  provider-reported path must match it, so a chained link whose on-disk
  resolution differs is refused by that comparison. Refuse escaped or
  unverifiable targets.
- Recheck managed sign-in, account identity and mode configuration first.
  Require effective project trust recorded for the exact root, the `.git`
  marker, no fallback instruction names, and an instruction limit that covers
  the captured files. Compare no other ambient setting.
- Require the thread's reported in-checkout instruction sources to equal the
  captured root chain. Allow one leading `AGENTS.md` or `AGENTS.override.md`
  source at any absolute path outside the checkout and disclose only that it
  was observed. The observation withholds its path and does not establish
  that the file belongs to the user or any other owner.
- Verify only skills the caller names. Refuse a name that is missing,
  disabled, repeated anywhere in the list, outside repository scope, or
  reported at another path. Count other rows without naming them.
- Refuse during an active turn. Bind evidence to the issuing connection and
  repeat every check on revalidation. A resumed session needs new discovery.

The caller passes the host services that authorize bounded reads through the
session's lease. Evidence exposes checkout-relative paths and selected skill
names. It exposes no setting, file text, account detail or unrelated path.
Discovery never writes trust, injects context or gates a turn. Listing and provenance leave
model invocation unverified.

### Codex opt-in strict turn observation

On the exact qualified `0.179.0` local `codex.app-server` route, callers may
explicitly opt into strict turn observation via
`CodexSessionProfileInput::with_strict_turn_observation()` or
`CodexAppServerDriver::with_strict_turn_observation()`. Omission preserves all
default behavior on every version and route. Non-`0.179.0` versions fail closed
before process start. Opting in grants no new authority, opens no trusted
ChatGPT session mode, and does not relax MP-06.

When opted in:

- **Effective model drift at open, resume, and load.** `thread/start` and
  `thread/resume` responses must carry an effective `model` matching the
  preflight-bound `model_id`. Missing or drifted effective model evidence fails
  closed (`swallowtail.codex.app_server.effective_model_drift`) before
  returning a session handle, releasing the process and working-resource lease
  cleanly. Per-turn `effort` is sent on `turn/start` rather than on
  `thread/start` or `thread/resume`, so open/resume does not reject a thread
  whose default `reasoningEffort` differs from the session's per-turn option.
- **Exact active conversation correlation and child isolation.**
  `model/rerouted`, `item/completed`, `error`, and `turn/completed` must match
  the active `(threadId, turnId)`. Unrelated `threadId` or `turnId` values fail
  closed (`session_id_mismatch`, `lifecycle_owner_mismatch`, or
  `turn_id_mismatch`). Notifications for admitted child threads stay isolated
  to their active child turn and never fail, reroute, or complete the root turn.
- **No silent model substitution or fallback.** A matching `model/rerouted`
  whose `fromModel != toModel` or `toModel != requested_model` latches a
  provider failure (`swallowtail.codex.app_server.model_rerouted`), discards
  buffered output, suppresses any further `OutputDelta`, `OutputAvailable`, and
  root assistant-message `Activity` events on that turn, and forces
  `TerminalOutcome::output()` to `None` even if
  `turn/completed(status="completed")` arrives later. The adapter never retries
  with a fallback model.
- **Typed failure distinction.** Using only supported `0.179.0` typed wire
  evidence (`willRetry`, `codexErrorInfo`, and schema-valid `turn/completed`
  carrying `turn.id`, `turn.items` array, and `turn.status`) without echoing
  raw provider prose or identifiers:
  - `error(willRetry=true)` is non-terminal progress (`RuntimeEventKind::Progress`).
  - `error(willRetry=false)` and `turn/completed(status="failed")` classify
    quota/spend limits (`usageLimitExceeded`, `sessionBudgetExceeded`,
    `apiKeySpendLimitExceeded`, `projectSpendLimitExceeded`,
    `organizationSpendLimitExceeded`, `gatewaySpendLimitExceeded`) as
    `swallowtail.codex.app_server.quota_exceeded` (`FailureKind::QuotaExhausted`),
    rate limits (`rateLimitExceeded`) as
    `swallowtail.codex.app_server.rate_limit_exceeded` (`FailureKind::RateLimited`),
    and entitlement/access denials (`modelNotFound`, `unauthorized`,
    `policyCapacityUnavailable`, `cyberPolicy`, `inferenceHookDenied`) as
    `swallowtail.codex.app_server.entitlement_denied` with their exact
    `FailureKind`.
  - Unsolicited `turn/completed(status="interrupted")` (neither caller
    cancellation nor turn deadline) fails as
    `swallowtail.codex.app_server.turn_interrupted` with `output == None`;
    caller-requested cancellation remains `TerminalStatus::Cancelled` and
    elapsed deadlines remain `TerminalStatus::TimedOut`, both with
    `output == None`.
  - Missing terminal evidence (connection EOF without matching `turn/completed`)
    fails as `swallowtail.codex.app_server.missing_terminal_evidence` with
    `output == None`, never releasing unconfirmed output.
  - Duplicate or unowned terminal notifications fail closed
    (`swallowtail.codex.app_server.duplicate_terminal_notification` /
    `unexpected_terminal_notification`). A bounded history of locally
    interrupted turns (caller cancellation or elapsed deadline resolved before
    wire `turn/completed`) accepts one schema-valid delayed `turn/completed`
    cleanup receipt for that exact `(threadId, turn.id)` — including while a
    subsequent turn is active — without contaminating the next turn; any
    malformed receipt, second receipt for that turn, or unowned terminal fails
    closed.
- **Account invalidation while active.** An `account/updated` notification that
  logs out, switches auth mode, carries a missing/unknown reason, or fails wire
  decoding invalidates the active turn without exposing account identifiers,
  discards buffered output, suppresses post-invalidation output, and causes
  subsequent `start_turn` calls on that session to fail closed before
  `turn/start`. Same-owner `account/updated(authMode=chatgpt,
  reason=workspaceRoutingReady)` allows the active turn to finish and requires
  re-verification before any subsequent `start_turn`.
- **Exact limits.** Strict turn observation observes only the wire frames
  emitted by `codex app-server` on the active stdio connection. It does not
  prove upstream account entitlement ahead of execution, does not close MP-06,
  cannot unsend `OutputDelta`, `OutputAvailable`, or assistant `Activity`
  snapshots already delivered before a mid-stream `model/rerouted`,
  `account/updated`, or non-retryable error latch arrived (suppression applies
  after the latch), orders pump-observed `account/updated` recording against
  active-turn installation while `turn/start` request construction and async
  stdin write follow afterward, and does not alter ordinary streaming, cleanup,
  cancellation, or subsequent turn reuse when no failure or invalidation
  occurs.

### Codex post-resume dynamic-tool editing boundary

On exact qualified `0.179.0` local `codex.app-server` (`openai/codex`
`rust-v0.179.0`, commit `def35dcf1e9d26e96d542cbe87d9db15d088cb6b`, Darwin
arm64 binary SHA-256
`dff4bebb18d09865a49a8175b4872cbeebeef752e60cdce0d061fa94ad5ab7bf`):

- **Persistence and fresh-process restoration.** `thread/start` validates
  `ThreadStartParams.dynamicTools`
  ([`validate_dynamic_tools`](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/request_processors/thread_processor.rs#L419-L560))
  and persists them in `CreateThreadParams.dynamic_tools` ->
  `SessionMeta.dynamic_tools`
  ([`session.rs`](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/session/session.rs#L1292),
  [`protocol.rs`](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/protocol/src/protocol.rs#L3683),
  [`recorder.rs`](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/rollout/src/recorder.rs#L985-L989)).
  Core-internal `Op::ReplaceDynamicTools` (`RolloutItem::DynamicToolsUpdated`)
  and compaction (`compacted.resume_metadata.dynamic_tools`) are not exposed
  over app-server JSON-RPC. `ThreadStartParams.isolatedDynamicTools` requires
  an ephemeral thread (`SessionIsolation::Explicit`) and `thread/resume`
  refuses it
  ([`thread_processor.rs`](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/request_processors/thread_processor.rs#L5030-L5033)).
  On fresh-process `thread/resume`, `ThreadResumeParams` carries no
  `dynamicTools` field (nor do `ThreadForkParams` or
  `ThreadSettingsUpdateParams`); `thread_resume_inner` loads
  `InitialHistory::Resumed` and `Session::new` copies
  `initial_history.get_dynamic_tools()` (`latest_dynamic_tools`) into
  `state.persisted_dynamic_tools` and `state.session_configuration.dynamic_tools`
  ([`thread_processor.rs`](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/request_processors/thread_processor.rs#L4295-L4315),
  [`session.rs`](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/session/session.rs#L1808-L1815),
  [`history/src/lib.rs`](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/history/src/lib.rs#L780-L782)).
- **Missing provider capability.** `ThreadResumeResponse`,
  `ThreadReadResponse`, `ThreadListResponse`, `ThreadForkResponse`, and
  `Thread` expose zero dynamic-tool fields (no names, descriptions,
  `inputSchema`, `outputSchema`, `deferLoading`, namespaces, digest, revision,
  or count;
  [`ThreadResumeResponse`](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/request_processors/thread_processor.rs#L4868-L4890)).
  `DynamicToolCallParams` (`item/tool/call`) carries only `threadId`, `turnId`,
  `callId`, `tool`, `arguments`, optional `namespace`, and optional
  `resultFormat`. `Thread.path` is `[UNSTABLE]`, nullable, and points to
  provider-private storage that cannot prove live
  `session_configuration.dynamic_tools`.
- **Session memory vs persisted definitions vs proven host authority.**
  Provider session memory (`session_configuration.dynamic_tools`) and persisted
  rollout definitions (`SessionMeta.dynamic_tools` / `DynamicToolsUpdated` /
  compaction metadata) are invisible over `0.179.0` RPC and never constitute
  proven host authority. Swallowtail cannot validate provider-retained
  definitions on `0.179.0` and must not silently rebind or accept unsolicited
  `item/tool/call` requests for former dynamic tools.
- **Testable rebinding contract.** Safely rebinding provider-retained dynamic
  tools on `thread/resume` without redeclaration requires provider-attested
  full active tool definitions on `thread/resume` (or atomic redeclaration on
  `ThreadResumeParams`), exact identity agreement across session, thread, root,
  lease, host, provider, model, policy, and full tool-definition identity
  (`type`, `name`, `description`, `inputSchema`, `outputSchema`,
  `deferLoading`, namespace/set), plus fresh host authorization with zero
  approval carryover. Altered, omitted, unknown, stale, or ambiguous
  definitions must fail closed; any subsequent discovery, root, thread, or
  lease drift revokes rebinding immediately. Read-only versus bounded
  semantics, default guards, and MP-06 `Unverified` refusal remain unchanged.
- **Smallest supported `0.179.0` continuation.** Tool-free `resume_session`
  (`thread/resume` with `excludeTurns: true`) preserves the actual conversation
  with no history replay and no silent new thread. When the original session
  opted into `with_user_input_exchange()`, the resumed tool-free session can
  continue exchanging typed user-input questions (`item/tool/requestUserInput`
  -> `CallbackRequestKind::HarnessUserInput`) under fresh host replies, while
  still refusing dynamic-tool redeclaration
  (`swallowtail.codex.preparation.resume_tools_unsupported`) and unsolicited
  former tool calls
  (`swallowtail.codex.app_server.callback_tool_undeclared`). Question exchange
  grants no file-editing authority.

### Other provider mappings

For attached OpenCode HTTP on the v2 server:

- harness isolation is `AmbientHost`; Swallowtail does not own or sandbox the
  attached OpenCode server
- the host-resolved working-resource filesystem value becomes the explicit
  OpenCode session location; SSE is correlated by the exact session and inbox IDs
- session creation sends ordered permission rules that deny `*`, then allow
  only `read`, `glob`, and `grep` for `*`
- shell, edit, task, skill, question, external-directory, web-fetch, web-search,
  and future permissions remain denied by the catch-all rule
- no consumer tool declarations or provider-request extensions are supported
- an unexpected permission or question event triggers native session abort and
  terminal failure; the driver never approves or answers it
- consumer-mediated sessions opt into one-shot permission and ordered form
  exchange
- import leaves the provider's ordered permission rules intact. Interactive
  load and resume require the retained rules to match the selected callback
  posture. The driver rechecks those rules before each prompt.

The first Gemini ACP driver is also `AmbientHost`. Plan Mode, denied permission
requests, and bounded read callbacks remain exact provider and host policies,
but they do not constrain every direct filesystem or child-process path in the
Gemini CLI process.

Claude Agent ACP keeps two distinct ambient profiles. Interactive sessions
retain `ResourceAccess::Read` and the exact `Read`, `Glob`, and `Grep` tool
set. A structured conversion run requires `ResourceAccess::ReadWrite`, adds
only `Edit` and `Write`, verifies the session advertises `acceptEdits`, and
selects that mode before its one prompt. The resolved working resource becomes
the process working directory and lease authority, but `AmbientHost` still
makes it a location rather than a containment boundary. Both operation shapes
reject and stop on unexpected permission requests by default. Either may
explicitly bind `ConsumerMediated` approval and the exact
`acp/session/request-permission` exchange; an interactive selection is frozen
for the session and inherited by every turn.

Tom's 2026-11-12 ruling (decision `43ddf3d5-e62b-4516-8546-e53137b320be`,
version 2) preserves the provider's inherited
`permissions.denyInsteadOfPrompting` setting for affected newer Claude Agent
ACP versions under a distinct behavior revision. When the provider denies a
tool before offering `canUseTool`, the adapter must not invent a permission
request; a turn may continue with that denial. Earlier qualified versions
retain their existing revisions. The guarded admission declares
`claude-agent.acp.guarded-permission-inheritance-v8` and binds it into the
compound recipe policy. It is not projected as qualified by a stock version
observation or by fake proof. The first affected hop and each newer claim
still require exact selected-path and artifact evidence; the ruling alone
does not qualify them or authorize an unsolicited provider turn.

Attached session close owns local HTTP/SSE work only. It does not call OpenCode
instance dispose, authentication, configuration, share, or server lifecycle
routes.

Provider-specific fields stay inside the adapter. Common policy remains
provider-neutral.

For Kimi Code local server, ambient read-write execution remains explicit and
unsandboxed. The default prepared session uses approval posture `Never` and
rejects provider requests. A caller may instead opt into
`ConsumerMediated` with the exact Kimi approval and question request
namespaces. Kimi `manual`, `auto`, and `yolo` permission modes remain
provider-specific choices; Swallowtail does not infer or silently escalate
between them. Approval bodies remain bounded adapter extensions. Questions
project into the typed common user-input record only when lossless. The
consumer owns every response decision.

## Identity And Redaction

Access policy, harness-isolation posture, request, session, turn, callback,
provider session, provider turn, execution-host, and resource-lease identities
remain distinct. Consumer task, work-item, mandate, review, and receipt ids do
not enter Swallowtail contracts.

Public events and default diagnostics never contain raw paths, prompts,
provider envelopes, tool bodies, approval bodies, user-input bodies, stdout,
stderr, or credentials.

## Acceptance

- default read-only sessions retain their existing exact request shape
- ambient harness execution is valid, explicit, and never described as a
  bounded filesystem profile
- provider- and host-enforced isolation are opt-in exact capabilities
- write access is explicit in policy, capability requirements, and resource
  resolution
- one authorized resource is the only writable root for a bounded profile
- approval, isolation, filesystem, provider network, search, callback, and
  deadline dimensions cannot imply one another
- unsupported or mismatched dimensions fail before provider work
- observed provider requests stop safely without consumer authority
- every outcome exposes joined cleanup separately
- local services cannot execute a remote-authoritative resource
