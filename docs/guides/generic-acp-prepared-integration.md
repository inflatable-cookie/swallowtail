# Generic ACP Prepared Integration

Select one descriptor from `swallowtail-adapter-acp`. The twelve generic ACP
descriptors are [Goose](#goose-gooseacp) (`goose.acp`),
[Kiro](#kiro-kiroacp) (`kiro.acp`),
[Cline](#cline-clineacp) (`cline.acp`),
[Deep Agents](#deep-agents-deepagentsacp) (`deepagents.acp`),
[Copilot CLI](#copilot-cli-copilot-cliacp) (`copilot-cli.acp`),
[Gemini CLI](#gemini-cli-gemini-cliacp) (`gemini-cli.acp`),
[Cursor Agent](#cursor-agent-cursor-agentacp) (`cursor-agent.acp`),
[Grok Build](#grok-build-grok-buildacp) (`grok-build.acp`),
[Kimi Code](#kimi-code-kimi-codeacp) (`kimi-code.acp`),
[Claude Agent](#claude-agent-claude-agentacp) (`claude-agent.acp`),
[OpenCode](#opencode-opencodeacp) (`opencode.acp`), and
[Oh My Pi](#oh-my-pi-oh-my-piacp) (`oh-my-pi.acp`). Each keeps its own driver
identity, version axis, qualified releases, and access profile.

## Prepare and open

1. Resolve one host-approved executable and an explicit environment. Use the
   descriptor's `executable_name()`, `release_axis()`, and `access_profile()`
   when building `AcpPreparationInput`. The host keeps control of local
   authentication and configuration. The descriptor sets the access profile
   and the readiness required for preflight. For a credential-bearing
   descriptor, the host supplies the opaque reference before preparation.
   The prepared driver checks that reference against its session plan.
2. Call `prepare_acp(&GOOSE, input, probe, services)` or select `&KIRO`,
   `&CLINE`, `&DEEPAGENTS`, `&COPILOT_CLI`, `&GEMINI_CLI`, `&CURSOR`,
   `&GROK`, `&KIMI`, `&CLAUDE_AGENT`, `&OPENCODE`, or `&OH_MY_PI`. The
   bounded probe runs `--version` on the supplied target. Preparation requires
   a qualified release. Each descriptor defines the version format, installed
   identity, and compatibility claim. Use `validate_execution_binding` before
   reusing a prepared integration against a target.
3. Pass a request ID and read-only filesystem resource in
   `AcpSessionProfileInput`, then call `prepare_session` and `open_session`.
   The child uses the descriptor's exact ACP arguments and the delegated
   environment. The adapter sends ACP v1 `initialize` and `session/new` with
   the approved `cwd`. The adapter uses ambient-host isolation. Filesystem and
   descendant-process containment remain host responsibilities.
4. Start one bounded text turn. Drain events and the terminal outcome
   concurrently. A caller cancellation sends `session/cancel`. A provider
   permission request is observed, then cancelled without selecting an
   option. The adapter declines client filesystem and terminal callbacks.
5. Close the turn and session and await joined cleanup. A working-state
   replacement opens a fresh session and carries its prepared HTTP
   declaration. Provider transcripts and interrupted turns remain provider-owned.

Initialize and session negotiation can narrow a descriptor's evidence or
stop the session. Advertisements for model options, native close, load, or
resume do not qualify those operations on generic ACP descriptors. Use the
portable terminal and cleanup results and retain route-scoped diagnostics for
support. Authentication diagnostics use ACP JSON-RPC code `-32000`. An
internal error with login wording remains a route-scoped request rejection.

## Consumer-declared HTTP MCP

If the descriptor provides `http_mcp_server_name()`, construct a single
`AcpMcpPlacement` with that exact name and bind it with
`with_http_mcp_placement`. Omission sends `mcpServers: []`. The encoder
validates an absolute HTTP(S) URL and well-formed headers, and preserves the
approved values on the wire. Debug output, diagnostics, and the prepared
projection redact those values.

`AcpHarness::encode_http_mcp` returns emission evidence and any frozen
provider gates. The route contribution exposes the `consumer-supplied-http`
placement. Provider honouring requires a separate observation of a successful
remote tool call on an exact release.

## Per-descriptor qualification

[Contract 029](../knowledge/contracts/029-interface-version-qualification-and-compatibility.md#currentness-by-tier--2026-12-07) calls for a separate run of the shared scenario for each descriptor and exact official artifact.

1. Record the artifact identity and custody, version-probe output, approved
   host and executable, and the descriptor's expected arguments and
   local access. Verify read-only working-resource admission and the exact
   delegated environment.
2. Open a session and verify the negotiated protocol and applicable identity
   rules. Observe the requested `cwd` and a returned session ID.
3. Send a bounded text prompt, drain events, and require the expected
   completed response. In a fresh session, cancel a pending turn and require
   a cancelled terminal outcome.
4. Close both turns and sessions. Verify process, protocol pump, prompt-task
   joins and resource release. Retain the result under the exact artifact and
   descriptor. A failed point stays unqualified and gets an adaptation owner.

The in-process fake verifies the launch inputs, version probe, session
protocol, cancellation, and joins. Provider qualification requires the exact
official artifact, with operator authority for any live runs.

```sh
effigy validate:acp-qualification
effigy validate:generic-acp
effigy check:generic-acp
```

## Descriptors

### Goose (`goose.acp`)

Use `swallowtail_adapter_acp::GOOSE`. The route is `goose.acp` and the driver
ID is `swallowtail.goose.acp`. It selects the host-approved executable with the
single argument `acp`.

The version axis is `goose.release`. The descriptor retains eleven maintained
exact points, from `1.50.1` through `1.59.0`, on
`goose.acp.stdio-v2.auth-required`. Unpublished gaps within that window remain
incompatible. Later stable releases are classified as unverified newer and the
prepared path requires qualified evidence. See
[Research 479](../research/479-goose-acp-1-59-0-identity-and-qualification.md).

`GOOSE.access_profile(id)` binds the `goose.local-config` audience and leaves
provider and model configuration with the host. Initialize must report
`agentInfo.name = "goose"` and the exact version selected at preflight. A typed
`auth_required` response to `session/new` or `session/prompt` is reported as
`swallowtail.goose.acp.auth_required`. Provider or model resolution failures
use `swallowtail.goose.acp.host_provider_unconfigured`.

The route-owned HTTP MCP name is `swallowtail-goose-acp`. An SSE declaration
fails with `swallowtail.goose.acp.mcp_sse_unsupported`. The release evidence
covers HTTP emission. Remote tool use needs its own proof.

[Prepared Goose example](../../crates/swallowtail-adapter-acp/examples/prepared_goose_acp.rs)

### Kiro (`kiro.acp`)

Use `swallowtail_adapter_acp::KIRO`. The route is `kiro.acp` and the driver ID
is `swallowtail.kiro.acp`. It selects the host-approved `kiro-cli` executable
with the single argument `acp`. Text goes in the ACP `prompt` field.

The `kiro-cli.release` axis admits exactly the installer-manifest release
`2.21.4`. `KIRO.access_profile(id)` binds the `kiro.local-account` audience.
The host owns the login or API key and explicitly delegates the environment.
A typed ACP authentication error maps to `swallowtail.kiro.acp.host_auth_required`.
Initialize may omit `agentInfo`. Any reported name and version must agree with
`kiro-cli` and the selected release.

The owner-only state and explicit-environment boundaries are governed by the
operator rulings below. The `2.21.4` claim remains in force until exact ACP
proof establishes the effects of owner-only state on a later artifact.

The route-owned HTTP MCP name is `swallowtail-kiro-acp`. The descriptor emits
the declared HTTP entry even when initialize's HTTP advertisement is false or
unproven. The encoder records the three gates frozen in
[Research 351](../research/351-acp-routes-http-mcp-acceptance.md):
`InitializeAdvertisementUnproven`, `GovernanceDisabled`, and
`AgentConfigurationOverride`. Use `AcpHttpAdvertisement::from_initialize` to
interpret the advertised field. Emission evidence carries
`is_honoured() == false`. Provider honouring requires a successful remote tool
invocation.

[Prepared Kiro example](../../crates/swallowtail-adapter-acp/examples/prepared_kiro_acp.rs)

#### Kiro ACP Explicit Environment

Tom's 2026-10-08 “Accept and approve all” answers decision
`8079018e-2ec0-45fd-aaf3-0351cc57716f`. Qualification may accept `2.24.0` and
later Kiro's removal of automatic project `.env` loading as a documented
version-specific boundary. Only explicitly host-approved delegated process
environment is inherited; preserve all older qualified points.

Swallowtail must not implicitly read project `.env`, inject its values or
change persistent configuration. A consumer requiring those values needs a
separate adaptation defining their admission into the approved environment.
Further authority, public API/lifecycle or live-proof needs return for a
separate ruling. Frozen identity and provider-free route proof must precede
qualification; Contract 036 patch compatibility remains separate.

#### Kiro ACP Owner-Only State

Tom's 2026-10-08 board ruling, “Accept owner-only boundary; require exact ACP
proof”, answers decision `73ff6b53-f8be-4d7f-9031-c8b0a81e3ff1`.
Qualification may accept Kiro `2.27.0` and later owner-only home and prior-session
state as a documented provider boundary. Preserve the approved execution
principal and delegated environment, local-account authentication,
`session/new.cwd`, read-only working resource and reject-and-cancel policy.
Preserve all older qualified points.

Qualification still requires exact selected ACP entrypoint reachability,
affected paths, symlink and ownership treatment, failure behavior and
session-access effects. Vendor documentation and filename strings alone do
not establish those effects. Provider-free static control-flow proof may
establish only the behavior it actually maps. If it cannot establish the ACP
effects, retain the existing `2.21.4` claim and record the finite missing proof
with a concrete isolated provider-free runtime harness for separate approval.
Do not infer compatibility, weaken ownership permissions or repeat an
unchanged strings-only inspection.

Cross-user access, a change of principal, authentication or home, mutation
outside approved working resources, and a public API or lifecycle change need
another ruling. This ruling authorizes no artifact execution, credential
access, live provider work, installation, host mutation or release/tag action.
Contract 036 release compatibility remains separate.

#### Kiro ACP Isolated Owner-State Proof

Tom's 2026-10-08 board answer, “Approve isolated proof and name the Linux ARM64
environment”, answers decision `99de6453-9492-4537-a346-ce7803dbfea3`.
It approves bounded offline proof comparing original Kiro `2.26.1` control
with `2.27.0`, `2.27.1` and `2.28.0`. The disposable native Linux aarch64 GNU
VM or container must be explicitly designated before vendor execution.
Tom's later 2026-10-08 chat designates a fresh Linux container through local
Colima or Docker (decision `e49192c0-3483-4275-a34c-7f4fd56891a8`). Use a
task-owned native Linux ARM64 GNU container named `swallowtail-kiro-owner-proof`,
reached through the local container CLI. Verify native architecture and GNU
runtime; emulation is not evidence. A task-owned fresh Colima profile may
supply the backend when neither local backend is running. Starting that
isolated backend and staging public images or artifacts is preparation, not
permission for provider traffic. Do not alter existing profiles, install host
software or change host settings. Verify external egress and all host mounts
are denied before fake or vendor execution; retain the isolated environment
for review. Return unavailable containment or required host changes separately.

Deny external egress and host mounts before execution. Use two synthetic
unprivileged UIDs and task-owned home, working directory, temporary files and
session state inside that environment. Access no real credentials or
authentication store, and make no provider or tool turns. Prove containment
against fakes and persist the execution record before running original
artifacts. Observe only ACP initialization, session creation and owner-state
path, symlink, access and failure effects. Stop if real authentication or
unavailable containment prevents exact reachability.

Preserve the existing `2.21.4` claim, public lifecycle and exact HTTP MCP
guarantees. Evidence does not automatically qualify newer versions. No host
installation or mutation, consumer repin, live work or release/tag authority
is included. Contract 036 compatibility assessment remains separate.

### Cline (`cline.acp`)

Use `swallowtail_adapter_acp::CLINE`. The route is `cline.acp` and the driver
ID is `swallowtail.cline.acp`. It selects the host-approved `cline` executable
with the single argument `--acp`.

The version axis is `cline.package`. The descriptor retains the maintained
window `3.0.55..=3.0.74` on `cline.acp.stdio-v1`, excluding unpublished
`3.0.59`. Later stable releases are classified as unverified newer and the
prepared path requires qualified evidence. See
[Research 457](../research/457-cline-acp-3-0-74-identity-and-qualification.md).

`CLINE.access_profile(id)` binds the `cline.local-account` audience with
`SubscriptionAllowance` metering and leaves local account state with the host.
Initialize must report `agentInfo.name = "cline"` and the exact version
selected at preflight. A typed `auth_required` response or stop reason is
reported as `swallowtail.cline.acp.auth_required`.

Consumer HTTP MCP placement is not offered on `cline.acp`. Optional
`HarnessMode::Plan` negotiates `session/set_config_option` (`configId: "mode"`,
`value: "plan"`) after `session/new`, requires `currentValue = "plan"` before
readiness, and fails closed on mode widening during or between turns
(`swallowtail.cline.acp.mode_widened`). Negotiated model options from
`configOptions[id="model"]` are retained on the open session handle; post-open
active-session consumer-route projection rows (wire-acknowledged plan state and
model observation) are a producer gap under `lane:reframe-0-8` (removed in
M2a). Upstream `session/load` is not mapped (producer gap under
`lane:reframe-0-8`, Q-006). `cline.headless` was cut in v0.8.0.

[Prepared Cline ACP example](../../crates/swallowtail-adapter-acp/examples/prepared_cline_acp.rs)

### Deep Agents (`deepagents.acp`)

Use `swallowtail_adapter_acp::DEEPAGENTS`. The route is `deepagents.acp` and
the driver ID is `swallowtail.deepagents.acp`. It selects the host-approved
`deepagents-acp` executable with no extra arguments.

The version axis is `deepagents-acp.package`. The descriptor retains the
maintained window `0.1.30..=0.1.34` on `deepagents.acp.stdio-v1` under
`QualifiedOnly`. Versions outside that window fail closed. See
[Research 391](../research/391-deepagents-acp-0-1-34-identity-and-qualification.md).

`DEEPAGENTS.access_profile(id)` binds the `deepagents.provider-api-key`
audience and leaves provider API keys with the host. Because `deepagents-acp`
omits `serverVersion` and defaults `agentInfo.version` to `0.0.1`, initialize
checks `agentInfo.name = "deepagents-acp"` when present and rejects non-string
versions. Authentication errors report
`swallowtail.deepagents.acp.host_auth_required`.

Consumer HTTP MCP placement is not offered on `deepagents.acp`. Nothing
route-specific beyond one bounded interactive session was lost in M2a.

[Prepared Deep Agents ACP example](../../crates/swallowtail-adapter-acp/examples/prepared_deepagents_acp.rs)

### Copilot CLI (`copilot-cli.acp`)

Use `swallowtail_adapter_acp::COPILOT_CLI`. The route is `copilot-cli.acp` and
the driver ID is `swallowtail.copilot-cli.acp`. It selects the host-approved
`copilot` executable with the arguments `--acp --stdio`.

The version axis is `copilot-cli.package`. The descriptor retains exact
`1.0.80` on `copilot-cli.acp.stdio-v1` under `QualifiedOnly` and
`SupportAuthority::ExperimentalObserved` (upstream public-preview). See
[Research 149](../research/149-copilot-cli-acp-1-0-80-identity.md).

`COPILOT_CLI.access_profile(id)` binds the `copilot-cli.host-account` audience
and leaves GitHub login or BYOK state with the host. Initialize fails closed if
a present `agentInfo.version` drifts from `1.0.80`. Authentication errors
report `swallowtail.copilot-cli.acp.host_auth_required`.

The route-owned HTTP MCP name is `swallowtail-copilot-cli-acp`. An SSE
declaration fails with `swallowtail.copilot-cli.acp.mcp_sse_unsupported`. The
release evidence covers HTTP emission; provider honouring remains unproven.
Route-specific reasoning-selection and built-in tool allowlist refusal evidence
were dropped in M2a. Live-proof authorizations from the retired specialised
`swallowtail-adapter-copilot-cli` adapter (Contract 023 on tag `v0.7.1`) were
retired with that adapter; any future live qualification on this generic ACP
descriptor requires fresh operator authority.

[Prepared Copilot CLI ACP example](../../crates/swallowtail-adapter-acp/examples/prepared_copilot_cli_acp.rs)

### Gemini CLI (`gemini-cli.acp`)

Use `swallowtail_adapter_acp::GEMINI_CLI`. The route is `gemini-cli.acp` and
the driver ID is `swallowtail.gemini.acp`. It selects the host-approved
`gemini` executable with the single argument `--acp`.

The version axis is `gemini-cli.acp-agent`. The descriptor retains three
maintained segments: `0.51.0..=0.61.0` on `gemini-cli.acp.v0.51.0`, exact
`0.62.0` on `gemini-cli.acp.v0.62.0-tool-updates`, and exact `0.63.0` on
`gemini-cli.acp.v0.63.0-restricted-files`, excluding unpublished `0.56.1` and
`0.59.1`. Later stable releases are classified as unverified newer and the
prepared path requires qualified evidence. See
[Research 415](../research/415-gemini-cli-0-63-0-acp-policy-adaptation.md).

`GEMINI_CLI.access_profile(id)` binds the `gemini-developer-api` audience with
`ApiKey` / `PayAsYouGo` access; attach an opaque `CredentialRef` before
preparation. Initialize must report `agentInfo.name = "gemini-cli"`, the exact
version selected at preflight, and the `gemini-api-key` auth method.
Authentication errors report `swallowtail.gemini.acp.auth_required`.

The route-owned HTTP MCP name is `swallowtail-gemini-acp`. An SSE declaration
fails with `swallowtail.gemini.acp.mcp_sse_unsupported`. HTTP MCP emission does
not claim live honouring (`client_mcp_servers=No`, producer gap under
`lane:registered-tool-remaining-acp`) because generic ACP cancels permission
requests without selecting `proceed_once`. Optional `HarnessMode::Plan`
negotiates `plan` mode via ACP `modes` / `session/set_mode` and fails closed on
mode widening during or between turns (`swallowtail.gemini.acp.mode_widened`);
negotiated model options from `models.availableModels` are retained on the open
session handle. Bounded host text read/write callbacks are not exposed by
generic ACP (producer gap under `lane:reframe-0-8`); `gemini-cli.headless` and
`gemini.live` were cut in v0.8.0.

[Prepared Gemini CLI ACP example](../../crates/swallowtail-adapter-acp/examples/prepared_gemini_acp.rs)

#### Gemini ACP Permission And Filesystem Restrictions

Tom, operator board, 2026-10-07: "Accept documented restrictions and bounded
adaptation" (decision `b0a9a93a-282b-4029-baa2-57f7f2cfd198`). This accepts
Gemini CLI ACP `0.63.0`'s exact permission/filesystem restrictions as documented
version-specific limits and authorizes separate provider-free adaptation and
qualification of the selected route. Evidence is
[Research 372](../research/372-gemini-cli-0-63-0-acp-currentness-stop.md).

Preserve reject-and-cancel: no new consumer approval callback, `YOLO` override,
or permission bypass. Honour `.gemini` configuration-write protections,
redirection requiring `ASK_USER`, defensive real-path checks, and protected
`.env.*` reads, including upstream's named example/template exceptions.
Document the resulting limits; prove ordinary bounded writes and exact
refused/cancelled outcomes with deterministic mode-specific regressions before
a claim moves. Report provider tool-output bounds and truncation honestly.

Preserve older qualified segments, exclusions, and independent headless
behaviour; name any necessary behaviour revision from evidence and assess
Contract 036 release compatibility separately. HTTP MCP live honouring remains
bound to exact `0.61.0`; no newer live claim follows from unchanged mapping.
Further authority changes, consumer narrowing, new public API/lifecycle needs,
or required live proof return for a separate ruling. This authority includes
no live providers, credentials, installation, host/workflow mutation, or
release/tag action, and waives no release gate.

### Cursor Agent (`cursor-agent.acp`)

Use `swallowtail_adapter_acp::CURSOR`. The route is `cursor-agent.acp` and the
driver ID is `swallowtail.cursor-agent.acp`. It selects the host-approved
`cursor-agent` executable with the single argument `acp`.

The version axis is `cursor-agent.release-date`. The descriptor retains twelve
exact calendar-date releases and their pinned 7-hex build revisions, from
`2026-07-01` (`41b2de7`) through `2026-10-01` (`14929f9`), on
`cursor-agent.acp-v1.interactive-v1`. A different build revision on a qualified
date fails version binding. Calendar gaps stay incompatible; later dates are
classified as unverified newer under `AllowUnverified`, while the prepared path
requires qualified evidence. See
[Research 395](../research/395-cursor-agent-acp-2026-10-01-identity.md) and
[Research 450](../research/450-cursor-agent-acp-headless-2026-10-22-identity.md).

`CURSOR.access_profile(id)` binds the `cursor-agent.subscription` audience with
`LocalUnauthenticated` mechanism and `SubscriptionAllowance` metering, leaving
local Cursor subscription login with the host. Initialize may omit `agentInfo`;
any reported name or version must agree with `cursor` and the selected release.
The generic route does not expose durable-session attachment recovery, host
text-read callbacks, or consumer HTTP MCP placement.

The former `cursor-agent.catalogue` and `cursor-agent.headless` routes were cut
in Reframe M2b and remain recoverable from tag `v0.7.1`.

[Prepared Cursor Agent example](../../crates/swallowtail-adapter-acp/examples/prepared_cursor_acp.rs)

### Grok Build (`grok-build.acp`)

Use `swallowtail_adapter_acp::GROK`. The route is `grok-build.acp` and the
driver ID is `swallowtail.grok-build.acp`. It selects the host-approved `grok`
executable with arguments `["--no-auto-update", "agent", "stdio"]`.

The version axis is `grok-build.executable`. The descriptor retains the
qualified claim `grok-build.acp.executable-window-2`: deprecated
`0.2.114..=0.2.116` and `0.2.117`, and maintained `1.0.4..=1.0.46`, with exact
runtime build-ID verification on `["--no-auto-update", "--version"]`
(`grok <version> (<build>) [stable]`). Prereleases and non-stable channels fail
parsing; gaps fail closed; later stable releases are classified as unverified
newer under `AllowUnverified`, while the prepared path requires qualified
evidence. Absent discovery attaches frozen install guidance. See
[Research 385](../research/385-grok-build-acp-1-0-46-identity.md) and
[Research 444](../research/444-grok-build-acp-1-0-70-identity.md).

`GROK.access_profile(id)` fixes the profile ID to
`grok-build.subscription.delegated-oauth` and audience to
`grok-build.subscription` (`InteractiveOauth`, `SubscriptionAllowance`,
`ProviderSupported`). The host must bind an opaque `CredentialRef` before
preparation and supply a delegated `CredentialService`. On session open, the
driver acquires and validates the delegated `CredentialLease`, verifies
`_meta.agentVersion` and the `cached_token` auth method in `initialize`, sends
`authenticate` with `{"methodId": "cached_token", "_meta": {"headless": true}}`,
and releases the lease on close or abort. The generic route does not expose
operation-private structured runs, consumer-mediated one-shot permissions,
durable-session attachment recovery, host text-read callbacks, or consumer HTTP
MCP placement.

The former `grok-build.catalogue` route was cut in Reframe M2b and remains
recoverable from tag `v0.7.1`.

[Prepared Grok Build example](../../crates/swallowtail-adapter-acp/examples/prepared_grok_build_acp.rs)

### Kimi Code (`kimi-code.acp`)

Use `swallowtail_adapter_acp::KIMI`. The route is `kimi-code.acp` and the
driver ID is `swallowtail.kimi.acp`. It selects the host-approved `kimi`
executable with the single argument `acp`.

The version axis is `kimi-code.executable`. The descriptor retains claim
`kimi.acp.executable-window-5` under `QualifiedOnly`: deprecated exact `0.28.1`
and maintained `0.29.0..=0.38.0`, with `0.39.0` and `0.39.1` explicitly
excluded. Every point above `0.38.0` through official stable `2.1.1` fails
closed because [Research 403](../research/403-kimi-code-acp-2-1-1-currentness-stop.md)
found no shipped per-session control covering both provider-local spawn
branches under [Contract 015](../knowledge/contracts/015-acp-v1-negotiation-and-client-callbacks.md).
The generic adapter advertises `terminal: false` and never widens process
authority.

`KIMI.access_profile(id)` binds the `kimi-code-membership` audience
(`InteractiveOauth`, `SubscriptionAllowance`, `IntegrationMaintainerSupported`).
The host must bind an opaque `CredentialRef` before preparation and supply a
delegated `CredentialService`; the driver acquires the delegated lease on open
and releases it on close or abort. Initialize must report
`agentInfo.name = "Kimi Code CLI"` and the exact version selected at preflight.
The generic route does not expose resource-scoped session catalogue/import,
load/resume, plan mode, reasoning selection, host text-write callbacks, or
consumer HTTP MCP placement.

The former `kimi-code.headless` and `kimi-code.local-server` routes were cut in
Reframe M2b and remain recoverable from tag `v0.7.1`.

[Prepared Kimi Code example](../../crates/swallowtail-adapter-acp/examples/prepared_kimi_code_acp.rs)

### Claude Agent (`claude-agent.acp`)

Use `swallowtail_adapter_acp::CLAUDE_AGENT`. The route is `claude-agent.acp`
and the driver ID is `swallowtail.claude-agent.acp`. It launches the
host-approved `claude-agent-acp` executable with no subcommand arguments.

The specialised guarded `claude-agent.acp` route, the `claude-code.headless`
and `claude-code.response-only` routes, and the
`.github/workflows/acp239-trusted-native.yml` workflow are retired. Dropped
guarantees relative to v0.7.1: checked guarded launches, custom callbacks and
replay, structured runs, plan-mode and reasoning selection, provider-data
deletion, and live HTTP MCP honouring (Q-001 retired). For the specialised
Tier-1 Claude integration with registered tools and the Longhorn MCP carrier,
use [Claude Agent SDK Prepared Integration](claude-agent-sdk-prepared-integration.md)
(`claude-agent.sdk`).

The version axis is `claude-agent.acp-adapter`. The narrower generic descriptor
preserves the unguarded `0.53.0..=0.100.0` release claims (deprecated
`0.53.0..=0.65.0`, maintained `0.66.0..=0.100.0`, excluding `0.58.0`) on
`claude-agent.acp.stdio-v1` under `QualifiedOnly`, requiring bare semver
`--version` output. Guarded `0.101.0..=0.113.0` points governed by Research
493's binding rulings (silent MCP drop refusal, `RemoteControlAtStartup` veto,
`plugin-command.js` `execFile` denial) and `0.114.0+` fail closed without the
retired checked-process guard. Initialize must report
`agentInfo.name = "@agentclientprotocol/claude-agent-acp"` and the exact
version selected at preflight.

`CLAUDE_AGENT.access_profile(id)` binds maintainer-supported local subscription
access on `api.anthropic.com` without a credential lease. The route-owned HTTP
MCP name is `swallowtail-claude-agent-acp`; SSE declarations fail with
`swallowtail.claude-agent.acp.mcp_sse_unsupported`, and emission does not claim
live honouring (`is_honoured() == false`).

[Prepared Claude Agent ACP example](../../crates/swallowtail-adapter-acp/examples/prepared_claude_agent_acp.rs)

### OpenCode (`opencode.acp`)

Use `swallowtail_adapter_acp::OPENCODE`. The route is `opencode.acp` and the
driver ID is `swallowtail.opencode.acp`. It launches the host-approved
`opencode` executable with the single argument `acp`.

The 1.x `opencode acp --pure` path, stdio MCP entry, and `1.18.18` HTTP MCP
honouring are retired. This descriptor targets OpenCode 2's native
`opencode acp` on exact frozen `2.4.5`
([Research 501](../research/501-opencode-http-2-4-5-feasibility.md)). For the
specialised Tier-1 attached HTTP/SSE route, use
[OpenCode Attached Prepared Integration](opencode-attached-prepared-integration.md)
(`opencode.http`).

The version axis is `opencode.executable`. The descriptor parses `2.4.5`,
`opencode 2.4.5`, or `opencode v2.4.5` on `--version`, and **fails closed on
`2.4.5`** (as well as older and newer releases) under
[Contract 042](../knowledge/contracts/042-harness-managed-recovery-and-active-turn-reattachment.md)
and [Research 500](../research/500-opencode-acp-native-recovery-producer.md):
shipped OpenCode `2.4.5` dispatches internal retries before emitting
`_meta["opencode/retry"]` with no pre-launch suppression switch, and no
`ManagedAllowed` ruling exists for this generic ACP descriptor (the
`ManagedAllowed` qualification applies only to the owned `opencode.http`
route; `lane:reframe-0-8` is the Contract 029 adaptation owner for
`opencode.acp`). The generic ACP driver also rejects any observed
`opencode/retry` metadata with `swallowtail.opencode.acp.recovery_prohibited`.
OpenCode 2.4.5 advertises `loadSession` and `sessionCapabilities` (`list`,
`resume`, `fork`, `close`, `delete`), which remain unexposed by the generic ACP
bounded session and are recorded as `producer_gap` (`lane:reframe-0-8`) in the
feature matrix.

`OPENCODE.access_profile(id)` binds the `opencode.acp.host-account` audience
without a credential lease. The route-owned HTTP MCP name is
`swallowtail-opencode-acp`; SSE declarations fail with
`swallowtail.opencode.acp.mcp_sse_unsupported`, and emission does not claim
live honouring (`is_honoured() == false`).

[Prepared OpenCode ACP example](../../crates/swallowtail-adapter-acp/examples/prepared_opencode_acp.rs)

### Oh My Pi (`oh-my-pi.acp`)

Use `swallowtail_adapter_acp::OH_MY_PI`. The route is `oh-my-pi.acp` and the
driver ID is `swallowtail.oh-my-pi.acp`. It launches the host-approved `omp`
executable with the single argument `acp`.

This descriptor replaces the retired `oh-my-pi.rpc` route with one bounded ACP
v1 stdio session. The version axis is `oh-my-pi.package`. The descriptor admits
exact `18.3.4` on `oh-my-pi.acp.stdio-v1` under `QualifiedOnly`, accepting
`omp/18.3.4` or `18.3.4` on `--version`. Initialize must report
`agentInfo.name = "oh-my-pi"` and the exact version selected at preflight.

`OH_MY_PI.access_profile(id)` binds the `oh-my-pi.local-account` audience
without a credential lease, leaving `~/.omp` credentials with the host. The
route-owned HTTP MCP name is `swallowtail-oh-my-pi-acp`; SSE declarations fail
with `swallowtail.oh-my-pi.acp.mcp_sse_unsupported`, and emission does not
claim live honouring (`is_honoured() == false`).

[Prepared Oh My Pi ACP example](../../crates/swallowtail-adapter-acp/examples/prepared_oh_my_pi_acp.rs)
