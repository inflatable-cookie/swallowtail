# Codex native trusted project

The explicit native project posture targets qualified local
`codex.app-server` **0.179.0**. A host-approved canonical checkout is the cwd
and sole declared runtime workspace root. This selects Codex's normal project
instructions and skills. The host reviews and authorizes the checkout and
the native launch configuration before starting app-server.

Public native preparation requires the `LocalUnauthenticated` credential
mechanism. A ChatGPT subscription access profile is refused at preparation.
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
callback at the checkout cwd. The command is the provider's display text.
The decision covers the pending callback once. It carries no immutable
executor digest or sandbox attestation. A new retry approval ID, additional
permissions, managed network context, a policy amendment, an ambiguous
command or a session grant remains outside the exchange. The file request
supplies no patch body or effective policy and stays closed. Ordinary native
patches follow the effective launch policy. A denial of a callback cannot
undo effects that occurred before the request.

[Research 515](../../research/515-codex-native-workspace-context.md) records
the pinned discovery observations and the command, patch and retry source
traces. Bounded approval still needs executor-bound one-action evidence in
Contract 013. MP-06 still blocks a verified ChatGPT plan route.

## Operator decision for ordinary native sign-in

The smallest contract decision is whether to admit a distinct host-approved
native posture for existing Codex-managed ChatGPT sign-in on the first-party
route with explicit disclosure of what is known. `getAuthStatus` reporting
`chatgpt` is an observation of the credential source at that instant.
`account/read` reports the account shape and plan at a separate instant,
and that shape is shared by several credential sources. Effective provider
and endpoint configuration, observed plan and catalog visibility are
separate from account continuity, entitlement, execution and metering.
`SubscriptionAllowance` is the configured metering posture for preflight.
The replies establish no effective charge or allowance. The decision would
need to permit the disclosed unknowns for open, resume and turn dispatch
and specify which observations qualify the managed source and first-party
provider and endpoint. Conflicting, masked or drifted observations would
still refuse. Exact host and checkout binding, approvals and cleanup would
remain required. The decision would cover existing sign-in under Contract
017. Launching login or switching accounts requires separate authority.

Verified MP-06 requires a credential-free provider binding from one snapshot
of managed auth mode, stable person, selected workspace and effective
provider route. It must reject stale or mismatched bindings before open,
resume and prompt dispatch, including after refresh, relogin or workspace
switch. An execution host would need to attest and enforce equivalent
properties for the process and request lifetime. Any stronger plan or
metering claim needs evidence of entitlement or effective charging tied to
that binding. The [MP-06 contract](../contracts/013-interactive-session-access-policy.md#codex-credential-free-account-and-model-preflight)
owns the upstream evidence and the current read-only preflight boundary.

## Executable evidence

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
