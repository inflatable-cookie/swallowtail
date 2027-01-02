# Claude Agent SDK Prepared Integration

Use the prepared facade for the Claude Agent SDK sidecar route: Anthropic's
official TypeScript Claude Agent SDK running inside a host-owned Node sidecar
over the private strict LF-JSON wire
`swallowtail-claude-agent-sdk-jsonl-v1`. The application provisions the exact
approved Node runtime, the source-tagged sidecar entry point, the exact SDK
package with its peer dependencies, and the platform package carrying the
native binary through a host-approved interpreted-script launch recipe;
preparation binds the configured instance, exact version bindings, restrictive
policy, preflight plan, and session request.
New to the shared vocabulary? Read [Key Concepts](key-concepts.md).

The route is `claude-agent.sdk` in `swallowtail-adapter-claude-agent`, with
driver ID `swallowtail.claude-agent.sdk`. It is Unix-only: see
[Supported Platforms](#supported-platforms). Choose it for one fresh read-only
interactive session on the user's own Claude subscription, with streamed
output, identity-and-lifecycle activity, consumer-mediated tool admission, a
permission mode selected at open and changeable mid-session, a supported-model
catalogue, confirmed-or-typed-fail model changes, optional open-time effort,
optional provider-owned persistence with replay-free resume, bounded session
listing, interrupt, optional consumer-declared stdio MCP servers, and a host-owned descendant-tree close. The default profile
is read-only and non-persistent; an explicit profile may admit writes or Bash
only with a read-write working resource lease, and may bind declared stdio MCP
servers beside the Copy session profile. Reject it when the application
cannot provision the Node runtime, sidecar asset, SDK package, and platform
binary, or needs load with replay, fork, provider-session management, usage
pipeline detail or current context occupancy, thinking control, managed or
SSE/HTTP MCP, MCP resources or prompts, hooks, plugins, skills, subagents,
checkpoints, or terminal execution. Those are
later layers or separate routes, not withheld defaults.

`claude-agent.sdk` is the sole remaining Claude route (`claude-agent.acp` was
cut in `0.10.0`; `claude-code.headless` and `claude-code.response-only` were
cut in `v0.8.0` and remain recoverable from tag `v0.7.1`). It reaches the
native binary only through the official SDK wrapper and is versioned on the
SDK axis. The package and native axes are coupled but never equal: `0.3.284`
declares native `2.1.284`, so a Claude Code qualification never transfers to
this route and this route's qualification never transfers back.

## Subscription Authority

Claude plan usage draws from the user's own subscription limits and may
continue on credits managed by that same account. Anthropic's
Help Center article explicitly includes third-party applications and still
pauses its earlier proposal. [Research 505](../research/505-claude-agent-sdk-0-3-337-identity.md#subscription-authority)
records the `2026-12-07` check. Re-read and freeze the statement before
publishing a support claim, before a release that first ships this route,
and before any Agent SDK Contract 029 checkpoint. Stop qualification if
Anthropic changes the current subscription terms.

### Trusted workspace opt-in policy

For the planned trusted workspace opt-in, the host explicitly selects the
Claude plan policy and verifies the native first-party plan login for the
prepared launch. At open and resume the policy admits the same verified
account with credits enabled, disabled, absent or unknown. Claude can continue
on account-managed credits or stop when allowance runs out during a turn,
retry or resume. Swallowtail does not query balances, add a consent prompt,
purchase or enable credits, change settings, or substitute the account,
model or route.

The host supplies the workspace root, action policy and scoped delegated
lease. Trusted admission requires Swallowtail to verify the effective native
Claude plan source on the actual prepared query before its first prompt. A
resume also requires a provider-backed match to the original account. Native
enforcement must prevent a running query from sending requests after its
source or account changes. The qualified SDK pair lacks these guarantees,
so the trusted-workspace policy remains a target. The prepared facade uses
the first-party readiness checks below.
[Trusted workspace contract](../knowledge/operations/claude-agent-sdk-trusted-workspace.md#host-selected-claude-plan-policy)

## Credential Non-Custody

Swallowtail never holds the subscription credential.

1. The user runs the official Claude Code login out of band. Swallowtail does
   not perform, wrap, or drive it, and the SDK exposes no login function.
2. Credentials stay in the official Claude credential store, reachable only by
   the native binary, which authenticates itself. The sidecar passes an
   explicit non-secret, currently macOS-shaped allowlist (`HOME`, `PATH`,
   `TMPDIR`, `LANG`, `LC_*`, `USER`, `SHELL`, terminal labels, and required
   macOS essentials) and no API key. HOME dependence is a local host
   observation; a Linux pass covering `LOGNAME`/`XDG_*` is required before
   making a Linux claim. First-party OAuth therefore belongs to that native
   binary rather than to Swallowtail.
3. Swallowtail leases a delegated credential reference that exposes no secret,
   and passes no credential over the sidecar wire.
4. The current prepared open requires `apiProvider: "firstParty"`. The
   sidecar projects `subscriptionTypePresent`, `tokenSourcePresent`, and
   `apiKeySourcePresent` as observational booleans, plus one closed
   key-source tag. A delegated-cloud label
   fails its provider check. The wire refuses account identity fields.

Two mechanical rules make this checkable rather than reviewable. The sidecar
imports the `.` SDK entry point only — the `/bridge` and `/browser` subpaths
declare raw access tokens, minted worker credentials, and OAuth credential
messages, and any reference to them fails the build's identity test. And
`Options.env` is always set explicitly, because omitting it inherits the
parent environment and would silently switch the access profile if
`ANTHROPIC_API_KEY` were present.

## Inspect Auth Before Prompting

`ClaudeAgentSdkSessionHandle::auth_evidence()` reports what this launch showed
about its auth. Call it after open or resume and before `start_turn`. It sends
nothing.

- `instance_id()` and `access_profile_id()` name the profile you selected.
- `api_key_source()` is what the launch reported: `NotReported`,
  `NoneReported`, `Named` or `Inconclusive`.
- `effective_metering()` is `EntitlementMetering::Unknown` in every case. The
  maintained SDK pairs have no supported pre-prompt billing signal.

Show billing as unknown. A missing key is not proof of plan billing. If your
policy requires plan auth, `Named` is a reason to close the session without
prompting. Swallowtail applies no such policy itself. The
[prepared example](../../crates/swallowtail-adapter-claude-agent/examples/prepared_claude_agent_sdk.rs)
shows that check, and the
[evidence contract](../knowledge/operations/claude-agent-sdk-trusted-workspace.md#pre-prompt-auth-evidence-contract)
defines each value and its limits.

## Supported Platforms

Contract 019 requires the launch recipe to state exactly whether the host can
attest tree emptiness or only root completion, and permits the latter only as an
explicit platform-qualified degraded boundary.

The execution host retains a process-group owner on Unix, so the declared
descendant termination attempt reaches the tree for as long as the session
lives. Windows terminates a tree by request without retaining ownership of it,
so once the Node root exits there is no owner left to make that attempt
through. This route therefore declares Windows unsupported: the addable row
reports `Unsupported` and `open_session` refuses before any process starts.

Unix is supported under the accepted root-only degraded posture: the host can
make the termination attempt and observe root completion, but cannot attest
owned-tree emptiness, so close reports `Degraded` rather than `Clean`. Neither
posture is inferred from a successful close; both are stated up front.

## Explicit Inputs

Admission requires an admitted instance record for the `claude-agent.sdk`
addable route carrying opaque host-owned references only:

- a launch-recipe reference binding the approved Node runtime and sidecar
  entry point (`LocalExecutableLaunch::interpreted_script`)
- an environment reference whose approved body carries
  `CLAUDE_AGENT_SDK_SIDECAR_SDK_MODULE` (the exact `.` entry path),
  `CLAUDE_AGENT_SDK_SIDECAR_NATIVE_BINARY`, and
  `CLAUDE_AGENT_SDK_SIDECAR_MANIFEST`
- a delegated subscription credential reference
- an open `Deadline`, which bounds open, startup, and readiness against the
  host clock

`ClaudeAgentSdkSessionPreparation::from_admitted` lifts those references into
the explicit preparation input without exposing paths, environment values, or
credential bytes. Direct construction takes the same pieces explicitly:
configured-instance identity and revision, execution host, launch target,
environment, credential, access profile, model route, model, working-resource
reference, request identity, and the open deadline. This layer admits no
session options.

Preparation currently assigns `Ready` to credential and runtime readiness and
`Allowed` to endpoint authorization without observed or caller-asserted evidence.
The Nucleus access-evidence follow-up from `swallowtail#389` tracks explicit
provenance under [Contract 037](../knowledge/contracts/037-prepared-consumer-integration.md#access-evidence-and-provenance).

The compile-tested
[`admitted_claude_agent_sdk` example](../../crates/swallowtail-adapter-claude-agent/examples/admitted_claude_agent_sdk.rs)
walks the whole composition: admit the route with the three opaque references
above, lift the record with `from_admitted`, bind the mediated-stdio
registered-tool preparation through the registered-tool entry, and open. It spends
no live route.

Swallowtail does not choose the model, account, credential, workspace, Node
runtime, SDK package, native binary, or fallback route, and never installs,
vendors, updates, repairs, or redistributes any of them.

The host binds task, process, time, credential, and working-resource services.
The default working resource is read-only. An explicit write or Bash profile
asks for a read-write lease; `ProviderSuppressed` configuration is not a
sandbox.

## Version Posture

Five separate axes carry qualified-only claims. Package, native, and Node each
have independently maintained version segments. Wire and sidecar source remain
exact one-point claims. The open path has one narrow observation-only exception
for a newer Node runtime that passes the sidecar floor:

- `claude-agent.sdk.package`: `@anthropic-ai/claude-agent-sdk`
  `0.3.284..=0.3.356`, excluding `0.3.297`, `0.3.298`, `0.3.313`,
  `0.3.320`, `0.3.338`, `0.3.342`, `0.3.343`, and `0.3.344`.
  [Research 472](../research/472-claude-agent-sdk-0-3-317-qualification.md#claims-and-preserved-boundaries)
  records the first three gaps and
  [Research 480](../research/480-claude-agent-sdk-0-3-322-identity.md#decision)
  records `0.3.320`.
- `claude-agent.sdk.native`: `2.1.284..=2.1.356`, coupled point-for-point to
  the package version by each shipped `manifest.json`. Native points without
  a published SDK pair are excluded, including `2.1.338`, `2.1.342`,
  `2.1.343`, and `2.1.344`.
  [Research 472](../research/472-claude-agent-sdk-0-3-317-qualification.md#claims-and-preserved-boundaries)
  records the first three gaps and
  [Research 478](../research/478-claude-code-response-only-2-1-322-identity.md#official-identity)
  records `2.1.320`.
- `claude-agent.sdk.node`: maintained Node `22.23.2..=22.23.3` (satisfying the
  upstream Node requirement; Research 387)
- `claude-agent.sdk.wire`: exact `swallowtail-claude-agent-sdk-jsonl-v1`
  (opaque)
- `claude-agent.sdk.sidecar`: the exact source-tagged sidecar revision
  (opaque)

The `2026-11-03T08:45:56Z` npm re-probe found `latest` and `next` at package
`0.3.317`,
whose embedded manifest identifies native `2.1.317`. Research 472 records the
exact artifacts for every published hop `0.3.296` through `0.3.317` and
classifies each adjacent selected-surface hop: the option
defaulting, the selected `Query` method bodies, the argv builders, and the
`SIGTERM`/`SIGKILL` cleanup bodies are identical at every hop after tokenizing
the minified output, and the exact per-hop string ledger adds no route flag.
Sidecar configuration and the
public route mapping remain compatible, so the package and native claims now
qualify every published point through `.317` on the existing behavior revision.
The Node, wire, and sidecar source axes remain separate and unchanged. Research
416 remains the historical `.294` stop record and Research 420 the `.294`/`.295`
qualification.

Research480 freezes SDK0.3.318/.319/.321/.322 and their matching native binaries.
[Original qualification on trusted disposable Linux x64 and Darwin arm64](../knowledge/operations/claude-agent-sdk-trusted-qualification.md)
executes every frozen pair and the0.3.317 control through the selected SDK options
and shipped sidecar. The maintained map includes those four exact pairs.
[Research 505](../research/505-claude-agent-sdk-0-3-337-identity.md) binds
the fifteen later pairs through `0.3.337`/`2.1.337` to their official artifacts.
[Research 516](../research/516-claude-agent-sdk-0-3-356-identity.md)
binds the next fifteen published pairs through `0.3.356`/`2.1.356`.
Package/native v1 extends through `0.3.318`/`2.1.318`. The later published
pairs use v2. The default pair is `0.3.293`/`2.1.293`.

### Permission behavior revisions

Two behavior revisions belong to this route. `claude-agent.sdk-v1` is the
package/native revision through318 and the wire revision the sidecar reports.
`claude-agent.sdk-v2` is the revision that preserves an inherited,
administrator-tier `permissions.denyInsteadOfPrompting` denial, chosen by Tom in
decision `d5a14f90` v2 and recorded in
`tests/fixtures/claude-agent-sdk-v2/managed-denial-contract.json`.

The reasons a distinct revision is needed: the setting first appears in SDK
`0.3.319`; `settingSources` selects only the user, project and local tiers, so
this route's `[]` does not exclude the administrator tier; the SDK parent tier
stays empty because `Options.managedSettings` is never set, so no
`--managed-settings` reaches the native; and a managed denial answers a
prompt-requiring call without a `can_use_tool` request.

Under v2 a consumer may rely on four things, and nothing more:

1. a managed denial never becomes a host permission request;
2. a call the host never mediated is never reported as admitted or
   host-decided;
3. a managed tool denial does not itself end or fail the turn; completion
   follows the native result;
4. a callback-mediated denial stays distinguishable by its callback record and
   its recorded decision.

Real native observations now prove the selected managed-denial branch on both
platforms: no callback, no owned Write effect, continued output and joined native
close. User settings remain excluded by `settingSources: []`. Package/native
claims adopt v2 from319; Node, wire and source-tag claims retain v1. The tests
exercise a prompt-requiring owned Write and retain the shared source binding;
they do not claim separate execution of every possible tool class.

The extension's declarations add settings rows, capability strings, hook
failure policy gates (`onFailure` with `hook_on_failure_supported`/`hooks_applied`),
new message variants, cache-creation usage splits, and SDK-internal git and
MCP name-parsing constants, while the SDK also adds a nested-session argv
detection predicate (`--sdk-url`). This route projects only the four bounded per-turn usage
counters and account-presence labels; it sends no pasted-content field, sets
`hooks: {}`, and uses only explicitly declared stdio MCP servers. Unknown
message variants project as unknown and are dropped. Required MCP
servers request loading, optional servers may use tool search, and every tool
call remains subject to the existing per-call mediation. These SDK changes add
no route capability, permission, setting source, or lifecycle operation.

Two evidence limits belong to this family and must not be papered over. The
npm tarball digest is the sole package identity: npm carries no `gitHead`,
the tarball is staged from a private monorepo, and the public GitHub
repository holds no SDK source. Research 420 compared the exact
published tarballs and their selected source bytes; Research 472 tokenizes each
published bundle and freezes an exact per-hop string ledger. The upstream changelog is
context, not a shipped-behavior oracle. The embedded native source for the
private build commits is also unavailable in the public repository. The exact
native package manifests bind the point; per Research 367 no platform binary
is downloaded for hop walks. Static inspection is not runtime evidence.
Shipped declarations alone are
not runtime evidence either — the manifest's tested-wrapper list is stale.
Only runtime `capabilities` observed from first-turn `system/init` may be
treated as behavior.

At open, the sidecar resolves the package manifest from the host-supplied SDK
module path and the shipped native manifest from the host-supplied manifest
path. Preparation selects an exact coupled package/native point with
`ClaudeAgentSdkSessionPreparation::with_package_native_pair`; the finite
`ClaudeAgentSdkPackageNativePair` table covers `0.3.284`/`2.1.284` through
`0.3.356`/`2.1.356` over every published SDK point. The pair is an opaque struct
over one static row. `maintained()` lists the current rows in publication
order. `from_package_version` or `from_versions` selects an exact tuple.
The released `MAINTAINED` array contains the fifty pairs through `.337`. Existing callers retain the `.293` pair by default. The
driver takes both expected versions from the prepared plan and passes them in
its private launch messages. Before constructing the SDK query, the sidecar
checks that the selected pair is maintained, the loaded package metadata has
that exact package version, and the shipped manifest has that exact native
version. The open evidence reports the loaded package and native identities;
neither value is inferred from an opaque launch target or sidecar constant. A
readable identity that differs from the selected pair fails with typed
`sdk_version_mismatch` or `native_version_mismatch`; its bounded
`InterfaceVersion` observation carries declared and loaded package/version
labels. A missing, malformed, or otherwise unreadable manifest fails with
typed `sdk_identity_unverifiable` for package metadata, or a bounded native
manifest failure, before the SDK is constructed. Research 416 records the
original ten exact pairs and their provider-free proof; Research 420 pins the
new `.294` and `.295` artifacts and proves only those new pairs through the
prepared facade and shipped sidecar, including rejection of mismatched,
missing and unreadable identities before SDK construction.

In `0.7.0`, `ClaudeAgentSdkPackageNativePair` is a struct backed by a static
table. To migrate a variant reference from tagged `v0.6.0`, replace
`V0_3_284Native2_1_284` with
`ClaudeAgentSdkPackageNativePair::from_package_version("0.3.284")` and handle
the optional result. `with_package_native_pair` retains its selection
semantics. `DEFAULT` still selects `.293`, and `maintained()` preserves the
tagged pairs and their order.

The point moved three times already: `0.3.258` was qualified first, Research 280
rebound both coupled axes to `0.3.259` after a full package-tree inventory,
Research 315 rebound them to `0.3.270` across the nine published hops
`0.3.260..=0.3.270` (gaps `0.3.262`, `0.3.264`), and Research 367 rebound them
to `0.3.284` across the thirteen published hops `0.3.271`–`0.3.278` and
`0.3.280`–`0.3.283` (gap `0.3.279`). Research 416 extends the same coupled
axes across every published hop `0.3.285..=0.3.293`; selected wire, lifecycle,
permission, usage, configuration, and tool behavior remains compatible. It
preserves the `0.3.284`/`2.1.284` baselines and existing claim ids. The
`0.3.293` point came from npm `latest` and its exact wrapper manifest, not the
installed Claude Code host; it is no longer the current npm stable after the
Oct 8 movement described above. The sidecar admits optional
`McpServerStatus.source` as a
discarded declared key. The newer SDK's `alwaysLoad` metadata can defer
prompt-time loading by explicit server choice; required servers in this route
still request loading and remain mediated. Research 301 registered-tool live
acceptance remains exact to `0.3.259`/`2.1.259`.

## Assistant Text Timing

By default, output arrives with complete SDK assistant messages. Opt into
incremental text with SDK `0.3.337` and native `2.1.337` on the shipped
sidecar. Apply the option to the application's `ClaudeAgentSdkSessionPreparation`.

```rust
use swallowtail_adapter_claude_agent::sdk::{
    ClaudeAgentSdkPackageNativePair, prepare_claude_agent_sdk_session,
};
use swallowtail_runtime::SessionOptions;

let pair = ClaudeAgentSdkPackageNativePair::from_package_version("0.3.337")
    .expect("qualified SDK 0.3.337 / native 2.1.337 pair");
let prepared = prepare_claude_agent_sdk_session(
    preparation.with_package_native_pair(pair).with_incremental_text(),
    SessionOptions::default(),
)?;
let mut session = prepared.open_session(host_services.clone()).await?;
let mut turn = session.start_turn(turn_request, host_services.clone()).await?;
let mut events = turn.take_events().expect("new turn owns its event stream");
```

Consume `RuntimeEventKind::OutputDelta` from `events` in order. A complete
message supplies any unseen text after partial output and supplies the
whole text when the SDK emits no fragments. The existing callback exchange
still handles tool admission. The option is fixed by preparation, and
persistence still requires `with_persist_session(true)` on the session
profile. Same-host registered-tool resume requires the predecessor's exact
plan, including its text selection.

[Contract 044](../knowledge/contracts/044-observable-agent-activity-and-disclosure.md#prepared-claude-sdk-incremental-text)
defines the extension check and output bounds. The public integration test
uses the shipped Node sidecar and an owned fake SDK that releases the first
snapshot only after the consumer observes a text delta.

## Inspect Observable Activity

Read `prepared.evidence().observable_activity()` before opening or resuming.
The profile describes the turn stream for the exact prepared versions and
options. Incremental text adds its extension to the interface basis. Both
text modes expose provider-unspecified assistant identity and lifecycle, with
visible text on `OutputDelta`.

If your UI requires consumer-owned tool activity, apply this constraint to
the preparation that carries your registered-tool selection.

```rust
use swallowtail_core::{ActivityKindClass, CapabilityConstraint};

let preparation = preparation.with_observable_activity_constraints([
    CapabilityConstraint::ObservableActivityKind(ActivityKindClass::ConsumerOwnedTool),
]);
```

Preparation fails before effects if the profile lacks a requested constraint.
With a qualified selection, the route advertises consumer-owned tool
observations for exact selected names. Read `prepared.registered_tools()` for
the selection itself. Provider tool-call ids pair starts with results. The
activity carries the bounded tool label, while admission and dispatch use their
existing channels.

[Contract 044](../knowledge/contracts/044-observable-agent-activity-and-disclosure.md#prepared-claude-sdk-activity-profile)

## Trusted Project Selection

By default, the prepared route binds
`HarnessConfigurationPosture::ProviderSuppressed`, passes
`settingSources: []` and `skills: []`, and withholds native `Skill`. To let
Claude discover a trusted local checkout's project instructions and local
skills natively, opt in with `with_trusted_project()` on SDK `0.3.337` and
native `2.1.337`:

```rust
use swallowtail_adapter_claude_agent::sdk::{
    ClaudeAgentSdkPackageNativePair, ClaudeAgentSdkPermissionMode,
    ClaudeAgentSdkSessionProfile, ClaudeAgentSdkTool,
    prepare_claude_agent_sdk_session,
};
use swallowtail_runtime::SessionOptions;

let pair = ClaudeAgentSdkPackageNativePair::from_package_version("0.3.337")
    .expect("qualified SDK 0.3.337 / native 2.1.337 pair");
let profile = ClaudeAgentSdkSessionProfile::new(
    [
        ClaudeAgentSdkTool::Read,
        ClaudeAgentSdkTool::Glob,
        ClaudeAgentSdkTool::Grep,
        ClaudeAgentSdkTool::Edit,
        ClaudeAgentSdkTool::Write,
        ClaudeAgentSdkTool::MultiEdit,
        ClaudeAgentSdkTool::Bash,
    ],
    ClaudeAgentSdkPermissionMode::AcceptEdits,
)?;
let prepared = prepare_claude_agent_sdk_session(
    preparation
        .with_package_native_pair(pair)
        .with_session_profile(profile)
        .with_trusted_project(),
    SessionOptions::default(),
)?;
```

`with_trusted_project()` binds `HarnessConfigurationPosture::Ambient` under
[Contract 033](../knowledge/contracts/033-harness-configuration-posture.md),
admits `Skills` and `ContextFiles` in `HarnessRpcPolicy` (keeping
`Extensions`, `PromptTemplates`, and all background actions disabled), keeps
`AmbientHost` filesystem isolation distinct, and binds sidecar extension
`claude-agent.sdk.trusted-project-v1`. On the sidecar it passes
`settingSources: ["project"]`, omits `skills` (no explicit `skills: []` and
no SDK-generated `allowedTools`), leaves `systemPrompt` unset (no preset),
and adds native `Skill` to `tools` without changing `ClaudeAgentSdkTool`.
Existing `read_write(AcceptEdits)` still excludes `Bash`; `Bash` stays
independently explicit via `ClaudeAgentSdkSessionProfile::new` with normal
`canUseTool` forwarding. Built-in agent inventory remains distinct from
callable `Agent` / `Task` (`Task` stays disallowed), and native project
discovery stays separate from `with_selected_skill_bundle()`.

Preparation refuses `with_trusted_project()` with a registered-only binding.
Project settings can run hooks, credential helpers and `env` changes outside
registered approval. Carry a skill into a registered-only session with
`with_selected_skill_bundle()`.
[Evidence and missing guarantees](../knowledge/operations/claude-agent-sdk-trusted-workspace.md#effective-policy-and-indirect-effect-controls)

Selecting `settingSources: ["project"]` trusts the selected checkout and its
ancestry, including project `CLAUDE.md` (and any symlink or `@` import it
uses), ancestor instructions, `.claude/skills` and relative references, and
project settings such as settings hooks and permission rules. User and local
settings remain unselected, and account controls, managed policy, and the
plan-auth admission limits in
[Trusted workspace contract](../knowledge/operations/claude-agent-sdk-trusted-workspace.md#prepared-with_trusted_project-contract)
are unchanged.

For an in-place draft on an explicitly trusted checkout, use the profile
above and keep the prepared session open across both turns. The
[consumer procedure](../knowledge/operations/claude-agent-sdk-trusted-workspace.md#using-the-public-prepared-route)
covers the callback exchange and fresh Bash decisions. The
[checkout proof](../knowledge/operations/claude-agent-sdk-trusted-workspace.md#public-prepared-consumer-checkout-proof)
covers linked instructions and skills, a scripted native Read of the
reference, a denied command with no effect, and separately approved
verification before and after revision.

### Continue a draft on one open handle

On macOS, use the read-only profile and keep the session open across the
draft and revision. Start the draft with its own turn ID. Drain its events,
observe its terminal outcome, and close the turn. Then call `start_turn` with
a fresh turn ID and just the revision instruction. Keep one output buffer
per turn and append each `OutputDelta` once. The SDK query carries the live
conversation. The consumer sends neither the previous prompt nor the previous
answer again.

The [local continuing draft test](../../crates/swallowtail-adapter-claude-agent/tests/claude_agent_sdk_driver/continuing_draft.rs)
runs that sequence through public preparation, the shipped Node sidecar and
`LocalProcessHost` with an owned fake SDK and a synthetic workspace. The
fake holds each complete snapshot until the consumer has received text. It
replays old frames and emits late frames during and after cancellation.
The consumer sees only the expected text in each turn and can start a fresh
turn on the same handle after cancellation settles. After a cancel request,
drain the events, read the terminal, and close the turn before starting its
successor.

The profile exposes `Read`, `Glob` and `Grep` under `default`. The
fixture makes zero tool calls and observes an unchanged workspace. Empty
native admission without registered tools is refused with
`swallowtail.claude-agent.sdk.profile.tool_set_empty`. The fixture sends
`persistSession: false`, receives no public provider session reference or
resume binding, and performs no provider login or native provider launch.
Close the session explicitly with a deadline. The test sees the sidecar root
and its direct synthetic child exit and the leases release. Treat the
resulting `close_root_only_degraded` as root completion with descendant
cleanup unconfirmed. See [Close And The Descendant Tree](#close-and-the-descendant-tree).

## What Open Verifies

Open first constructs the SDK query, performs its bounded initialize exchange,
and uses the bounded `supportedModels()` and `accountInfo()` controls. It reports
`requested-with-supported-list` readiness: the requested model and the
initialize-served supported list are recorded, but open does not await the
async generator or `system/init`. A mismatch in the wire, behavior revision,
SDK package and version, native version, the host-leased working directory,
the exact admitted tool set, the selected permission mode, or account
readiness still fails closed.

The selected model is sent as `options.model`. A non-empty initialize-served
supported-model list constrains the first-turn effective model; an empty list
is treated as unavailable. On the first query command, the
first yielded generator message must be `system/init`; otherwise the sidecar
returns typed `init_missing` (or `initialization_failed` when yielding throws).
That first-turn evidence verifies the leased cwd and effective model, publishes
runtime capabilities, and changes readiness to `confirmed`. A canonical
effective id may differ from the requested alias. A missing effective model or
one outside a non-empty initialize-served supported list fails closed. The exact
qualified Node point is recorded as `Qualified`; a newer runtime that passes
the sidecar's floor is recorded as `UnverifiedNewer` with its observed version.

Command-level sidecar rejections preserve their fixed failure code in the
route diagnostic. Only that bounded code is exposed: sidecar message text,
paths, and account values are discarded.

Any rejection during this first-turn exchange makes the open session terminal.
The original bounded sidecar code remains the first-turn diagnostic; a later
turn fails with `session_rejected_terminal` and names that same code, without
consuming another SDK message or doing provider work. Explicit `close` remains
available for cleanup. The `init_missing` code is reserved for a genuine
first-message shape failure and is never substituted for a recorded rejection.

### Diagnosing a first-turn model rejection

When the first `system/init` model is outside a non-empty supported-model
catalogue, the sidecar emits an opt-in `DiagnosticObserver` debug observation
with kind `InterfaceVersion`, stage `first-turn-model-qualification`, and
correlated code `supported_model_rejected`. Its restricted JSON detail body
contains only the requested and effective model ids (each capped at 128 bytes),
catalogue size, a fixed-length digest of sorted and deduplicated catalogue ids,
requested/effective membership booleans, `sdk.query` as the query source, the
qualification phase, and declared/loaded SDK plus native identity labels.

The digest is a bounded projection, not a catalogue export. Prompts, content,
paths, credentials, full catalogues, and raw SDK error text never enter the
observation. The existing rejection predicate, safe code/message, record
order, and failure response shape are unchanged. Without a registered
observer, the evidence is discarded; it is not persisted. Loaded-module
verification belongs to the later version-identity qualification step.

The query prompt is a session-lifetime async input stream. Each `query`
command queues one `SDKUserMessage` and resolves the next waiting consumer;
the source remains open between turns and ends only during the explicit close
sequence. A provider result projects only sanitized terminal evidence:
subtype, error flag, turn count, duration, and the presence/type of error text;
the error text itself never crosses the sidecar wire.

Every public operation is bounded by a caller-supplied host deadline, and the
bound covers the return, not merely the noticing.

Before any of it, `open_session` takes its cleanup authority. It asks the exact
selected `ScopedTaskService` for three operation-scoped grants — the open
guardian's, the pump's, and the close guardian's — and then *starts* both
guardian tasks, all before it acquires a credential, resolves a working
resource, starts the sidecar, or contacts the provider. A host that cannot
commit those lanes, or cannot create those workers, refuses the whole operation
there, with no effect taken.

Both halves matter and they fail in different ways. The grant is opaque owned
authority, not a boolean support probe, and holding it is what makes the later
handoff non-fallible while the work is still unfinished. Starting the worker is
separately fallible — an operating system can refuse a thread — and a
reservation does not change that, so worker creation happens while the
operation still owns nothing to lose. After open returns, activating the
cleanup guardian is a slot write and a signal: it cannot fail.

- `open_session` runs acquisition, launch, and readiness as one future inside
  the open deadline. Every lease, process, and task is recorded in a host-owned
  guard the instant it is acquired, so expiry can drop the public future without
  stranding a partial open: the guard still terminates and releases, and the
  caller sees `open_deadline_elapsed`, or `open_cleanup_unconfirmed` when
  cleanup could not be confirmed inside the same bound. Claim and cleanup are
  one atomic transition under a single lock, and cleanup takes the ledger only
  after the open future can no longer record, so a recording cannot land on the
  far side of the take and open cannot report success once cleanup has won.
- `start_turn` races the correlated query response against the turn deadline,
  so a sidecar that stops answering cannot hold the public future open.
- Turn cancellation bounds both halves against the turn deadline: the wire
  write, because a stalled write would otherwise hold a public control forever,
  and then the receipt. An unanswered receipt still returns `Requested`, which
  never claims provider truth.
- Session-scope cancellation performs no host call at all. `CancellationControl`
  carries no caller deadline, so an await there would be an unbounded public
  control; instead the request is recorded, the live turn is marked cancelled,
  and the descendant termination is owned by bounded `close`.
- `close` takes the caller's `SessionCleanupRequest` and hands the connection,
  the sidecar process, the pump, any remaining turn-deadline task, and both
  leases to the enclosing guardian **before it returns a future at all**. The
  runtime may refuse an already-elapsed deadline, a missing time service, or
  the wrong host without ever polling that future, and a caller may drop it;
  ownership has already moved by then, so none of those paths can strand live
  state. One deadline covers turn resolution, interruption, the close command,
  host escalation, root observation, the pump join, and both lease releases. No
  stage restarts it, and expiry returns `close_cleanup_unconfirmed` rather than
  extending the public future.

Joining a host task is itself bounded through the task seam rather than
through the join. `JoinedTask::join` may be a blocking observation — the local
host's handle owns its worker thread, and dropping an unfinished handle joins
too — so racing a join future against a deadline is not a bound. The route
waits on `is_finished`/`register_waker` instead and calls `join` only once the
task reports finished.

The guardian still running at the deadline — or when the caller cancels, or
when the runtime rejects the cleanup future — is handed back to the host
through `ScopedTaskService::relinquish`, with the exact selected execution host
and the exact scope its reservation named. That handoff is what dropping a
guard or a guardian does: their `Drop` transfers, because the alternative on a
real local host is a synchronous join of live work on the dropping thread.

Cancellation also *starts* the cleanup rather than merely transferring it.
Dropping a pending `open_session` releases the open guard's own cleanup signal
before the handoff, so the credential and working resource it holds are released
straight away instead of waiting out the abandoned open deadline. Cleanup still
takes the guard's ledger only once the open future's recording lease is gone, so
a release can never precede settlement of what was acquired. What transfers is always the enclosing
guardian, never the pump on its own, so the process and both leases stay with
the work until its ordered cleanup finishes. `AcceptedForReap` is
ownership-transfer evidence only: it is never reported as a join and never
strengthens a cleanup outcome, so a transferred guardian leaves close reporting
unconfirmed cleanup. The host's own reaper shutdown belongs to the
execution-host lifecycle outside this task tree; the route neither calls nor
claims it. A session dropped without close hands its whole state — process,
pump, and both leases — to the same guardian, which skips the cooperative
stages because no caller deadline exists there.

Ambient behavior is suppressed by construction rather than by omission:
setting sources are empty, skills are an explicit empty list (omission is
documented *not* to mean "skills off"), session persistence is disabled unless
the prepared profile opts in, MCP servers are empty unless the prepared
binding declares stdio servers, and plugins, hooks, subagents, and
system prompts are all set explicitly.

A turn handle can request interruption only while its exact query owns the
active slot. Completion expires that control, even if the caller keeps the
handle and its deadline is still open. An interrupt already dispatched holds
successor admission while its receipt is pending within the caller's bound.
The sidecar checks the turn identity and keeps the slot unavailable while the
SDK interrupt is running. Retry a busy start after the interrupt settles.

Runtime-advertised capabilities are recorded and then enforced. An interrupt
receipt is admissible only where the runtime advertised
`interrupt_receipt_v1`. The control rejects a receipt without that advertisement.

For Stop UI, open with `open_route_session`, start with `start_route_turn`,
and keep the value returned by `turn.interruption()`. It identifies the
caller-assigned turn and can be read after turn and session close. Call
`turn.cancellation().request()` for an explicit Stop. Its generic return
value acknowledges the local request. Read `interruption.state()` for the
last proven Claude SDK fact:

| State | Caller handling |
| --- | --- |
| `NotRequested` | No explicit Stop claimed this turn. Handle the terminal and any connection error as observed. |
| `Requested` | Stop claimed the turn. The sidecar acknowledgement may arrive later or be unavailable. |
| `Acknowledged { native_receipt }` | The correlated sidecar response acknowledged Stop. A true bit also records the capability-gated native receipt. |

Keep reading the event stream and the terminal independently. The terminal
can arrive first. The native `error_during_execution` / `aborted_tools`
result remains `ProviderFailed` even for an acknowledged Stop. Show the Stop
and the provider outcome together and retain unrelated error diagnostics. A
host deadline, cleanup interrupt or provider error by itself adds no Stop
evidence.

## Tool Admission And Permission Mode

Tool use is admitted by the consumer, never inferred by the sidecar.

`ClaudeAgentSdkSessionProfile` fixes two things before preparation: the exact
admitted tool set and the opening permission mode.
`ClaudeAgentSdkSessionPreparation::with_session_profile` binds it; omitting it
keeps the unchanged `v0.4.0` profile — `Read`, `Glob`, `Grep` under `default`
mode on a read-only lease — so an existing caller's plan, request, and sidecar
options are identical to `v0.4.0`.

`ClaudeAgentSdkSessionProfile::from_names` is the surface a consumer
configuration reaches. An unknown tool name fails there with
`profile.tool_unknown`, a repeat with `profile.tool_repeated`, and an empty set
with `profile.tool_set_empty` — all before a plan, lease, process, or provider
contact exists. Empty native admission stays invalid unless the session is the
registered-only binding below.

Availability is restricted with `Options.tools`, which carries exactly the
admitted set. `Options.allowedTools` is never set: it auto-allows without
prompting, which would bypass per-use admission entirely. Every admissible tool
the consumer did not admit is added to `Options.disallowedTools` alongside
terminal, notebook, and network tools, which are never available on this route
at all. Bash is available only when explicitly admitted in the mediated
read-write profile. The admitted set is enforced inside the sidecar before any
consumer round trip, so an unadmitted tool is denied without ever being
offered, and the Rust side rejects an out-of-set request as a transport failure
rather than delegating it.

### Permission Modes

Three modes are representable: `default`, `plan`, and `acceptEdits`. Upstream
also declares `bypassPermissions`, `auto`, and `dontAsk`; all three
auto-approve tool use, so none of them is representable in
`ClaudeAgentSdkPermissionMode`, and the sidecar refuses each by name with
`permission_mode_rejected` before the SDK is loaded. A rejection this exact is
what makes "the SDK never sees an auto-approving mode" checkable rather than
reviewable.

The selected mode crosses the wire as `Options.permissionMode` at open and is
confirmed from the sidecar's own echo; a different echo fails open closed.
`ClaudeAgentSdkPreparedSession::open_route_session` returns the route-local
`ClaudeAgentSdkSessionHandle`, which adds `set_permission_mode` to the ordinary
session surface. The change is raced against a caller-supplied deadline, and a
refused, unanswered, or differently-answered change is a typed failure —
`permission_mode_rejected` or `permission_mode_unconfirmed` — never a silent
success. `permission_mode()` reports the last mode that was actually confirmed.

Read the confirmation for exactly what it is. Upstream `Query.setPermissionMode`
resolves without a value, so the sidecar's confirmation means the SDK accepted
the change. It is not an independent observation of provider-effective policy,
and this route does not claim one.

**The `acceptEdits` caveat.** `acceptEdits` auto-approves edits to the working
directory, so edits run without a per-call consumer decision. Bash and other
SDK-emitted permission requests still go through `canUseTool`. That is a
consumer-chosen narrowing of write mediation. It is not the only gap: under
`default`, default-allowed in-workspace native reads may complete without
`canUseTool`. Choose `acceptEdits` only when the consumer accepts that it
will not see each edit before it runs.

### Native mediation limitation

`canUseTool` is a permission request, not a universal pre-tool hook.
Swallowtail still withholds `allowedTools` and still answers every callback
the SDK emits. That does not make every admitted native tool answerable.

Research 303 binds Desktop g02.049's merged successor capsule (SHA-256
`4f23e55c548469ae61666052266497ae70b864566e0e3cc7de1c3a208a777dba`) on SDK
`0.3.259` / native `2.1.259` / Node `22.23.2` / sidecar `0.4.4` / source
`v0.4.4` (`49c9e3b2`). One open under `default` proposed native `Read`, then
a completed activity arrived with zero recorded `canUseTool` callbacks or
allow/deny decisions. The fixture digest stayed
`sha256:b6a98d9ce9a2d9149288fa3df42d377c3e42737afdcdaf714e33c0a100b51060`.
Universal native-tool mediation is unavailable on this tuple.

`permission_exchange` stays Yes for the callbacks the SDK actually offers.
Registered MCP calls remain separately qualified through the Contract 063
before-dispatch bridge. This note does not change matrix Yes/No values,
versions, or ranges.

### Write Tools And The Read-Write Lease

`Edit`, `Write`, `MultiEdit`, and explicit Bash admission are admitted end to
end. Any of them binds
`ResourceAccess::ReadWrite` on the working-resource lease into the plan, the
session access policy, and the `claude-agent-sdk-ambient-read-write` instance
policy. A registered-only session binds the same lease from its explicit
`Read` or `ReadWrite` choice, not from native write-tool admission. The host's own lease must grant exactly that access: a host that
resolves a read-only lease fails the agreement with
`swallowtail.session_access.resource_access_mismatch` before the sidecar
starts, so no write tool ever reaches a read-only working resource. The
read-only default profile is unchanged and keeps the `v0.4.0`
`claude-agent-sdk-ambient-read` policy.

The lease is a location scope under `AmbientHost`. This route makes no
bounded-filesystem claim: Contract 013 keys the consumer-tool exclusion on a
bounded profile's claimed filesystem boundary, and an ambient profile claims
none, so `ReadWrite` may combine with consumer-mediated tool calls here.
Nothing about that admission constrains the provider to the leased root; the
mediation itself is what the consumer relies on.

Each admitted request crosses the wire as a bounded correlated callback in the
route-local `claude-agent-sdk/can-use-tool` namespace. Ordinary callbacks carry
only the tool name. Bash callbacks also carry bounded command and description
views plus a truncation flag; the full input never crosses the wire, the
sidecar retains it privately, and an allow returns that input byte-identically
as `updatedInput`, because `updatedInput` replaces what the provider would
otherwise use — an empty object would silently destroy the command. A
consumer failure, an abandoned turn, or a closed exchange all deny. A request
the sidecar had already written when the turn ended is denied on the wire
rather than treated as a protocol violation: the answer is the same fail-closed
one, and the transport stays usable for the interrupt and close that follow.

The namespace is deliberately route-local: shared permission vocabulary is
orchestrator work once a second provider proves the same semantics.

Terminal, notebook, network, and every remaining later-card tool are outside
this route. Bash is the exception: it needs the explicit read-write profile and
the Contract 023/041 mediated command path above. A capability advertisement is
not admission.

## Model And Effort

Open calls the SDK's `Query.supportedModels()` and exposes its bounded values as
`ClaudeAgentSdkSessionHandle::supported_models()`. The list is runtime evidence;
the route does not maintain a copied model catalogue. A model change is
available through the route-local `set_model` method only when the requested
value is in that open-time list, so an unsupported model is rejected before
`Query.setModel` is called.

`set_model` reports the exact model returned by the sidecar only when the SDK
supplies that value. The qualified SDK declaration through `0.3.356` exposes
`Query.setModel` without a returned model value, so its normal outcome is the
typed `swallowtail.claude-agent.sdk.model_change_unconfirmed` failure. In that
outcome the previously confirmed model remains effective. No requested value
is treated as confirmation.

The profile's optional `effort` selects exactly `low`, `medium`, `high`,
`xhigh`, or `max` in `Options.effort`. `max` is session-scoped and is never
persisted. The handle reports `RequestedOnly` until the first-turn init message
reports the same value, then reports `Confirmed`; missing init evidence is not
upgraded by assumption. The default profile omits the field, preserving the
prior open options byte-for-byte. The pinned SDK has no evidenced mid-session
effort setter, so this route exposes none. `Options.thinking` remains out of
scope.

## Resume And Session Listing

The qualified SDK declaration through `0.3.356` exposes `persistSession`, `resume`, and
`resumeSessionAt` on `Options`, plus the bounded `listSessions` function. The
prepared profile keeps persistence disabled by default. Calling
`with_persist_session(true)` opts into provider-owned retention, adds the
route's `Resume` and `ProviderDurableRetention` requirements, and sends
`persistSession: true`; the default open omits that field. Swallowtail never
reads, rewrites, or reconstructs the provider's session store.

After a persisted session has reported its first-turn `sessionId`, the route
handle exposes that opaque provider reference and an exact
`SessionResumeBinding`. The binding fixes the configured instance, execution
host, model route, model, working resource, and access policy. A matching
prepared session can call `resume_session` to attach without replaying prior
messages, or `resume_session_at` to add one bounded provider message boundary.
Neither operation falls back to opening a fresh session. A boundary is an
additive input, not a request to load or replay history.

Prepared sessions with registered tools selected can issue a resume binding
when persistence is enabled, and `resume_session` and `resume_session_at`
refuse that combination by default before host or sidecar work
(`swallowtail.claude-agent.sdk.unsupported_input`). Calling
`with_same_host_registered_tool_resume()` on `ClaudeAgentSdkSessionProfile` (or
`ClaudeAgentSdkRegisteredOnlyBinding`) alongside `with_persist_session(true)`
opts into the Contract 063 same-host slice for `resume_session` only
(`resume_session_at` still refuses with `unsupported_input`). After verified
clean predecessor close on the surviving host, `resume_session` atomically
consumes the single-use process-local retirement record, verifies exact
conversation, plan, policy, complete registered-tool definitions, issuer, and
canonical root directory identity, opens a fresh bridge lease with a distinct
generation and fresh courier, sends only the new prompt, and requires a fresh
one-use approval for each call. Missing, degraded, or failed cleanup, host
restart, drift, missing persistence, and stale or concurrent replay fail closed.
A binding retains the provider conversation identity and carries no authority
to restore an old courier or approval.

With the shipped `LocalProcessHost`, including the ordinary macOS Desktop
composition, successful root-only close returns
`swallowtail.claude-agent.sdk.close_root_only_degraded`. An opted-in resume
with the issued binding then returns
`swallowtail.claude-agent.sdk.registered_resume_retirement_missing` before
successor host work. Consumers selecting that concrete host can rule out
registered resume before open. The prepared API offers no pre-open eligibility
query. [Local supervisor proof](../knowledge/operations/claude-agent-sdk-trusted-boundary.md#registered-resume-under-local-process-supervision)

Resume derives `cwd` only from the current host-resolved working-resource
lease. The sidecar checks the first-party backend through `accountInfo()`.
After it queues the first prompt, it checks the first-turn `system/init`
for the session ID, leased cwd and admitted key-source label before reporting
confirmed readiness. The Rust route also checks the bound session ID, cwd
and first-party projection. Cwd, source, boundary and unknown-session
failures use typed `resume_*` diagnostics. These are readiness and
transcript-binding checks. Through SDK `0.3.356` / native `2.1.356`, the
prepared stream-json path has no established pre-request original-account
match. The first-turn check occurs after prompt submission.
[Account evidence on the prepared path](../research/516-claude-agent-sdk-0-3-356-identity.md#account-evidence-on-the-prepared-path)

`ClaudeAgentSdkPreparedSession::list_sessions` performs a separate bounded
route-local query. It calls the pinned SDK's `listSessions` with the leased cwd,
a maximum page of 1,000, offset zero, `includeWorktrees: false`, and
`includeProgrammatic: true`. Each returned record is projected to only its
opaque provider session id, the leased cwd, bounded timestamps, and an optional
title. Provider paths, message bodies, and raw store records never cross the
sidecar. A listing is display evidence only: it is not a resume binding or
attachment authority, and it never opens a live provider session or replays
transcript content.

## Client MCP Servers

The qualified SDK declaration through `0.3.356` exposes `Options.mcpServers`, `strictMcpConfig`, and
`Query.mcpServerStatus()`. This route maps only consumer-declared **stdio**
servers. SSE and HTTP configs carry URLs and optional headers; in-process
`sdk` servers execute callbacks inside the sidecar. Neither shape is
representable. Managed MCP (`managedMcpServers`) stays withheld: the route
still passes `settingSources: []`. From `0.3.333`, the SDK defaults to
sending declared stdio MCP configuration during initialize. Earlier
qualified pairs use argv. The prepared route still requires connected
status for each required server and mediates each declared tool call.
The original artifacts from SDK `0.3.323` can attach native metadata to
MCP status rows. The sidecar checks the reported transport when present
and keeps the projected status limited to the declared server and its
connection outcome.

`ClaudeAgentSdkSessionProfile` stays `Copy`. Declared servers live on
`ClaudeAgentSdkMcpBinding`, produced by `with_mcp_servers`. Preparation takes
that binding through `with_mcp_binding`. Omitting it keeps the empty set, so
the default open omits `mcpServers` and never calls `mcpServerStatus`.

Each server names a command, args, env allowlist keys, and the server-local
tools that join the admitted set as `mcp__<name>__<tool>`. Env is built from
the same deny-by-default child allowlist as the native binary: an explicit
object, never omitted `process.env`. Keys outside that allowlist fail at
profile construction. The reserved watcher name `swallowtail-watchers` is
rejected there too.

For Longhorn's `longhorn-agent-control-client` stdio carrier, select `HOME`
explicitly on macOS. `XDG_STATE_HOME`, `XDG_RUNTIME_DIR`, `LOCALAPPDATA`,
`APPDATA` and `TEMP` are outside this route's allowlist. On Linux with XDG
overrides, and on Windows, pass the carrier's non-secret `--state-root` or
`--discovery-dir` argument instead. The carrier reads the bearer from the
app's private discovery file; do not put it in argv or environment variables.
This uses the ordinary consumer stdio placement under Contract 063.

`strictMcpConfig` stays true. Required servers set `alwaysLoad: true` so open
waits for connect; a required server that is not `connected` fails open typed.
Optional servers record `pending` or `failed` in open evidence instead.
`needs-auth` is typed failure: OAuth-backed remote servers are out of scope.
Status evidence carries name, kind, and a typed failure code only.
SDK `.295` may present longer descriptions for optional stdio MCP tools to its
tool-search path. This affects discovery within the server the consumer
already declared; the server set and the route's per-call tool mediation do not
change.

The status rows themselves are the native `mcp_status` rows the qualified SDK
passes through unchanged, and the exact 0.3.293 declaration
(`package/sdk.d.ts:1226`) lets every row carry optional `serverInfo`,
`error`, `config`, `scope`, `source`, and `tools` beside `name` and `status`.
The projection handles that shape: the sidecar admits every
declared optional field, including `source` added at `0.3.274`, and discards
it, so a required connected server stays admitted
however much declared metadata its row carries, and `failed`, `needs-auth`,
and `disabled` rows reach their bounded failure codes instead of collapsing
into `mcp_status_invalid`. The 0.3.323 through 0.3.337 originals add
`transport: "stdio"` as the sole undeclared field the sidecar admits and
discards for those pairs. Other undeclared keys and invalid row counts,
names, or statuses fail the open. Raw error text, configuration, URLs,
headers, paths, and tool descriptions stay inside the sidecar. The Desktop diagnostic (Research 297) and the adapter's bounded regression
fixtures retain the original row-shape contradiction.

Every admitted MCP call goes through `canUseTool` exactly like `Edit` or
`Bash`. `Options.allowedTools` is never set, including under `acceptEdits`.
An unadmitted MCP name is denied inside the sidecar before the host sees it.
An undeclared `mcp__` tool name is refused before the SDK is constructed.

## Registered Tools

The host bridge owns the carrier, mediator, and mediated-stdio proxy. This
route now binds one `RegisteredToolPreparation` into open on the Codex
precedent: `ClaudeAgentSdkSessionProfile::qualify`,
`ClaudeAgentSdkSessionPreparation::with_registered_tools(preparation, host)`
(the openable entry; `with_registered_tool_binding` remains for a binding
that already carries the host), and `ClaudeAgentSdkDriver::with_registered_tools`.

The Copy profile cannot hold the binding. Qualification happens beside it,
the same way declared MCP servers travel on `ClaudeAgentSdkMcpBinding`.
`qualify` admits only `MediatedStdioProxy` over `PrivateLoopbackHttp` with a
resolved `RegisteredToolProxyRecipe`. Host-mediated callback selections stay
on the mediator. Open then requires the local host composition so
prepare can resolve the approved courier path and host-approved environment;
missing host fails typed `registered_tool.host_missing`.

### Registered-only session

`ClaudeAgentSdkRegisteredOnlyBinding` is the zero-native route. It requires a
non-empty qualified registered selection and an explicit `Read` or
`ReadWrite` working-resource lease. Native `new` / `from_names` still reject
an empty tool set. Additive `with_registered_tools` is unchanged: registered
MCP names still append to the native profile, and a mutating registered
declaration does not elevate `resource_access()`.

`ClaudeAgentSdkSessionPreparation::with_registered_only(preparation, host,
access)` is the openable entry;
`with_registered_only_binding` remains for a binding that already carries the
host. Access is the consumer's registered-route choice. It is not inferred
from MCP presence, a carrier spelling, or
`RegisteredToolEffectPosture`. Consumer-declared MCP servers cannot share
this shape.

Open `tools[]` contains only the selected carrier spellings. All seven native
SDK tools — `Read`, `Glob`, `Grep`, `Edit`, `Write`, `MultiEdit`, and `Bash`
— are structurally disallowed. `allowedTools` stays unset. Empty native
admission without this binding fails before a plan, lease, process, or
provider contact. The host lease must match the explicit access exactly.

Prepare mints the bridge lease, generation, secret, and one-shot rendezvous
without waiting, then declares the reserved `swallowtail-registered-tools`
stdio server as a real `McpStdioServerConfig`: command is the resolved
filesystem path, args are the fixed wire tag and rendezvous path, env is the
allowlisted recipe. The provider (or the fake SDK) spawns that child.
Swallowtail never starts or holds a courier `ProcessHandle`. Ready is the
kernel-observed authenticated connect, bounded by `min(open remainder, 10s)`.
That declaration is an internal open server, never a consumer
`ClaudeAgentSdkMcpServer`: the route still rejects that reserved
name. Every registered call still goes through `canUseTool` and the kernel's
live verdicts. Close joins the single listener; Drop hands the lease to the
guardian and does not join on the dropping thread. Omitting the binding keeps
the previous open, including the empty `mcpServers` omission.

For this route, the open deadline ends after acquisition and authenticated
readiness. The registered-tool lease stays live for the SDK session and closes
with that session; an explicit lease deadline, if supplied by a consumer,
continues to bound calls. Each call still has its own caller deadline and the
declared maximum call duration. Other operation-scoped bridge users continue to
apply their operation deadline to calls.

Courier call waiting follows those call and lease deadlines, not the ten-second
opening bound. A call held on host permission waits until its effective
deadline; a settled call error returns once with its JSON-RPC id and the
courier stays usable for later calls on the same lease. Contract 063's
Mediated Courier Call-Wait Boundary has the full rules. An authenticated courier
that stays quiet before SDK permission keeps its lease: the listener has no
idle transport timeout once a frame has authenticated (Contract 063, Idle,
Frame Progress, And Call States). That is offline proof only; live Desktop
proof remains separately authorized.

Activity for a selected registered tool is `ConsumerOwnedTool`; all other tools
are `ProviderOwnedTool`. The label is the full provider name, such as
`mcp__swallowtail-registered-tools__desktop_reconcile`. Use the kind to choose
presentation only. A started or completed activity does not prove a call was
approved or changed anything: use your dispatcher's own record for that. A
denied call completes as `Failed`. After a failed connection or an expired
deadline, an open call has no completion, so show its outcome as unknown
([Contract 063](../knowledge/contracts/063-registered-tool-operation-bridge.md#registered-tool-activity-ownership--2026-12-27)).

If Stop wins a pending SDK approval, a later grant is rejected. A grant
already claimed by the responder can proceed, and the session-lived courier
can still have calls in flight after the turn ends. Use the consumer's
admission and dispatcher records to correlate the runtime turn with the
exact bridge binding and registered call id. Correlate only when your own
records establish the link. The SDK callback id, provider tool-use id and
registered call id come from separate surfaces.

Use dispatcher entry as evidence of dispatch and consumer-owned confirmation
as evidence of a write. If a confirmed edit preceded Stop, retain that edit in
the product history. If you cannot confirm the effect, reconcile using your
own records or resource state before retrying. A failed or cancelled tool or
turn can still have an effect. The Stop observation contains no tool
arguments or results.

Listing refuses a bound selection. Registered resume requires the existing
[same-host opt-in](#resume-and-session-listing). The Contract 061 projection was
qualified on the exact accepted live qualification tuple (Research 301): SDK
`0.3.259`, native `2.1.259`, Node `22.23.2`, the `0.4.4` sidecar source tag,
carrier `swallowtail-claude-agent-sdk-registered-tool-mcp-v1`,
`private-loopback-http` plus `mediated-stdio-proxy`, and MCP `2025-11-25`.
Research 315 rebound the route's wrapper/native axes to `0.3.270`/`2.1.270`,
and Research 367 rebound them to `0.3.284`/`2.1.284`. Research 416 extended
the package/native segment through `0.3.293`/`2.1.293`. The maintained package/native segment now ends at
`0.3.356`/`2.1.356`. The compiled tuple projects unqualified live evidence with the reason `live_tuple_not_compiled` until a separately
authorized live requalification runs on the new tuple. The qualification
additionally requires the compiled tuple to equal the frozen live tuple, so a
rebind can never silently inherit it; off the Darwin arm64 target the
projection publishes the unqualified truth with the reason
`platform_not_admitted`.
The qualified dimensions are exactly what the capsule proved: `ExactOneShot`
one-shot permission (one Allow dispatched `desktop/reconcile` exactly once
with unchanged `{}` and correlated its fixed `{"ok":true}` result; one Deny
completed with zero dispatches; the cancellation and stale/foreign controls
dispatched zero times and ended provider-failed as pass evidence),
`NoProgress`, and `NotCarried` selected-skill delivery. The mediation-kind row
carried route-validation support on the accepted platform and tuple; on the
rebound tuple it is back to `Unknown`/`Unavailable` with the live-tuple
reason. The capsule's cleanup was the accepted Contract 019 route-qualified
degraded macOS posture — reapers joined and no lease, listener, or process
survived — and it is never renamed `Clean`. Deterministic route tests freeze
the source, task, capsule, PR, review, merge, closeout, courier, attempt,
dispatch, and correlation identities; the frozen transcript reproduces the
Allow shape and every zero-dispatch control exactly.

## Failed-Open Receipts

Failed-open receipts turn an opaque live `open_rejected` into typed producer
evidence. `ClaudeAgentSdkPreparedSession::open_route_session_with_receipt`
returns the same failure as `open_route_session` plus one
`ClaudeAgentSdkFailedOpenReceipt`: the underlying route code, the
observation-derived open stage, the exact bounded sidecar subcode when the
sidecar rejected the open command, whether provider readiness was reached,
and what the ordered cleanup observed — resource and credential release, the
owned-tree survivor posture, and, for registered opens, the bridge lease
close (admission frozen, joined calls, listener and registry release). Every
field is an observation, and the cleanup disposition is three-way: a failure
before anything was acquired reports `NotAcquired`, a completed continuation
reports `Confirmed` with its staged observations, and an unconfirmed cleanup
reports `Unconfirmed` with every staged observation absent rather than
invented. Nothing carries paths, endpoints, bearer material, credentials,
environment values, provider content, or sidecar stderr, and none of it is a
support, qualification, or availability claim.

The frozen diagnostic identities stay the reference reproduction (Research
296). Swallowtail source `04e9b2dd9058783b7186a33a6c13dd74882a5925`; Bovine
Desktop Northstar task `0a594fd5-a966-4192-aeb6-fa98f5493d1d`, PR 170
restacked head `bd83f6b038151afd7e51ca19b944b22e9db72799`, independent review
comment `5586693748`, merge `4cf8049762d5e7891d8b1c8c458af0ef85ed97d6`,
closeout `ee47e160ac8e3ec5db1fa5f0444999e5cd630b2d`; capsule SHA-256
`e0460a54776a5644ff2c54bc412a52d81b0d84f04ee34f56971b78181e501433`. Tuple:
SDK `0.3.259`, native `2.1.259`, Node `22.23.2`, sidecar source tag
`swallowtail-claude-agent-sdk-sidecar@0.4.4`, carrier
`swallowtail-claude-agent-sdk-registered-tool-mcp-v1`, `private-loopback-http`
plus `mediated-stdio-proxy`, MCP `2025-11-25`, model `claude-sonnet-5`,
default permission, persistence false, `strictMcpConfig: true`, empty setting
sources, omitted `allowedTools`.

The live capsule could not distinguish construction, initialization, account,
or MCP-status rejection. The provider-free reproduction
(`the_card_132_registered_open_request_yields_a_typed_failed_open_receipt` in
`tests/claude_agent_sdk_driver/registered_tool_route.rs`, with the receipt
shapes in `tests/claude_agent_sdk_driver/open_receipt.rs`) proves the
registered-open request matches that tuple and that the typed receipt
separates every bounded rejection class, deadline, joined cleanup, and
unconfirmed cleanup. The deterministic route identifies no producer defect,
so the live rejection cause stays unresolved without a separately authorized
gate; a future live capsule must record the receipt fields instead of prose.
That gate ran and passed on the exact tuple above: the qualification capsule
(Research 301) qualified both Contract 061 registered-tool cells there, and
this receipt stays the typed producer-evidence surface for any future failed
open. The g05.065 rebind moved the compiled tuple past that evidence, so both
cells are unqualified again until the new tuple's own live gate runs.

## Selected Skill Bundles

The route supports one immutable, already-resolved Contract 063 selected-skill
bundle in a fresh Claude Agent SDK session. The Copy
`ClaudeAgentSdkSessionProfile` carries this content through the additive
`with_selected_skill_bundle(ResolvedSkillBundle)` binding, while preparation
also accepts the direct `with_selected_skill_bundle` and
`with_selected_skill_binding` forms. The low-level driver has the matching
additive methods. Absence keeps the open shape unchanged.

The bundle is a distinct labelled `selectedSkillBundle` open input. Its
identity, provenance, revision, canonical digest, body, and bounded required
reference descriptors cross together; the exact resolved body and reference
bytes are preserved. The bundle is never appended to fixed developer
instructions, per-turn user text, or the working resource, and raw reference
paths or unrelated workspace content do not cross the sidecar. Open rechecks
the digest, UTF-8 text encoding, reference uniqueness, and Contract 063 byte
and count bounds before the SDK is constructed. The provider-free
fixture is `tests/fixtures/claude-agent-sdk-v1/selected-skill-bundle-card126.json`.

The qualified `0.3.293` sidecar has no ambient skill loading: it sends
`settingSources: []` and `skills: []` explicitly. When the selected bundle is
present, the sidecar uses the frozen `Options.systemPrompt` plain-string
surface to carry one labelled JSON envelope under
`<swallowtail-selected-skill-bundle>`. The omitted `systemPrompt` default is
empty, so this mapping adds only that labelled envelope and does not select the
provider-owned `claude_code` preset. The choice is anchored by the
`systemPrompt` evidence in
`docs/research/278-claude-agent-sdk-route-evidence.md` (line 406), the
selected-skill plain-string asset assertion in
`tests/claude_agent_sdk_sidecar_asset.rs`, and the implementation at
`src/sdk/selected_skill.rs`, `src/sdk/driver/startup.rs`, and
`sidecar/claude-agent-sdk-sidecar.mjs`. A tampered, oversized, foreign, or
non-text bundle fails closed; continuation and session listing do not
redeclare-bind a selected bundle.

Contract 061 publishes `registered-tool.selected-skill-bundle` as a
session-start row only for this exact prepared Claude route. That transport
row is available from the provider-free route evidence and stays independent
of the registered-tool route qualification. The provider-spawned
registered-tool carrier and its mediation rows were qualified for the
exact live qualification tuple (see Registered Tools) before the g05.065 rebind moved
the compiled tuple past that evidence; the accepted capsule carried
no selected skill bundle, so the route records `NotCarried` skill
delivery either way. Consumer-declared MCP servers remain a separate input and
topology. This row still does not claim that a live provider followed or
executed the selected content.

## Close And The Descendant Tree

This is the part that differs from every single-process sidecar. The route is
two processes deep — Rust → Node sidecar → native `claude` → whatever that
binary spawns — and the upstream SDK supplies no joined stop. Its cleanup
races a bounded timer inside a swallowed `catch` and discards the outcome, and
its own escalation timers are unreferenced and reach only the direct child.
None of that may be read as evidence that a process exited.

Close resolves any live turn, then hands everything the session still owns to
the enclosing guardian task that open already started. That guardian runs this
order:

1. interrupt a live turn
2. end sidecar input through the explicit `close` command
3. the sidecar joins its own independently retained native child handle to the
   declared 2000 ms bound, which it starts before any other close await so no
   SDK-side drain can consume the bound
4. make the declared descendant termination attempt through host authority
5. observe the root process
6. join the pump and any inherited turn-deadline task
7. release the working-resource lease, then the credential lease

The cooperative stages are raced against the caller's cleanup deadline, so no
single stage can consume the whole budget, and the guardian is a host task
rather than part of the public future: a sidecar that accepts input and never
answers still gets the termination request. Termination, root observation, the
joins, and both releases are unconditional — they belong to the guardian.

The caller waits for that continuation inside its own deadline. If the deadline
arrives first, the guardian is transferred to its owning host and close reports
`close_cleanup_unconfirmed`. No lease is released around still-live work, and
the caller never waits past its deadline for the remainder.

The outcome comes from evidence, never from hope:

| Evidence | `CleanupOutcome` | Meaning |
| --- | --- | --- |
| host attests `OwnedTreeEmpty` | `Clean` | no member of the owned tree remains |
| host attests root completion only, root exit confirmed | `Degraded` | the root exited after the declared termination attempt; descendants stay unconfirmed |
| sidecar observed its native child still running | `Failed` | a descendant survived |
| root exit never observed | `Failed` | cleanup could not be established |

Three rules hold this together.

The sidecar reports only what it observed of its own direct native child. A
claimed exit that carries no observation is discarded, and a handle still
showing a live child is a positive survivor observation, not an absence of
news. A survivor outranks even an emptiness claim: the two cannot both be true.

Only `ProcessTreeCompletion::OwnedTreeEmpty` from the execution host may support
`Clean`. Root exit is not tree completion, and this route never promotes one to
the other, caches root-only evidence as tree-empty, or widens it to another
route or platform.

**On ordinary macOS, `Degraded` is the normal successful close.** No host in
this repository can observe owned-tree emptiness, so the operator
accepted this bounded root-only posture on 2026-09-03. Applications that cannot
accept it should reject the route at selection rather than treat `Degraded` as
noise.

## Failure Diagnostics

Every driver failure is a safe `swallowtail.claude-agent.sdk.*` diagnostic.
Sidecar records are bounded and redacted, and no provider payload, credential,
path, or raw SDK value reaches a public record. Do not parse diagnostic text;
classify on the code.

## Reading a Terminated Session

When a sidecar terminates, the turn carries the stable code
`swallowtail.claude-agent.sdk.sidecar_terminated`. Its safe diagnostic message
also carries the bounded sidecar cause as `sidecar_terminated: <code>`, for
example `unknown_message`, `callback_invalid`, or `internal_error`. The sidecar
message field is validated but never surfaced.

Each `turn_ended` carries the sanitized fields `subtype`, `stopReason`,
`isError`, `numTurns`, `durationMs`, `errorTextPresent`, `errorTextType`,
the validated structured facts `apiErrorStatus`, `terminalReason`, and
`rateLimitStatus`, the fixed result-field presence map, and one validated
per-turn `usage` snapshot.
`errorTextPresent` and `errorTextType`
describe `errors`, legacy `error`, or `result` when `is_error` is true, in
that precedence order; the text itself never crosses the sidecar wire. A present
but malformed `api_error_status` or `terminal_reason` fails closed as
`unknown_message`, exactly like an unmapped message type. A bounded stderr tail may follow the same diagnostic. It uses the route's
fixed diagnostic-word allowlist; all other words and paths are redacted. It
contains only stderr consumed before the terminal record, not a guaranteed
complete native stderr drain or a retry instruction.

Only the documented numeric status classifies. `402` is a
billing/entitlement failure (`provider_billing_unavailable`,
`EntitlementUnavailable`, configuration change required) because the provider
documents `402` as billing-specific. `400` and `429` each mix spend-limit and
non-billing causes, so they keep distinct explicitly mixed route codes
(`provider_invalid_request_or_spend_limit`,
`provider_rate_or_spend_limit`) with no quota classification: neither ever
becomes `QuotaExhausted`. Absent or unlisted statuses stay generic
`provider_failed`. The terminal reason is bounded evidence in the message
only, the rate status is advisory only, and no status or rate notice
authorizes retry, fallback, replay, or account mutation.

Cleanup is independent from the turn. On a degraded or failed
`CleanupOutcome`, its diagnostic includes the sidecar's bounded
`nativeExitObserved`, `nativeExitEvent`, `nativeExitCode`, `nativeExitSignal`,
`sdkTransportCloseRan`, and `closeTimeline` evidence. `Clean` has no diagnostic;
the absence of one is not permission to infer missing evidence.

The pinned SDK's `rate_limit_event` is an information update. A valid required
envelope with status `allowed`, `allowed_warning`, or `rejected` projects only
progress only while a turn is active; between turns it is validated without
emitting a turn event. The latest validated active-turn status also attaches
to that turn's `turn_ended` as `rateLimitStatus`; the state resets at each
turn boundary, so idle or prior-turn notices never contaminate the next
result. Quota, account, timing and session fields are not forwarded. The
SDK's result or query error remains authoritative for turn completion/failure,
so a following provider rejection still fails the turn. The notification itself
does not kill a valid turn or manufacture a retry instruction.

Malformed rate-limit envelopes and statuses, and genuinely unmapped message
types, still terminate as `unknown_message`. The raw type and provider payload
are not included in that safe diagnostic. Provider-free sequence tests qualify
this behavior; they do not establish the cause of a particular live failure.

## Token Usage and Context Window

Each SDK `result` projects its validated main-loop `usage` as one
`ProviderObservation::Usage` for that turn. The route maps `input_tokens`,
`output_tokens`, `cache_read_input_tokens`, and
`cache_creation_input_tokens` to provider-neutral input, output, cache-read,
and cache-write token counts. Input and output are required non-negative safe
integers; absent cache dimensions remain `None`. Invalid values fail closed.
The report is emitted once at the result boundary, including a provider-failed
result that carries usage. Streamed deltas do not carry token usage.

For SDK `0.3.293`, `SDKResultSuccess` and `SDKResultError` document `usage` as
main-agent-loop-only and per-turn for streaming-input sessions; Task subagents,
sidechains, and auxiliary model calls are excluded. `modelUsage` has a
different scope: it is cumulative across turns and includes query-pipeline
subagents, sidechains, and internal calls. The sidecar records only whether
`modelUsage` was present. It does not forward or sum that cumulative map,
`total_cost_usd`, `costUSD`, rate or quota data, `contextWindow`, or
`maxOutputTokens`. Repeated cumulative snapshots are not converted into usage
steps. Each result's per-turn snapshot remains its own observation.

The exact SDK `0.3.293` declaration also exposes
`Query.getContextUsage`, which takes `{detail: 'summary' | 'full'}` and returns
the query's selected `model`,
`totalTokens`, `maxTokens`, `rawMaxTokens`, `percentage`, and context categories.
Summary uses the last response and local estimates; full asks the token-count
API for per-category counts. The SDK's result `modelUsage[model].contextWindow`
is a per-model window value, not current occupancy. `supportedModels()` maps
advertised values to an optional `resolvedModel`, but publishes no window
limit. The sidecar does not call or expose `getContextUsage`, and the prepared
facade has no compatible current-context observation. Desktop can rely on the
route's per-turn token usage only. It cannot derive current occupancy from
those counts or from the result's model/window maximum.

Frozen declaration source and the field-by-field boundary are retained in
[Research 368](../research/368-claude-agent-sdk-usage-and-context-evidence.md).

## Adoption From v0.7.0

| Source | Consumer change |
| --- | --- |
| [v0.7.0](../releases/0.7.0.md) | Select the SDK/native pair with `ClaudeAgentSdkPackageNativePair::from_package_version` or `from_versions`. Registered-tool wiring accepts the courier service port. |
| [v0.10.0](../releases/0.10.0.md) | Use `claude-agent.sdk` for Claude. The generic Claude ACP route is gone, and the direct Claude Code routes were cut earlier. The tag qualifies the SDK/native pair through `0.3.337` / `2.1.337` with named gaps. |
| [`v0.11.0`](../releases/0.11.0.md) | Explicitly select `0.3.337` / `2.1.337` and `with_incremental_text()` for the tested continuing text path, or `with_trusted_project()` for explicit native project instructions and skills on a trusted checkout. Inspect `auth_evidence()` on any opened or resumed handle for the local launch snapshot (effective billing stays `Unknown`). Ship the matching sidecar with the consumer's source revision. `v0.10.0` does not include this API or asset. |

Each opened provider session owns its conversation. Keep the same open
handle for in-memory revision. To retain provider state after close, select
persistence before open and retain the exact plan-bound resume binding
issued by that session. Opening a fresh session or changing providers
starts an independent conversation. The local supervisor cannot retire
an opted-in registered session for same-host resume. Replay, fork and
provider-session management are outside this route. See
[Resume And Session Listing](#resume-and-session-listing).

### Draft authoring with repo skills and a verifier

A text draft and revision can be reviewed in the app. An authoring flow also
needs a verified draft artifact. A candidate is one continuing query with
admitted repo instructions and passive skills, a disposable writable draft
workspace, and a host-owned verifier with a fixed executable, arguments and
cwd. Keep the live workspace and publication outside that boundary. Present
the verified artifact and its diff for separate user acceptance before any
apply or publication step. The isolated leased-checkout experiment exercised
draft, revision and a fixed `check-draft` command on synthetic files.
[Leased checkout evidence](../knowledge/operations/claude-agent-sdk-trusted-boundary.md#leased-checkout-experiment)

The shipped restricted profile disables native settings and skills. Explicit
selected-skill bundles carry resolved text and references. The isolated
native projection proved repo instruction and skill discovery, and showed
that native Skill and Read can skip the permission callback. Project hooks
can run outside the tool gate, and the local working-resource lease gives a
cwd without enforcing filesystem or process confinement. Before activating
authoring, the host needs an immutable admitted instruction and skill
projection, confinement of draft and verifier I/O to the disposable scope,
and enforcement for native actions that bypass callbacks.
[Native boundary evidence](../knowledge/operations/claude-agent-sdk-trusted-boundary.md#observations)

For registered actions, #475 observed a runtime hook `prompt_id` that did
not match the host prompt UUID. In #480, opening assistant tool blocks
correlated with denied callbacks, but later blocks lacked the top-level
prompt UUID and an indistinguishable late callback carried no effect
authority. A tool block or proposal can be displayed on that evidence.
Execution needs its own host-verifiable live-turn binding and fresh one-use
approval for the exact call. These results cover the tested registered MCP
path. Native tool admission has the separate callback and confinement limits
above. Cancel or terminal must revoke pending authority at the effect and
result boundaries. Before accepting a verified draft, the host needs to
confirm that cancelled or late writers cannot change it. Text-frame
isolation and root-only close do not establish that property.
[Continuing action evidence](../knowledge/operations/claude-agent-sdk-trusted-boundary.md#tool-bearing-assistant-frames)

Trusted activation also requires verified native plan auth before the first
prompt, continuity during the query, and an original-account match before
sending a resumed prompt. Those checks are still missing on the prepared
path. The local text proof uses synthetic inputs and carries no activation
authority. [Trusted workspace policy](#trusted-workspace-opt-in-policy)

## Normal Path

See the [admitted `claude-agent.sdk`
example](../../crates/swallowtail-adapter-claude-agent/examples/admitted_claude_agent_sdk.rs)
for the full path a consumer runs: admit the route with the three opaque
references, lift the record with `from_admitted`, bind the mediated-stdio
registered-tool preparation with its proxy recipe, then prepare, open, start
one turn, admit tool use, observe the terminal outcome, and close and read the
cleanup outcome. The route-map
[`prepared_claude_agent_sdk` example](../../crates/swallowtail-adapter-claude-agent/examples/prepared_claude_agent_sdk.rs)
keeps the compact call sequence that starts from an already-constructed
preparation.
