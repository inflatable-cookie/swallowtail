# Provider Route Matrix

This is the integration front door for Swallowtail's 51 production routes.
Choose one row explicitly. Swallowtail does not select a provider, driver,
model, target, endpoint, credential, billing arrangement, execution host, or
fallback route.

New to the vocabulary? Read [Key Concepts](key-concepts.md) before the type
names pile up.

Every route that exposes an interactive session uses the shared caller-bounded
close seam. The caller supplies the session's exact host services and one
absolute cleanup deadline; the same boundary covers interruption, escalation,
joins, credential release, and resource release. Expiry is failed cleanup, not
a clean close or a route-specific timeout.

The companion
[provider and feature CSV](provider-solution-feature-matrix.csv) groups
complementary routes where one public solution facade exists, then compares
runtime posture, version posture, and qualified feature coverage across all 51
routes. Composite-row notes name the branch that owns each route-specific
capability; the cells remain a solution-conversion scoreboard. Permission
exchange and question exchange are separate columns: authorization stays
provider-specific while losslessly representable questions use one typed
runtime contract.

ACP routes negotiate wire protocol version `1`; the shared stable JSON Schema
axis is separately qualified through `schema-v1.24.1` (Research 406). This
does not change provider-specific version ranges or route capabilities. The
historical `schema-v1.19.0`, `schema-v1.19.1`, and `schema-v1.20.0` corpora
remain pinned to their recorded artifacts.

### Feature Matrix Value Vocabulary

The 39 feature columns use three plain values plus exact exceptions:

- `yes` — the solution supports the feature
- `no` — the solution does not support the feature
- `not applicable` — the route's operation shape has no such concept

The exceptions are deliberate and never generalize:

- `model_catalog` uses `Caller-supplied` or `Session-negotiated` to say where
  the model list comes from
- `cancellation_or_interruption` and `provider_managed_recovery` use `Partial`
  where only part of the feature is qualified
- `persistent_session_posture` uses sentence values that name the exact
  posture; treat each as its own truth, not a `yes` or `no`

The five shared-harness capability columns are deliberately separate:

| Column | Meaning |
| --- | --- |
| registered_tools | a prepared route binds consumer-registered tools through its qualified route mechanism |
| client_mcp_servers | the consumer can declare MCP servers for the selected route; provider-owned tool activity does not count |
| selected_skill_bundle | one immutable, resolved skill/reference bundle is carried as a distinct prepared input |
| persistent_permission_grants | permission decisions survive one call or turn; one-shot Allow/Deny exchange is not a grant |
| pre_session_model_catalogue | a model catalogue is available before opening the session; open-time negotiated options do not count |

On `codex.app-server`, `client_mcp_servers` is a provider limitation because
the qualified range has no typed per-session client-declared MCP surface. MCP
configuration reaches Codex only through the untyped ambient `config`
overlay, which carries no per-session identity, revision, digest, or
lifecycle. That overlay is not the feature. Card 117 native host-mediated
registered tools remain the qualified consumer-tool path; provider-direct MCP
stays withheld.

`cross_kind` and `cross_ref` are JSON objects immediately before `notes` in
the CSV. Their keys are the unavailable feature columns in that row. Each
value is exactly one of: `provider_limitation` with an anchored row in the
Card129 [frozen evidence ledger](../research/290-feature-matrix-cross-evidence.md),
whose basis is an anchored `docs/research` or `docs/knowledge/contracts` line that names
the route (Research 281 for the Card129 census; Research 291 for the Codex
`client_mcp_servers` cell);
`producer_gap` with the Queue lane that builds it, written `lane:<key>` (the
lane must be open in Swallowtail's plan; the check validates the form, and
planning keeps the lane open while the gap exists); or `evidence_pending`
with an open question, written `docs/knowledge/questions.md#q-NNN`, never a
lane. An evidence-pending
question must name the owner who runs the gate and the decision tree
converting each outcome into `producer_gap` or `provider_limitation`, and must
list the cells it investigates under `Evidence gate scope:`; evidence pending
is unavailable to a cell no open question covers. Prepared integration guides
are not frozen evidence. Producer-gap rows carry an explicit
`Card129 producer-gap reasons:` marker in `notes`; a withheld cell uses the
same producer-gap path and reason. The route-matrix check rejects missing,
extra, stale, unanchored, guide-only, insufficient, or malformed lane
references, and answered or out-of-scope questions.

Every row has two public paths:

1. the adapter-local prepared constructor and typed bound operation for normal
   integration
2. the listed low-level driver and its provider-neutral runtime role for
   advanced composition

Remote ACP is not an additional production route. It is an explicit transport that compatible
ACP adapters may compose instead of their stdio transport.

## Installed Harnesses

| Route | Crate and driver | Role and transport | Explicit target and access | Version axis | Prepared path | Low-level escape hatch |
| --- | --- | --- | --- | --- | --- | --- |
| `antigravity.catalogue` | `swallowtail-adapter-antigravity`; `swallowtail.antigravity.catalogue` | authenticated model catalogue; Antigravity models stdio | approved executable and environment; provider-supported personal Google subscription login owned by Antigravity | `antigravity-cli.release`; maintained `1.1.9..=1.3.1` except unpublished `1.2.18`, plus permitted visible unverified-newer stable points (Research 380, Research 449 identity freeze) | `prepare_antigravity(Catalogue)` → `prepare_catalogue` → `list_models` | `AntigravityCatalogueDriver`; `ModelCatalogDriver` |
| `antigravity.headless` | `swallowtail-adapter-antigravity`; `swallowtail.antigravity.headless` | explicit-model structured runs and exact-id restarted turn-scoped continuation; Antigravity stream JSON over one joined stdio child per run or turn | approved executable and environment; provider-supported personal Google subscription login; explicit ambient read or read-write authority for runs, optional provider sandbox, and ambient read-intent plan mode for continuation | `antigravity-cli.release`; deprecated `1.1.9..=1.1.17` plus qualified exact `1.2.11` on the retry-disabled revision, which requires `AGY_CLI_MODEL_API_MAX_RETRIES=0` in the approved environment and a planned low/medium/high effort in dispatch (Research 359); `1.1.18..=1.2.10` stay unqualified until per-point pin evidence lands; later stable points stay permitted visible unverified-newer | `prepare_antigravity(Headless)` → `prepare_run` → `start_run`, or `prepare_antigravity(Continuation)` → `prepare_session` → `open_session`; later turns privately use only the exact observed conversation id | `AntigravityHeadlessDriver`; `StructuredRunDriver` and `InteractiveSessionDriver` |
| `codex.exec` | `swallowtail-adapter-codex`; `swallowtail.codex.exec` | structured run with optional adapter-local `model_verbosity` on exact `0.147.0..=0.149.1` slugs; structured CLI | approved executable and environment; caller-selected Codex profile plus matching evidence; projectless cwd does not restore persisted trust; system and macOS MDM `application.network` allowlists remain authoritative | `codex.cli`; deprecated `0.80.0..=0.81.0`, `0.84.0..=0.98.0`, and `0.99.0..=0.121.0`; maintained `0.122.0..=0.155.1` and `0.156.0..=0.171.0` on `codex.exec.jsonl-v1`; excludes `0.82.0..=0.83.0`, `0.108.0..=0.109.0`, unpublished `0.149.2`, `0.150.2`, `0.151.1`, `0.152.2`, `0.154.1`, and `0.155.2`; projectless startup, managed allowlist, refresh, bounded failure, and Sigstore-verified Linux `bwrap` evidence (Research 410, Research 452, Research 487) | `prepare_codex(StructuredExec)` → `prepare_structured_exec` → `start_run`; verbosity is dispatch-only against frozen tag metadata | `CodexExecDriver`; `StructuredRunDriver` |
| `codex.app-server` | `swallowtail-adapter-codex`; `swallowtail.codex.app-server` | catalogue, interactive session with optional exact plan-mode selection, newest-first provider history pages over bounded thread read, exact or session-scoped interrupted-turn reconciliation, optional settled reconcile then bounded load, and inactive provider-thread management; JSONL RPC stdio | approved executable and environment; caller-selected Codex profile plus matching evidence | `codex.cli`; independent app-server, thread-read, and lifecycle behavior segments with permitted visible unverified-newer points | `prepare_codex(AppServer)` → catalogue, session, history, reconciliation, archive, restore, or delete profile → its typed bound operation; a prepared reconciliation and session may compose through `prepare_settled_session_restoration` | `CodexAppServerDriver`; `ModelCatalogDriver`, `InteractiveSessionDriver`, `ProviderSessionHistoryDriver`, `ProviderSessionReconciliationDriver`, and `ProviderSessionManagementDriver` |
| `claude-agent.acp` | `swallowtail-adapter-claude-agent`; `swallowtail.claude-agent.acp` | ambient read-write one-prompt structured run and read-only interactive session, both with optional consumer-mediated one-shot permissions; reasoning and plan-mode selection plus inactive provider-session delete; one consumer streamable-HTTP MCP entry under a route-owned name, honouring accepted on exact `0.79.0`, `0.81.2`, guarded `0.106.0`, and guarded `0.113.0` (Research 361, 364, 492, 494); ACP v1 stdio | approved executable and environment; maintainer-supported local Claude subscription auth by default, or explicit Anthropic public API-key pay-as-you-go access | `claude-agent.acp-adapter`; maintained `0.53.0..=0.100.0` plus 21 exact frozen points through `0.113.0` excluding `0.58.0`, plus permitted unverified-newer stable points (Research 460, 469, 470, 471); the 21 frozen points require a checked guarded process on Linux x64/Darwin arm64; their `0.101.1`–`0.113.0` subset uses inherited-permission v8, with original selected-route proof (Research 483, Research 493); HTTP MCP live honouring remains exact to `0.79.0`, `0.81.2`, guarded `0.106.0`, and guarded `0.113.0` (Research 361, 364, 492, 494) | `prepare_claude_agent` → run, session, or delete profile → `start_run`, `open_session`, or `execute` | `ClaudeAgentAcpDriver`; `StructuredRunDriver`, `InteractiveSessionDriver`, and `ProviderSessionManagementDriver` |
| `claude-agent.sdk` | `swallowtail-adapter-claude-agent`; `swallowtail.claude-agent.sdk` | Unix-only fresh interactive session with bounded open-time supported-model evidence from Query.supportedModels, confirmed effective model, an explicit admitted tool set that is read-only by default and binds a read-write working-resource lease when `Edit`, `Write`, `MultiEdit`, or explicit `Bash` is admitted, and a `default`/`plan`/`acceptEdits` permission mode selected at open and changeable mid-session through a confirmed `set_permission_mode`, a `set_model` route-local model change with confirmed-or-typed-unconfirmed outcome, optional open-time effort selection, and optional provider-owned persistence with replay-free resume and bounded session listing, optional consumer-declared stdio MCP servers with per-server open status and per-call `canUseTool` mediation for SDK-emitted permission requests (default-allowed native reads may complete without that callback; Research 303), caller-deadline-bounded open, turn, interrupt, and close, streamed output and identity-and-lifecycle activity, consumer-mediated tool admission with ordinary tool names and bounded, truncation-flagged Bash views plus intact sidecar input, capability-gated interrupt, and a root-only degraded close that reports Clean only on attested owned-tree emptiness; strict LF JSONL sidecar wire over stdio to the source-tagged Node sidecar driving the official Claude Agent SDK | approved host launch recipe (interpreted Node plus the sidecar entry point) and environment; maintainer-supported `claude/delegated-subscription-auth` profile with the credential held only by the official store | `claude-agent.sdk.package`; qualified maintained package segment `0.3.284..=0.3.322` and coupled native segment `2.1.284..=2.1.322` with the unpublished `0.3.297`/`0.3.298`/`0.3.313`/`0.3.320` and `2.1.297`/`2.1.298`/`2.1.313`/`2.1.320` points excluded on the claims and absent from the maintained pair map (Research 472), maintained Node `22.23.2..=22.23.3` segment (Research 387), `swallowtail-claude-agent-sdk-jsonl-v1` wire, and sidecar source-tag axes; qualified through `0.3.322`/native `2.1.322` by [frozen original proof on trusted Linux x64 and Darwin arm64](../knowledge/operations/claude-agent-sdk-trusted-qualification.md); package/native v1 through318 and v2 from319 preserve managed denial without a callback and continued output; no unverified-newer claim posture | `prepare_claude_agent_sdk_session` → `open_session` → `start_turn`; an opt-in persistent profile adds `resume_session`, and the prepared session also exposes bounded `list_sessions`; open verifies wire, behavior, SDK, native binary, Node, the leased cwd and its granted access, the exact admitted tool set, the selected permission mode, and first-party subscription readiness before any provider work; `open_route_session` publishes supported-model evidence and optional effort, adds `set_permission_mode` and `set_model`, and may bind consumer-declared stdio MCP servers with per-server open status under `canUseTool` mediation for SDK-emitted permission requests | `ClaudeAgentSdkDriver`; `InteractiveSessionDriver` plus route-local session listing |
| `claude-code.headless` | `swallowtail-adapter-claude-agent`; `swallowtail.claude-code.headless` | read-only plan-mode one-prompt structured run with usage, reasoning selection, and an optional adapter-local maximum agentic-turn bound on exact Research 226 points; Claude Code stream JSON over stdio | approved `claude` executable and environment; provider-supported local Claude subscription access; explicit ambient harness configuration with no session persistence | `claude-code.headless-stream-json`; Deprecated `2.1.220..=2.1.286` on private `stream-json.v1` and Maintained `2.1.287..=2.1.317` on private `stream-json.v2`; excludes unpublished `2.1.244`, `2.1.249`, `2.1.253` through `2.1.256`, `2.1.262`, `2.1.264`, `2.1.279`, `2.1.297`, `2.1.298`, and `2.1.313`; qualified ceiling `2.1.317`, with `2.1.318` through `2.1.322` `UnverifiedNewer` because Research 477 stops on the selected deny-instead-of-prompting permission setting; later settings reachability remains unresolved on the changed native binaries (Research 478; Research 473; Research 466; Research 459; Research 445; Research 423 records the v2 hook adaptation) | `prepare_claude_code_headless` → `prepare_run` → `start_run` | `ClaudeCodeHeadlessDriver`; `StructuredRunDriver` |
| `claude-code.response-only` | `swallowtail-adapter-claude-agent`; `swallowtail.claude-code.response-only` | one tool-free bounded assistant text response with usage and reasoning selection; strict Claude Code stream JSON over stdio | approved `claude` executable and explicit OAuth/keychain environment; provider-supported local Claude subscription access; provider-suppressed tools and MCP, ambient-host isolation, optional host-approved read-only working resource used solely as the native child's project location (v1 absence keeps the inherited working directory; v2 from `2.1.280` and v3 from `2.1.282` use an adapter-owned empty temporary directory), no session persistence; v3 documents reduced symlink-linked instruction reads without a containment guarantee (Research 378) | `claude-code.response-only-stream-json`; supported `2.1.227..=2.1.278` on `stream-json.v1` (Deprecated), `2.1.280..=2.1.281` on `stream-json.v2` (Deprecated), and `2.1.282..=2.1.319` on `stream-json.v3` (Maintained), excluding unpublished `2.1.244`, `2.1.249`, `2.1.253` through `2.1.256`, `2.1.262`, `2.1.264`, `2.1.279`, `2.1.297`, `2.1.298`, `2.1.313`, and `2.1.320`; `2.1.321` and `2.1.322` remain `UnverifiedNewer` on v3 because selected native behavior is unresolved; `2.1.323` is the first unpublished point above official latest; the nested CLAUDE.md size prefix reported in the official `2.1.309` note does not add containment; explicit known-bad deny-list (Research 378, Research 445, Research 459, Research 466, Research 473, Research 477, Research 478) | `prepare_claude_code_response_only` → `prepare_run` → `start_run` | `ClaudeCodeResponseOnlyDriver`; `StructuredRunDriver` |
| `cursor-agent.catalogue` | `swallowtail-adapter-cursor`; `swallowtail.cursor-agent.catalogue` | authenticated model catalogue; Cursor models stdio | approved executable and environment; provider-supported delegated Cursor subscription login | `cursor-agent.release-date`; exact `2026.07.01-41b2de7`, `2026.07.23-e383d2b`, `2026.08.04-aaa8809`, `2026.08.11-e8db854`, `2026.08.31-4057e58`, `2026.09.02-c22c1a3`, `2026.09.10-fd3934a`, `2026.09.15-d2fe57e`, `2026.09.18-9a7762b`, `2026.09.26-dd393fe`, `2026.09.28-64d2043`, `2026.10.01-14929f9`, `2026.10.14-941492e`, `2026.10.16-e3cb207`, `2026.10.18-ea085cb`, `2026.10.19-6bbf2c4`, and `2026.10.22-27dcf5f`; superseded same-date build `2026.10.14-0f9edde` rejected; no inferred gap; later dates permitted as visible unverified newer (Research 451) | `prepare_cursor(Catalogue)` → `prepare_catalogue` → `list_models` | `CursorCatalogueDriver`; `ModelCatalogDriver` |
| `cursor-agent.acp` | `swallowtail-adapter-cursor`; `swallowtail.cursor-agent.acp` | durable interactive session; ACP v1 stdio | approved executable and environment; provider-supported delegated Cursor subscription login; explicit ambient read-write workspace authority | `cursor-agent.release-date`; exact `2026.07.01-41b2de7`, `2026.07.23-e383d2b`, `2026.08.04-aaa8809`, `2026.08.11-e8db854`, `2026.08.31-4057e58`, `2026.09.02-c22c1a3`, `2026.09.10-fd3934a`, `2026.09.15-d2fe57e`, and `2026.09.18-9a7762b`, `2026.09.26-dd393fe`, `2026.09.28-64d2043`, and `2026.10.01-14929f9` (Research 395); no inferred gap; later dates permitted as visible unverified newer | `prepare_cursor(Acp)` → `prepare_session` → `open_session` | `CursorAcpDriver`; `InteractiveSessionDriver` |
| `cursor-agent.headless` | `swallowtail-adapter-cursor`; `swallowtail.cursor-agent.headless` | explicit-model one-prompt structured run with optional typed bracket model parameters (`fast`, `context`, `effort`), qualified high-effort `ReasoningSelection` on named Opus tuples only, assistant, thinking, tool, result, and usage events; Cursor stream JSON over stdio | approved executable and environment; provider-supported delegated Cursor subscription login; explicit read-only plan mode or read-write authority; optional closed Cursor-local Ask read mode on read authority and exactly qualified releases only, at qualified dispatch without an enforced read-only boundary; optional sandbox not selected | `cursor-agent.release-date`; exact `2026.07.01-41b2de7`, `2026.07.23-e383d2b`, `2026.08.04-aaa8809`, `2026.08.11-e8db854`, `2026.08.31-4057e58`, `2026.09.02-c22c1a3`, `2026.09.10-fd3934a`, `2026.09.15-d2fe57e`, and `2026.09.18-9a7762b`, `2026.09.26-dd393fe`, `2026.09.28-64d2043`, and `2026.10.01-14929f9` (Research 399); no inferred gap; later dates permitted as visible unverified newer | `prepare_cursor(Headless)` → `prepare_run` → `start_run` | `CursorHeadlessDriver`; `StructuredRunDriver` |
| `gemini-cli.acp` | `swallowtail-adapter-gemini`; `swallowtail.gemini.acp` | interactive session with negotiated model options, optional exact plan-mode selection on the read-only profile, bounded host text read/write callbacks, and one consumer-supplied streamable-HTTP MCP entry honoured on exact host `0.61.0` under `--approval-mode default` with gate-owned `proceed_once` (Research 362; Plan mode excludes unannotated MCP tools); ACP v1 stdio | approved executable; provider-supported Gemini Developer API-key profile | `gemini-cli.acp-agent`; `0.51.0..=0.61.0` on `gemini-cli.acp.v0.51.0` excluding unpublished `0.56.1` and `0.59.1`; exact `0.62.0` on `gemini-cli.acp.v0.62.0-tool-updates`; exact `0.63.0` on `gemini-cli.acp.v0.63.0-restricted-files`, with documented `.gemini`/redirection permission stops, real-path reads, and protected `.env.*` exceptions (Research 415); later stable points permitted as visible unverified newer | `prepare_gemini_acp` → `prepare_session` → `open_session`; read options from the authorized handle | `GeminiAcpDriver`; `InteractiveSessionDriver` |
| `gemini-cli.headless` | `swallowtail-adapter-gemini`; `swallowtail.gemini.headless` | one-prompt structured run with usage; stream-json stdio | approved executable and environment; provider-supported Gemini Developer API-key profile; explicit ambient harness configuration and durable transcript retention | `gemini-cli.headless-stream-json`; maintained `0.51.0..=0.61.0` excluding unpublished `0.56.1` and `0.59.1`; official npm/GitHub latest `0.63.0`, with `0.62.0` and `0.63.0` visible as `UnverifiedNewer` because noninteractive Plan policy allows `exit_plan_mode` to switch to YOLO (Research 417) | `prepare_gemini_cli(Headless)` → `prepare_run` → `start_run` | `GeminiHeadlessDriver`; `StructuredRunDriver` |
| `grok-build.acp` | `swallowtail-adapter-grok`; `swallowtail.grok-build.acp` | operation-private structured run and interactive session with session-negotiated model options; optional exact consumer-mediated one-shot permissions on interactive sessions; ACP v1 stdio | approved executable and environment; provider-supported delegated Grok subscription OAuth activated only through the advertised `cached_token` method | `grok-build.executable`; deprecated `0.2.114..=0.2.117`, maintained `1.0.4..=1.0.46` (`grok-4.6`); npm `latest` is `1.0.70` (Research 444 identity stop); `1.0.47` through `1.0.70` and unpublished `1.0.71` stay permitted unverified-newer; mid-gap `0.2.118..=0.2.121` and unprobed `1.0.0..=1.0.3` remain incompatible | `prepare_grok_build` → run or session profile → `start_run` or `open_session`; opt into `with_consumer_mediated_permissions` on the session profile; read authorized model options from the session handle | `GrokAcpDriver`; `StructuredRunDriver` and `InteractiveSessionDriver` |
| `grok-build.catalogue` | `swallowtail-adapter-grok`; `swallowtail.grok-build.catalogue` | authenticated non-inference model catalogue with ordered exact ids and the source default; Grok `--no-auto-update models` stdio | approved executable and prepared ambient environment; provider-supported delegated Grok subscription OAuth; authentication refresh and bounded catalogue metadata traffic permitted | `grok-build.executable`; `QualifiedOnly` window `1.0.30..=1.0.92`: deprecated `1.0.30..=1.0.45` on `grok-build.catalogue.models-text-v1` and maintained `1.0.46..=1.0.92` on `grok-build.catalogue.models-text-v2`; every older or newer point fails closed; Research 443 decodes the interpolated default-not-in-list header and Research 491 extends the same revision | `prepare_grok_build` → `prepare_catalogue` → `list_models` | `GrokCatalogueDriver`; `ModelCatalogDriver` |
| `kimi-code.acp` | `swallowtail-adapter-kimi`; `swallowtail.kimi.acp` | resource-scoped provider-session catalogue/import plus persistent interactive session with negotiated model options; ACP v1 stdio | approved executable; delegated Kimi membership OAuth reference; explicit opaque state-root identity for catalogue/import | `kimi-code.executable`; exact `0.28.1` plus qualified `0.29.0..=0.38.0` under `QualifiedOnly`; exact `0.39.0` and `0.39.1` are excluded for an uncontained process-authority change that Research 325 proved byte-identical through `0.43.0` and Research 403 reproduced both terminal-disabled and non-Bash local-spawn branches through official stable `2.1.1`; every point above `0.38.0` fails closed, including published `0.40.0..=0.43.1` and `2.0.0..=2.1.1`; the `2.0.0` reset adds an unmapped available-command filter but does not change the stop; ACP does not admit unverified-newer | `prepare_kimi_code(Acp)` → `prepare_session_catalogue`/`prepare_session_import` or `prepare_session` → typed operation; imported bindings then use ordinary `load_session` or `resume_session` | `KimiAcpDriver`; `ProviderSessionCatalogueDriver`, `ProviderSessionImportDriver`, and `InteractiveSessionDriver` |
| `kimi-code.headless` | `swallowtail-adapter-kimi`; `swallowtail.kimi.headless` | one-prompt structured run; stream-json stdio | approved executable and ambient harness configuration; delegated Kimi membership OAuth reference; durable provider retention | `kimi-code.executable`; `0.29.0..=0.32.0` under `kimi.headless.stream-json.v1`; `0.33.0..=0.43.1` and `2.0.0..=2.1.1` under `kimi.headless.stream-json.v2`; the split is the exact point where the default `-p` engine becomes agent-core-v2; unpublished `0.43.2`, `1.x`, and `2.0.3` remain outside the segments and exact `2.1.0` is excluded for its effective filesystem-authority change; synthetic stables above `2.1.1` may be visible `UnverifiedNewer` on the assessed revision | `prepare_kimi_code(Headless)` → `prepare_run` → `start_run` | `KimiHeadlessDriver`; `StructuredRunDriver` |
| `muse-code.headless` | `swallowtail-adapter-muse`; `swallowtail.muse-code.headless` | exact-model read-only structured run; Muse event JSONL over one joined stdio child | approved signed payload and environment; provider-supported local Meta account state without a credential lease; provider-enforced sandbox and read-only working resource | `muse-code.signed-payload`; exact opaque `0.2.1-R1215.1`; no unverified-newer execution | `prepare_muse_headless` → `prepare_run` → `start_run` | `MuseHeadlessDriver`; `StructuredRunDriver` |
| `command-code.headless` | `swallowtail-adapter-command-code`; `swallowtail.command-code.headless` | explicit-model read-only structured run or Contract 043 interactive turns with thinking, text, tool, result, and usage events; Command Code AgentEvent NDJSON over stdio | approved executable and environment; provider-supported local Command Code account state without a credential lease; plan-mode read-only working resource; structured `--no-session` or interactive exact private `--resume` | `command-code.npm`; 33 exact published stable points from `1.65.0` through `1.79.1`; behavior v1 through `1.72.4`, private model-selection v2 from `1.73.0`; published gaps excluded; `QualifiedOnly` | `prepare_command_code_headless` → `prepare_run` / `prepare_session` → `start_run` / `open_session`; prepared sessions expose fresh context-losing restoration | `CommandCodeHeadlessDriver`; `StructuredRunDriver` and `InteractiveSessionDriver` |
| `cline.acp` | `swallowtail-adapter-cline`; `swallowtail.cline.acp` | one bounded interactive session; ACP v1 stdio; optional portable `HarnessMode::Plan` via confirmed `session/set_config_option` `mode=plan` before the first prompt; no portable reasoning selection; generated image output remains unsupported; upstream `session/load` is not mapped | approved executable and environment; provider-supported local Cline account state without a credential lease; explicit working resource | `cline.package`; maintained `3.0.55..=3.0.74` except unpublished `3.0.59`; later stable points remain visible `UnverifiedNewer` (Research 457) | `prepare_cline_acp` → `prepare_session` → `open_session` | `ClineAcpDriver`; `InteractiveSessionDriver` |
| `cline.headless` | `swallowtail-adapter-cline`; `swallowtail.cline.headless` | one-prompt structured run with optional portable `HarnessMode::Plan` as canonical `--plan`; envelope NDJSON over stdio; no portable reasoning selection because qualified releases model-entitle and may normalize the value while this route selects no provider/model and gets no applied-tier acknowledgement | approved executable and environment; provider-supported local Cline account state without a credential lease; explicit working resource and host process deadline | `cline.package`; published `3.0.55`–`3.0.70`, excluding `3.0.59`; no unverified-newer execution | `prepare_cline_headless` → `prepare_run` → `start_run` | `ClineHeadlessDriver`; `StructuredRunDriver` |
| `goose.acp` | `swallowtail-adapter-goose`; `swallowtail.goose.acp` | one bounded interactive session; ACP v1 stdio; typed provider-authentication failures on `session/new` and `session/prompt`; one consumer streamable-HTTP MCP entry under a route-owned name; emission is not honouring | approved executable and environment; provider-supported local Goose config state without a credential lease; explicit working resource | `goose.release`; maintained exact points `1.50.1`, `1.51.0`, `1.52.0`, `1.53.0`, `1.54.0`, `1.55.0`, `1.56.0`, `1.57.0`, `1.58.0`, `1.58.1`, and `1.59.0` on `goose.acp.stdio-v2.auth-required`; Research 479 confirms equivalent unanswered-tool recovery and the selected cancelled-permission response | `prepare_goose_acp` → `prepare_session` → `open_session` | `GooseAcpDriver`; `InteractiveSessionDriver` |
| `kiro.acp` | `swallowtail-adapter-kiro`; `swallowtail.kiro.acp` | one bounded interactive session; ACP v1 stdio; one consumer-supplied streamable-HTTP MCP entry under a route-owned name; live honouring stays gated | approved executable and environment; provider-supported local Kiro account state without a credential lease; explicit working resource | `kiro-cli.release`; exact `2.21.4`; no unverified-newer execution | `prepare_kiro_acp` → `prepare_session` → `open_session` | `KiroAcpDriver`; `InteractiveSessionDriver` |
| `deepagents.acp` | `swallowtail-adapter-deepagents`; `swallowtail.deepagents.acp` | one bounded interactive session; ACP v1 stdio | approved executable and environment; provider-supported host-owned Anthropic or OpenAI API keys without a credential lease; explicit working resource | `deepagents-acp.package`; maintained `0.1.30..=0.1.34` under `QualifiedOnly`; no unverified-newer execution | `prepare_deepagents_acp` → `prepare_session` → `open_session` | `DeepAgentsAcpDriver`; `InteractiveSessionDriver` |
| `copilot-cli.acp` | `swallowtail-adapter-copilot-cli`; `swallowtail.copilot-cli.acp` | one bounded interactive session; ACP v1 stdio; no portable reasoning selection because exact `1.0.80` model-entitles startup effort and may substitute the selected model's default, while the route selects no model | approved executable and environment; provider-supported host GitHub Copilot account state without a credential lease; explicit working resource | `copilot-cli.package`; exact `1.0.80`; no unverified-newer execution | `prepare_copilot_cli_acp` → `prepare_session` → `open_session` | `CopilotCliAcpDriver`; `InteractiveSessionDriver` |
| `opencode.acp` | `swallowtail-adapter-opencode`; `swallowtail.opencode.acp` | one bounded interactive session; ACP v1 stdio on `opencode acp --pure`; one consumer MCP entry, stdio or streamable-HTTP, under a route-owned name; streamable-HTTP honouring accepted on exact `1.18.18`; host default agent model unverified | approved executable and environment; provider-supported host-owned OpenCode login without a credential lease; explicit working resource | `opencode.executable`; deprecated `1.18.18..=1.18.30`; maintained `1.18.31..=1.18.35` and `1.19.0..=1.19.4`; unpublished `1.18.36` is incompatible; `1.19.5` and `1.19.6` remain `UnverifiedNewer` pending native ACP recovery enforcement and evidence ([Research 500](../research/500-opencode-acp-native-recovery-producer.md)) | `prepare_opencode_acp` → `prepare_session` → `open_session` | `OpenCodeAcpDriver`; `InteractiveSessionDriver` |
| `mistral-vibe.headless` | `swallowtail-adapter-mistral-vibe`; `swallowtail.mistral-vibe.headless` | one-prompt structured run; streaming NDJSON over stdio; exact caller-decreasing maximum turns `1..=8` with omission fixed at `8` | approved executable and environment (`VIBE_CLI` unset or `python` on `2.25.7+`); provider-supported local Vibe config state without a credential lease; explicit working resource and host process deadline | `mistral-vibe.release`; maintained `2.25.4..=2.26.0`, excluding unpublished `2.25.6` and `2.25.9`; later stable releases visible as `UnverifiedNewer` | `prepare_mistral_vibe_headless` → `prepare_run` → `start_run` | `MistralVibeHeadlessDriver`; `StructuredRunDriver` |
| `qoder.headless` | `swallowtail-adapter-qoder`; `swallowtail.qoder.headless` | one-prompt structured run; stream-json stdio; adapter-owned fixed `--max-turns 8` AgentLoop ceiling | approved executable and environment; provider-supported local Qoder config state without a credential lease; explicit working resource and host process deadline | `qoder.package`; maintained `1.1.54..=1.1.65` on `qoder.headless.stdio-stream-json-v2` (Research 389); later stable points rejected under `QualifiedOnly` | `prepare_qoder_headless` → `prepare_run` → `start_run` | `QoderHeadlessDriver`; `StructuredRunDriver` |
| `deepseek-harness.jsonrpc` | `swallowtail-adapter-deepseek-harness`; `swallowtail.deepseek-harness.jsonrpc` | one explicit-model bounded structured run; initialize, prompt receipt, idle fold, shutdown; JSON-RPC 2.0 NDJSON over one joined owned process | approved exact `dsh-jsonrpc-agent-pkg-macos-arm64`; host Cordis configuration, explicit provider/model, and read-only working resource; no credential lease | `deepseek-harness.runtime-bin`; exact `0.1.0rc6`; no unverified-newer execution | `prepare_deepseek_harness_jsonrpc` → `prepare_run` → `start_run`; cancellation force-stops the owned process | `DeepSeekHarnessJsonRpcDriver`; `StructuredRunDriver` |
| `zcode.app-server` | `swallowtail-adapter-zcode`; `swallowtail.zcode.app-server` | one explicit-model bounded structured run; create with runtime-preferences reply, subscribe, send, idle fold, process-kill; line-delimited JSON over one joined interpreted `node` + `zcode.cjs` child | approved exact `zcode.cjs` and host-approved Node; host settings, explicit provider/model, host-supplied `plan` or `build`, and working resource; no credential lease | `zcode.runtime`; exact `0.16.3`; no unverified-newer execution | `prepare_zcode_app_server` → `prepare_run` → `start_run`; cancellation force-stops the owned process | `ZcodeAppServerDriver`; `StructuredRunDriver` |
| `deepseek-harness.local-server` | `swallowtail-adapter-deepseek-harness`; `swallowtail.deepseek-harness.local-server` | bounded structured run plus provider-session catalogue/search/models, control-free history pages, native fork, native cancel, and target-only archive; loopback HTTP and WebSocket `/api` over one joined `dsh web` child | host-approved `dsh` executable and Cordis configuration; exact loopback endpoint; explicit provider/model and read-only working resource; local unauthenticated access with no credential lease | `deepseek-harness.web`; exact selected RC points `0.1.0-rc.6`, `0.1.0-rc.7`, `0.1.0-rc.8`, `0.1.1-rc.1`, and `0.1.1-rc.2`; `--no-open` from `0.1.0-rc.8`; `0.1.2-rc.1` and later unqualified pending browser-auth adaptation (Research 411) | `prepare_deepseek_harness_web` → run, catalogue, history, fork, or archive profile → typed operation; history exposes no resume handle and fork remains route-local native authority; live smoke remains operator-gated | `DeepSeekHarnessWebDriver`; `StructuredRunDriver`, `ProviderSessionCatalogueDriver`, `ProviderSessionHistoryDriver`, and `ProviderSessionManagementDriver` |
| `oh-my-pi.rpc` | `swallowtail-adapter-oh-my-pi`; `swallowtail.oh-my-pi.rpc` | catalogue, one-prompt structured run, and interactive session with exact model/reasoning selection, typed questions, and optional bounded PNG input; negotiated RPC v2 chunked JSONL stdio | approved executable and environment; provider-supported local OMP authentication state; explicit ambient read authority and a provider-suppressed tool set | `oh-my-pi.package`; retained `17.2.9..=17.4.2` (deprecated) and maintained `18.0.0..=18.13.2` segments with separate private behavior revisions; exclusions `18.0.2`, `18.1.7`, `18.4.7`, and `18.6.2`; incompatible `17.4.3`/`17.4.4`; synthetic later stable `18.13.3` remains visible as `UnverifiedNewer` (Research 461) | `prepare_oh_my_pi_rpc` → catalogue, run, or session profile → `list_models`, `start_run`, or `open_session`; prepared sessions expose fresh context-losing restoration | `OhMyPiRpcDriver`; `ModelCatalogDriver`, `StructuredRunDriver`, and `InteractiveSessionDriver` |
| `pi.rpc` | `swallowtail-adapter-pi`; `swallowtail.pi.rpc` | catalogue, one-prompt structured run, and interactive session with optional bounded PNG input; strict LF JSONL RPC stdio | approved executable; maintainer-supported `pi/delegated-harness-auth` profile | `pi.package`; Deprecated `0.80.10`, `0.81.0`, `0.81.1`, `0.82.0..=0.82.1`, `0.83.0`, `0.84.0..=0.84.4`, `0.85.0..=0.85.1`, `0.86.0..=0.86.1`, `0.87.0..=0.87.1`, `0.99.0..=0.99.2`, `1.0.0..=1.0.4`, `1.1.0`, `1.2.0`, `1.3.0`, `1.4.0`, and `1.5.0..=1.5.2`; Maintained `1.6.0..=1.6.1`, `1.7.0`, and `1.8.0` on `pi.rpc.strict-lf-v1.6.0-aborted-tool-pairs` (Research 496); gaps `0.83.1`, `0.84.5`, `0.85.2`, `0.86.2`, `0.87.2` through `0.98.x`, `0.99.3+`, `1.0.5+`, `1.1.1+`, `1.2.1+`, `1.3.1+`, `1.4.1+`, `1.5.3+`, `1.6.2+`, and `1.7.1+`; later stable points `UnverifiedNewer` | `prepare_pi_rpc` → catalogue, run, or session profile → `list_models`, `start_run`, or `open_session`; run inputs carry attachments and session inputs opt into image-bearing turns | `PiRpcDriver`; `ModelCatalogDriver`, `StructuredRunDriver`, and `InteractiveSessionDriver` |
| `pi.sdk-sidecar` | `swallowtail-adapter-pi`; `swallowtail.pi.sdk-sidecar` | catalogue and fresh interactive session with prompt, steer, follow-up, ordered events, abort, joined close, and optional bounded PNG input; strict LF JSONL sidecar wire over stdio to the source-tagged Node sidecar | approved host launch recipe (interpreted Node plus the sidecar entry point) and environment; maintainer-supported `pi/delegated-harness-auth` profile | `pi.sdk-sidecar.package`; exact published points `0.84.2`, `0.84.3`, `0.84.4`, `0.85.0`, `0.85.1`, `0.86.0`, `0.86.1`, `0.87.0`, `0.87.1`, `0.99.0`, `0.99.1`, `0.99.2`, `1.0.0`, `1.0.1`, `1.0.2`, `1.0.3`, `1.0.4`, and `1.1.0`; unpublished gaps stay excluded; maintained Node `22.23.2..=22.23.3` segment (Research 396), exact v1 wire and source (Research 400), or explicit `swallowtail-pi-sdk-jsonl-v2` with the matching v2 source and SDK `1.1.0` only (Research 495); no unverified-newer posture; Node `22.23.3` keeps default TLS verification with bundled NSS 3.125 roots, and provider-endpoint compatibility is not inferred (Research 396) | `prepare_pi_sdk_sidecar_session` → `open_session`, `load_session`, or `resume_session`; new sessions return the exact restart binding, load completes bounded typed replay before readiness; bootstrap verifies wire, behavior, SDK, Node, leased cwd, provider, model, and tool identity before provider work, with an additional v2 source tag and SHA-256 check before SDK import | `PiSdkSidecarDriver`; `ModelCatalogDriver` and `InteractiveSessionDriver` |
| `qwen.headless` | `swallowtail-adapter-qwen`; `swallowtail.qwen.headless` | catalogue, structured run, and turn-scoped interactive continuation; structured CLI stream JSON with one joined child per run or turn; read-only resource resolution rejects the reserved Qwen SSH workspace path before run/turn process start; optional portable `HarnessMode::Plan` as `--approval-mode plan` on exact `0.21.15`, `0.22.0`, `0.22.1`, `0.22.2`, and `0.22.3`; exact `0.21.15` reasoning control for `qwen3.8-max` and `qwen3.8-max-preview`; exact adapter-local caller-decreasing turn/tool budgets | approved executable; maintainer-supported `qwen-code/delegated-harness-auth` profile | `qwen-code.package`; deprecated `0.19.11..=0.20.1`; deprecated `0.21.0..=0.21.14`; exact maintained `0.21.15` reasoning-control revision with adapter-local budgets; same-revision maintained `0.22.0..=0.27.2` excluding unpublished `0.22.4`, `0.23.5`, and `0.25.4`; unpublished `0.21.16` incompatible; then permitted unverified-newer stable points | `prepare_qwen_catalogue` → `list_models`, or `prepare_qwen_headless` → run or session profile → `start_run` or `open_session`; later turns privately use the exact observed provider session ID | `QwenHeadlessDriver`; `ModelCatalogDriver`, `StructuredRunDriver`, and `InteractiveSessionDriver` |

`muse-code.headless` carries no `prepare_working_state_restoration` (no
interactive route). `command-code.headless` interactive continuity is private
exact-id only; prepared sessions expose only fresh context-losing restoration
and no public load/resume. Research 402 qualifies the exact published points
from `1.65.0` through `1.79.1`, preserving the `1.65.0` baseline and published
gaps. Starting at `1.73.0`, configured plan-lane models may take precedence
over `-m`; an opt-in bounded debug observation reports requested and
CLI-selected IDs without claiming remote backend identity; the
`model_request_start` event remains absent from public activity. Research 347 live
acceptance remains bound to exact `1.65.0` on
`deepseek/deepseek-v4-flash`. Research 330 stays the
exact-`1.54.0` paid-model record. Research 116/118 remain bound to
`1.15.1`. Dispositions are in their guides. `into_parts` and,
for these headless routes, `low_level_driver` are omitted per the
prepared-facade authoring guide's recorded omissions (antigravity, cursor,
muse, command-code).

`claude-code.response-only` binds an optional host-approved read-only working
resource solely as the native child's working directory. Recorded provider
evidence — the Desktop card 297 gap report (2026-09-06), this card's
dependency — shows that with tools suppressed the native CLI still behaves
cwd-relatively: it resolves project settings from the working directory,
discovers `CLAUDE.md` upward from it, and derives git context from it. The
scratch-directory fixture (`claude_code_response_only_project_location`)
freezes the Swallowtail-owned half of that posture under the card's
no-live-call constraint: the child runs in the leased directory, tools stay
suppressed from the child's own argv, and cwd-relative resolution anchors at
that directory, with upward `CLAUDE.md` and git resolution exercised against
an ancestor anchor. Upward resolution may read above the leased directory,
which is one reason this is a location, never a boundary (Contract 013); the
route remains `AmbientHost`.

### Install guidance

An absent installed-executable discovery outcome may carry descriptive vendor
guidance. The command is text only: Swallowtail never executes it, infers a
package manager, or attaches guidance to a present executable.

| Route(s) | Install guidance |
| --- | --- |
| <code>claude-code.headless</code>, <code>claude-code.response-only</code> | <code>curl -fsSL https://claude.ai/install.sh &#124; bash</code> — [Claude Code installation](https://code.claude.com/docs/en/getting-started), frozen 2026-09-06 |
| <code>codex.exec</code>, <code>codex.app-server</code> | <code>curl -fsSL https://chatgpt.com/codex/install.sh &#124; sh</code> — [Codex CLI installation](https://github.com/openai/codex/blob/main/README.md#installing-and-running-codex-cli), frozen 2026-09-06 |
| <code>grok-build.acp</code> | <code>curl -fsSL https://x.ai/cli/install.sh &#124; bash</code> — [Grok Build installation](https://docs.x.ai/build/overview), frozen 2026-09-06 |

## Attached Harness Network

| Route | Crate and driver | Role and transport | Explicit target and access | Version axis | Prepared path | Low-level escape hatch |
| --- | --- | --- | --- | --- | --- | --- |
| `kimi-code.local-server` | `swallowtail-adapter-kimi`; `swallowtail.kimi.local-server` | catalogue, retained one-prompt structured run, interactive session, exact-turn reconciliation, optional settled reconcile then replay-free resume, controlled attached-turn detachment, and inactive provider-session archive/restore; local REST and WebSocket v2 | approved loopback server endpoint and opaque server-bearer lease; Kimi retains its separate harness account and configuration | `kimi-code.executable`; exact `0.28.1`, exact `0.29.0`, qualified `0.29.1..=0.30.0`, exact `0.31.0`, exact `0.31.1`, qualified `0.32.0..=0.34.0`, qualified `0.35.0..=0.39.1` heartbeat-ping, qualified `0.40.0..=0.43.1`, and qualified `2.0.0..=2.1.1` under `AllowUnverified`; from `0.40.0` Bash `cwd` is not checked against the workspace; unpublished `0.39.2`, `0.40.2`, `0.41.1`, `0.42.1`, `0.43.2`, `1.x`, and `2.0.3` stay incompatible; later stables may be visible unverified newer | `prepare_kimi_local_server_attached` or `start_kimi_local_server_owned` → catalogue, run, session, reconciliation, archive, restore, or ACP-binding-import profile → its typed operation; a prepared reconciliation and session may compose through `prepare_settled_session_restoration` | `KimiLocalServerDriver`; `ModelCatalogDriver`, `StructuredRunDriver`, `InteractiveSessionDriver`, `ProviderSessionReconciliationDriver`, and `ProviderSessionManagementDriver` |
| `opencode.http` | `swallowtail-adapter-opencode`; `swallowtail.opencode.http` | resource-scoped provider-session catalogue/import, newest-first provider history pages over bounded session-message replay, and read-only interrupted-turn reconciliation with optional settled bounded load; model catalogue; operation-private structured run with catalogue-gated reasoning, zero-retry harness-validated JSON Schema, optional bounded PNG input, and optional one-shot permission or ordered-question callbacks; interactive session with the same opt-in input/callback subset; opt-in callback-free active-turn detachment with durable binding and later reconciliation; inactive provider-session delete; HTTP/SSE | approved attached-server endpoint; maintainer-supported delegated-auth credential profile | `opencode.server`; qualified published segments from `1.14.48` through `1.19.5`, including maintained `1.18.11..=1.18.35` and `1.19.0..=1.19.4`, plus exact `1.19.5`; unpublished `1.18.36` is incompatible; later stable points may be visible unverified newer with no import, reconciliation, history, or detachment qualification. Exact `1.19.6` rejects prompt-capable operations pending recovery qualification ([Research 498](../research/498-opencode-http-1-19-6-schema-fidelity.md)) | `prepare_opencode_attached` → session catalogue/import/history/reconciliation, model catalogue, run, session, or delete profile → typed operation; imported bindings then use ordinary `load_session` or `resume_session`; a prepared reconciliation and session may compose through `prepare_settled_session_restoration`; selected read-only sessions use `with_active_turn_detachment` before dispatch | `OpenCodeHttpDriver`; `ProviderSessionCatalogueDriver`, `ProviderSessionImportDriver`, `ProviderSessionHistoryDriver`, `ProviderSessionReconciliationDriver`, `ModelCatalogDriver`, `StructuredRunDriver`, `InteractiveSessionDriver`, and `ProviderSessionManagementDriver` |

## External Provider-Session Import Classification

The counts below split combined solution rows by transport. Support requires a
qualified catalogue, exact revalidation, bounded replay, public continuation,
resource binding, activity truth, and exact version evidence.

| Classification | Routes | Promotion boundary |
| --- | --- | --- |
| supported (3) | `codex.app-server`; `kimi-code.acp`; `opencode.http` | complete production profile |
| attachment-only (2) | `claude-agent.acp`; `kimi-code.local-server` | qualified catalogue plus exact list-to-attachment revalidation; Kimi also needs bounded transcript replay |
| blocked (3) | `cursor-agent.acp`; `gemini-cli.headless`; `pi.rpc` | Cursor needs an exact list/load/resume corpus; Gemini needs a side-effect-free list or export before lookup/history qualification; Pi's RPC wire cannot prove stored-cwd equality with the host lease, so `pi.rpc` stays fresh-only |
| discovery-only (1) | `claude-agent.sdk` | bounded `listSessions` exposes provider session metadata, but the route has no import binding or replay surface; resume requires an independently supplied exact `SessionResumeBinding` |
| catalogue/history-only (1) | `deepseek-harness.local-server` | native bounded catalogue and control-free history are corpus-qualified; live smoke remains operator-gated; import, load, resume, and provider-session identity transfer remain unsupported |
| not applicable (28) | `codex.exec`; `kimi-code.headless`; `claude-code.headless`; `claude-code.response-only`; `cursor-agent.catalogue`; `cursor-agent.headless`; `qwen.headless`; `antigravity.catalogue`; `antigravity.headless`; `gemini-cli.acp`; `grok-build.acp`; `grok-build.catalogue`; `muse-code.headless`; `command-code.headless`; `deepseek-harness.jsonrpc`; `oh-my-pi.rpc`; `anthropic.managed-agent`; `zcode.app-server`; `cline.acp`; `cline.headless`; `goose.acp`; `copilot-cli.acp`; `opencode.acp`; `mistral-vibe.headless`; `qoder.headless`; `kiro.acp`; `deepagents.acp`; `pi.sdk-sidecar` | selected route exposes no reusable external provider-session identity; `pi.sdk-sidecar` qualifies its own Contract 017 load and resume but exposes no foreign-session import surface by design |
No row inherits capability from another transport or provider family. See
[the import guide](provider-session-import.md) and
[Research 096](../research/096-provider-session-import-route-classification.md)
for the operation-level audit.

Interrupted-turn recovery is classified separately because session-scoped
observation, exact-turn terminal proof, history-only recovery, and live stream
reattachment are not equivalent. See the
[reconciliation guide](provider-operation-reconciliation.md) and
[working-state restoration guide](working-state-restoration.md). Every prepared
interactive harness route now exposes one static post-restart action: Codex,
OpenCode, and Kimi local reconcile; Claude Agent ACP and Kimi ACP recover with
complete bounded replay; Cursor and Grok attach to the exact provider session
while discarding non-authoritative replay; Antigravity continuation, Command
Code interactive, Gemini ACP, Oh My Pi RPC, Pi RPC, and Qwen continuation
create an explicitly context-losing replacement. Hosted Anthropic and DeepSeek continuation, xAI WebSocket,
attached Ollama, and ordinary Alibaba conversations also create a
context-losing replacement. OpenAI Realtime and Gemini Live create a fresh
media connection with no media-state claim. Swallowtail does not restart
one-prompt operations. Cline `3.0.62` and later can retry or continue provider
work internally; the route exposes no separate attempt or usage records.

## Hosted Direct And Provider-Owned State

| Route | Crate and driver | Role and transport | Explicit target and access | Version axis | Prepared path | Low-level escape hatch |
| --- | --- | --- | --- | --- | --- | --- |
| `anthropic.messages` | `swallowtail-adapter-anthropic`; `swallowtail.anthropic.direct` | catalogue; one-attempt structured inference with optional bounded PNG input or provider-owned web search; resource-free consumer-tool continuation session; exact `claude-opus-4-7` effort `low\|medium\|high\|xhigh\|max` on both prepared profiles; adapter-local `AnthropicThinkingMode::adaptive()` omitted-display thinking on the same model, with bounded private block replay on continuation; HTTP/SSE | approved `api.anthropic.com` endpoint; provider-supported public API key and pay-as-you-go billing | no ordered axis; exact `anthropic-2023-06-01` facade | `prepare_anthropic_direct` → catalogue, inference-attempt, or session profile → `list_models`, `start_run`, or `open_session`; effort and thinking are fixed during preparation and restoration, unsupported models/values reject before network work, and no summarized-display, hidden-reasoning, or effective-thinking claim is made; image and search remain structured-run options | `AnthropicDirectDriver`; `ModelCatalogDriver`, `StructuredRunDriver`, and `InteractiveSessionDriver` |
| `kimi-platform.chat` | `swallowtail-adapter-kimi-platform`; `swallowtail.kimi-platform.direct-chat` | catalogue and structured run; HTTP/SSE | approved `api.moonshot.ai` endpoint; Platform API key and pay-as-you-go billing | no ordered axis; exact `kimi-platform-chat-2026-07-21` facade | `prepare_kimi_platform_direct` → `prepare_catalogue` or `prepare_inference_attempt` → `list_models` or `start_run` | `KimiPlatformDirectDriver`; `ModelCatalogDriver` and `StructuredRunDriver` |
| `deepseek.continuation` | `swallowtail-adapter-deepseek`; `swallowtail.deepseek.direct` | catalogue; one-request structured run with exact enabled `low\|high\|max` reasoning or adapter-local disabled thinking; interactive direct continuation fixed to enabled `low\|high\|max`; OpenAI-compatible HTTP/SSE | exact `https://api.deepseek.com` target; Open Platform API key | `deepseek.openai-chat-facade`; exact opaque revision | `prepare_deepseek_direct` → catalogue, run, or session profile → `list_models`, `start_run`, or `open_session`; disabled runs omit portable reasoning and `reasoning_effort`, while one enabled selection remains fixed across continuation and fresh restoration; disabled sessions, aliases, and mismatches reject before network work | `DeepSeekDirectDriver`; `ModelCatalogDriver`, `StructuredRunDriver`, and `InteractiveSessionDriver` |
| `alibaba.conversations` | `swallowtail-adapter-alibaba-model-studio`; `swallowtail.alibaba-model-studio.conversations-responses` | resource-free structured run and interactive provider conversation; retained profile adds load plus newest-first provider history pages over the ascending items walk; HTTPS/SSE | approved Singapore workspace endpoint; general API key and pay-as-you-go billing | no ordered axis; exact `openai-conversations-responses` facade | `prepare_alibaba_model_studio` → run, delete-on-close conversation, retained conversation, retained history, or retained-management profile → start, open/load/restore, history page, or delete; delete-on-close maps to fresh replacement while retained maps to recovery | `AlibabaModelStudioDriver`; `StructuredRunDriver`, `InteractiveSessionDriver`, `ProviderSessionHistoryDriver`, and `ProviderSessionManagementDriver` |
| `openai.background` | `swallowtail-adapter-openai`; `swallowtail.openai.background` | retained structured run with exact reasoning, provider-native JSON Schema, adapter-local explicit standard service-tier dispatch, optional controlled detachment, and exact read-only run reconciliation; HTTP/SSE background Responses | exact public API endpoint; public API key and pay-as-you-go billing | `openai.responses-background-facade`; exact opaque `openai-responses-background-2026-08-23-service-tier` revision | `prepare_openai_background` → `prepare_background_run` → `start_run`, or `prepare_run_reconciliation` → `reconcile`; explicit `default` is ordinary attached/one-reattachment dispatch-only, selected detachment rejects, and selected-tier checkpoints cannot restart reconciliation | `OpenAiBackgroundDriver`; `StructuredRunDriver` and `ProviderRunReconciliationDriver` |
| `anthropic.managed-agent` | `swallowtail-adapter-anthropic`; `swallowtail.anthropic.managed-agent` | provider-hosted harness structured run with opt-in exact-run reconciliation and separate inactive recovered-resource cleanup; managed-agent HTTPS/SSE | approved first-party endpoint; public API key, pay-as-you-go billing, and operator-owned agent version | `anthropic.managed-agents-facade`; exact opaque revision | `prepare_anthropic_managed_agent` → ordinary or recoverable `prepare_managed_run` → `start_run`; later `prepare_run_reconciliation` → `reconcile`, or `prepare_recovered_cleanup` → `cleanup` | `AnthropicManagedAgentDriver`; `StructuredRunDriver`, `ProviderRunReconciliationDriver`, and `ProviderRecoveredResourceCleanupDriver` |

## Realtime Connections

| Route | Crate and driver | Role and transport | Explicit target and access | Version axis | Prepared path | Low-level escape hatch |
| --- | --- | --- | --- | --- | --- | --- |
| `xai.responses-websocket` | `swallowtail-adapter-xai`; `swallowtail.xai.websocket` | one-response structured run and connection-scoped interactive session with exact model-qualified reasoning and positive output-token bounds; Responses WebSocket | approved `/v1/responses` endpoint; xAI public API key and pay-as-you-go billing | `xai.responses-websocket-facade`; exact opaque revision | `prepare_xai_responses_websocket` → run or session profile → `start_run` or `open_session`; `grok-4.5` admits reasoning `low\|medium\|high`, `grok-4.6` also admits `xhigh`, and both admit `max_output_tokens` through `2_147_483_647`; choices are fixed through continuation and fresh context-losing restoration, and dispatch makes no acceptance or effectiveness claim | `XaiWebSocketDriver`; `StructuredRunDriver` and `InteractiveSessionDriver` |
| `openai.realtime` | `swallowtail-adapter-openai`; `swallowtail.openai.realtime` | realtime media session with exact output-token maximum and session-scoped reasoning effort; WebSocket | approved public Realtime endpoint; OpenAI public API key and pay-as-you-go billing | `openai.realtime-facade`; exact opaque revision `openai-realtime-reasoning-2026-08-27` | `prepare_openai_realtime` → `prepare_realtime_session` → `open_session` or fresh realtime restoration | `OpenAiRealtimeDriver`; `RealtimeMediaSessionDriver` |
| `gemini.live` | `swallowtail-adapter-gemini`; `swallowtail.gemini.live` | realtime media session with exact `minimal\|low\|medium\|high` reasoning selection, optional positive output-token maximum through `65_536`, and adapter-local default-only sliding-window context compression on `gemini-3.1-flash-live-preview`; Gemini Live raw WebSocket | approved Gemini Live endpoint; project authorization API key | `gemini.live-facade`; exact opaque `...BidiGenerateContent.thinking-output-max-context-compression-2026-08-23` revision | `prepare_gemini_live` → `prepare_live_session` → `open_session` or fresh realtime restoration; selected controls remain fixed across initial setup, one planned rollover, and fresh restoration; omission keeps `MINIMAL`, omits `maxOutputTokens` and `contextWindowCompression`, and claims neither caller selection nor effective compression | `GeminiLiveDriver`; `RealtimeMediaSessionDriver` |

## Auxiliary Hosted Catalogue Branches

These branches report provider or control-plane inventory for existing
solutions. They are not extra inference routes, and their results do not claim
compatibility with the solution transport beside them.

| Provider scope | Driver | Exact source and access | Prepared path |
| --- | --- | --- | --- |
| Alibaba Model Studio | `swallowtail.alibaba-model-studio.deployable-models` | international deployable-model control plane; general API key | `prepare_alibaba_deployable_models` → `prepare_catalogue` → `list_models` |
| Gemini | `swallowtail.gemini.models` | Gemini Developer API `models.list`; project API key | `prepare_gemini_models` → `prepare_catalogue` → `list_models` |
| OpenAI | `swallowtail.openai.models` | public Models API; OpenAI public API key | `prepare_openai_models` → `prepare_catalogue` → `list_models` |
| xAI | `swallowtail.xai.models` | public language-models API; xAI public API key | `prepare_xai_models` → `prepare_catalogue` → `list_models` |

## Embedded SDK

| Route | Crate and driver | Role and transport | Explicit target and access | Version axis | Prepared path | Low-level escape hatch |
| --- | --- | --- | --- | --- | --- | --- |
| `bedrock.runtime` | `swallowtail-adapter-bedrock`; `swallowtail.amazon-bedrock.direct` | structured run; Rust SDK EventStream | approved regional Runtime target and explicit `BedrockCloudClientConfig`; delegated cloud-provider identity | semantic SDK points `1.136.0` and `1.139.0..=1.153.0` under `AllowUnverified`, excluding `1.137.0`, `1.138.0`, and yanked `1.144.0`; exact Runtime service revision | `prepare_bedrock` → `runtime` → `prepare_inference_attempt` → `start_run` | `BedrockDirectDriver`; `StructuredRunDriver` |
| `bedrock.catalogue` | `swallowtail-adapter-bedrock`; `swallowtail.amazon-bedrock.catalogue` | model catalogue; Rust SDK control plane | approved regional control-plane target and explicit `BedrockCloudClientConfig`; delegated cloud-provider identity | semantic SDK points `1.148.0`, `1.150.0..=1.155.0`, and `1.157.0..=1.166.0` under `AllowUnverified`, excluding unqualified `1.149.0` and yanked `1.156.0`; exact control-plane service revision | `prepare_bedrock` → `catalogue` → `prepare_catalogue` → `list_models` | `BedrockCatalogueDriver`; `ModelCatalogDriver` |

`prepare_bedrock` binds only the shared execution host, region, and explicit
credential provider. Its typed `runtime` and `catalogue` branches still require
separate configured-instance identity, target, access profile, evidence,
descriptor, version axes, preflight plan, and low-level driver. The direct
route-specific constructors remain available.

## Local Model Runtimes

| Route | Crate and driver | Role and transport | Explicit target and access | Version axis | Prepared path | Low-level escape hatch |
| --- | --- | --- | --- | --- | --- | --- |
| `ollama.attached` | `swallowtail-adapter-ollama`; `swallowtail.ollama.native-attached` | inventory, structured run, and bounded interactive transcript replay with selected-model reasoning evidence, optional adapter-local `options.num_ctx`, and provider-native JSON Schema on structured runs; native HTTP/NDJSON | approved attached-runtime endpoint; local unauthenticated compute | `ollama.runtime`; Deprecated `0.14.0..=0.34.4` and `0.35.0..=0.35.1` under `ollama.native-text-v1`; Maintained `0.40.0..=0.40.11` under `ollama.native-text-v1.manifest-list-runner`; excluding `0.32.2` and `0.32.10`; `0.34.5` and unpublished `0.35.2` through `0.39.x` are interior gaps; official stable `0.40.12` is `UnverifiedNewer` with its selected dependency and renderer adaptation closed at source level (Research 468) | `prepare_ollama_attached` → inventory, inference-attempt, or session profile → `observe_inventory`, `start_run`, or `open_session`; prepared sessions expose context-losing restoration and commit only clean terminal turns | `OllamaNativeAttachedDriver`; `ModelCatalogDriver`, `StructuredRunDriver`, and `InteractiveSessionDriver` |
| `llama-cpp.attached` | `swallowtail-adapter-llama-cpp`; `swallowtail.llama-cpp.attached-openai-chat` | catalogue and structured run; HTTP/SSE | approved external server endpoint; local unauthenticated compute | `llama.cpp.attached-runtime`; exact opaque set `b9910-f5525f7e7` and `b11429-d81235049`, `QualifiedOnly`; published stable `v0.2.0` through `v0.5.0` remain unqualified gaps (Research 421) | `prepare_llama_cpp_attached` → `prepare_catalogue` or `prepare_inference_attempt` → `list_models` or `start_run` | `LlamaCppAttachedDriver`; `ModelCatalogDriver` and `StructuredRunDriver` |
| `llama-cpp.owned` | `swallowtail-adapter-llama-cpp`; `swallowtail.llama-cpp.owned-b10069-openai-chat` | owned ephemeral serving lifecycle with optional adapter-local `--ctx-size N` and `--reasoning off` dispatch; process plus HTTP/SSE | approved `llama-server` executable and exact GGUF artifact; local unauthenticated compute | `llama.cpp.owned-runtime`; exact opaque b10069/178a6c449 revision | `prepare_llama_cpp_owned` → optional `LlamaCppContextSize` (`1..=2147483647`) and optional `LlamaCppReasoningSelection::Disabled` → `prepare_serving_start` → `start` and returned-handle `stop`; omission preserves no context and no reasoning flag | `LlamaCppOwnedDriver`; `ServingInstanceDriver` |

## Provider Session Lifecycle

This matrix classifies the selected production driver and transport only.
`unsupported` means the route has persistent provider sessions but has not
qualified the requested management action. `not-applicable` means the route's
current operation shape has no user-managed persistent provider session.

Another CLI, SDK, REST route, filesystem path, application UI, or private
provider surface cannot substitute for the selected driver. Driver-owned
cleanup releases resources created or attached by an operation. It never
creates a management binding or satisfies user-directed archive, restore, or
delete.

<!-- provider-session-lifecycle-matrix:start -->
| Route | Persistent-session posture | Management binding | Archive | Restore | Delete | Deletion strength | Version posture | Driver-owned cleanup |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `antigravity.catalogue` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | maintained `1.1.9..=1.3.1` except unpublished `1.2.18`; later stable points remain visible `UnverifiedNewer` (Research 380, Research 449 identity freeze); catalogue has no provider session | process and task cleanup only |
| `antigravity.headless` | `unsupported` | `no` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | deprecated `1.1.9..=1.1.17` plus qualified exact `1.2.11` with `AGY_CLI_MODEL_API_MAX_RETRIES=0` pinned and a planned effort required in dispatch (Research 359, retry disabled, no Contract 023 exception); `1.1.18..=1.2.10` stay unqualified; structured runs and exact-id continuation preserve provider state without exposing public session identity | each run or turn joins its process and task; provider state is preserved |
| `codex.exec` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | qualified exec segments through `0.171.0` on the existing behavior revision, with the unpublished `0.155.2` gap retained (Research 410, Research 452, Research 487); no persistent-session claim | run and process cleanup only |
| `codex.app-server` | `supported` | `yes` | `supported` | `supported` | `supported` | `ProviderHardDeleted` | qualified segments through `0.171.0`: `0.80.0..=0.81.0`, `0.84.0..=0.107.0`, `0.110.0..=0.130.0`, `0.131.0..=0.155.1`, `0.156.0..=0.156.1`, `0.157.0..=0.157.1`, `0.158.0`, and `0.159.0..=0.171.0`; excludes `0.82.0..=0.83.0`, `0.108.0..=0.109.0`, unpublished `0.149.2`, `0.150.2`, `0.151.1`, `0.152.2`, `0.154.1`, and `0.155.2`; archive from `0.80.0`, restore from `0.92.0` (best-effort descendant restore from `0.166.0`, guarantee remains `TargetOnly`), delete from `0.140.0`; later stable points may be visible `UnverifiedNewer`; `thread/delete` refuses before effect while the target or one of its descendants has an attached child on the provider's local thread store, which is the default and the only store that can create attached children, and ordinary listing hides attached children (Research 467, Research 488) | attachment and process cleanup only; provider state is preserved |
| `claude-agent.acp` | `supported` | `yes` | `unsupported` | `unsupported` | `supported` | `ProviderDataDeleted` | `0.53.0..=0.100.0` plus eight exact frozen points through `0.106.0`, excluding unpublished `0.58.0`; later stable releases are visible `UnverifiedNewer` (Research 460, 469, 470, 471) | durable structured runs preserve history; the opt-in temporary profile closes then deletes its operation-private session |
| `claude-agent.sdk` | `unsupported` | `no` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | qualified maintained package segment `0.3.284..=0.3.322` and coupled native segment `2.1.284..=2.1.322` with the unpublished `0.3.297`/`0.3.298`/`0.3.313`/`0.3.320` and `2.1.297`/`2.1.298`/`2.1.313`/`2.1.320` points excluded on the claims and absent from the maintained pair map (Research 472), maintained Node segment `22.23.2..=22.23.3` (Research 387), wire, and sidecar source-tag points; qualified through `0.3.322`/native `2.1.322` by [frozen original proof](../knowledge/operations/claude-agent-sdk-trusted-qualification.md); package/native v1 through318 and v2 from319 preserve managed denial without a callback and continued output; a newer Node that passes the sidecar floor may open only as observed `UnverifiedNewer` with its version recorded; provider persistence is opt-in, and retained sessions are resumable without replay while listing remains metadata-only | one caller cleanup deadline bounds turn resolution, interruption, close, escalation, root join, and both lease releases; the sidecar joins its retained native handle to a declared 2000 ms bound and the host makes the declared descendant termination attempt; `OwnedTreeEmpty` alone reports `Clean`, confirmed root-only completion is the accepted `Degraded` posture, and an observed survivor or unconfirmed root exit is cleanup failure |
| `claude-code.headless` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | Deprecated `2.1.220..=2.1.286` on stream-json.v1 and Maintained `2.1.287..=2.1.317` on stream-json.v2, excluding unpublished `2.1.244`, `2.1.249`, `2.1.253` through `2.1.256`, `2.1.262`, `2.1.264`, `2.1.279`, `2.1.297`, `2.1.298`, and `2.1.313`; qualified ceiling `2.1.317`, with `2.1.318` through `2.1.322` `UnverifiedNewer` because Research 477 stops on the selected deny-instead-of-prompting permission setting; later settings reachability remains unresolved on the changed native binaries (Research 478; Research 473; Research 466; Research 459; Research 445; Research 423 records the v2 hook adaptation); every run disables session persistence | process and task cleanup only; no provider session is retained |
| `claude-code.response-only` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | supported `2.1.227..=2.1.278` on `stream-json.v1` (Deprecated), `2.1.280..=2.1.281` on `stream-json.v2` (Deprecated), and `2.1.282..=2.1.319` on `stream-json.v3` (Maintained) excluding unpublished `2.1.244`, `2.1.249`, `2.1.253` through `2.1.256`, `2.1.262`, `2.1.264`, `2.1.279`, `2.1.297`, `2.1.298`, `2.1.313`, and `2.1.320`; `2.1.321` and `2.1.322` are `UnverifiedNewer` because changed native behavior is unresolved on both selected platforms; `2.1.323` is the first unpublished point above official latest; v3 records the reduced linked-instruction read set, and the nested CLAUDE.md size prefix reported in the official `2.1.309` note does not add containment (Research 378, Research 445, Research 459, Research 466, Research 473, Research 477, Research 478); every run disables session persistence and exposes no reusable provider identity | process and task cleanup only; no provider session is retained |
| `cursor-agent.catalogue` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | exact qualified `2026.07.01-41b2de7`, `2026.07.23-e383d2b`, `2026.08.04-aaa8809`, `2026.08.11-e8db854`, `2026.08.31-4057e58`, `2026.09.02-c22c1a3`, `2026.09.10-fd3934a`, `2026.09.15-d2fe57e`, `2026.09.18-9a7762b`, `2026.09.26-dd393fe`, `2026.09.28-64d2043`, `2026.10.01-14929f9`, `2026.10.14-941492e`, `2026.10.16-e3cb207`, `2026.10.18-ea085cb`, `2026.10.19-6bbf2c4`, and `2026.10.22-27dcf5f` (Research 451); superseded same-date build `2026.10.14-0f9edde` rejected; no inferred gap; later dates remain visible `UnverifiedNewer`; catalogue has no provider session | process cleanup only |
| `cursor-agent.acp` | `unsupported` | `no` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | exact qualified `2026.07.01-41b2de7`, `2026.07.23-e383d2b`, `2026.08.04-aaa8809`, `2026.08.11-e8db854`, `2026.08.31-4057e58`, `2026.09.02-c22c1a3`, `2026.09.10-fd3934a`, `2026.09.15-d2fe57e`, and `2026.09.18-9a7762b`, `2026.09.26-dd393fe`, `2026.09.28-64d2043`, and `2026.10.01-14929f9` (Research 395); no inferred gap; later dates remain visible `UnverifiedNewer`; load suppresses history-read and per-turn replay failures, so advertisement cannot qualify continuation recovery or lifecycle management | connection, resource, process, and task cleanup only; provider session state is preserved |
| `cursor-agent.headless` | `unsupported` | `no` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | exact qualified `2026.07.01-41b2de7`, `2026.07.23-e383d2b`, `2026.08.04-aaa8809`, `2026.08.11-e8db854`, `2026.08.31-4057e58`, `2026.09.02-c22c1a3`, `2026.09.10-fd3934a`, `2026.09.15-d2fe57e`, and `2026.09.18-9a7762b`, `2026.09.26-dd393fe`, `2026.09.28-64d2043`, and `2026.10.01-14929f9` (Research 399); no inferred gap; later dates remain visible `UnverifiedNewer`; durable provider state exposes no public session identity | process and task cleanup only; provider state is preserved |
| `gemini-cli.acp` | `unsupported` | `no` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | `0.51.0..=0.61.0` on `gemini-cli.acp.v0.51.0`, exact `0.62.0` on `gemini-cli.acp.v0.62.0-tool-updates`, and exact `0.63.0` on `gemini-cli.acp.v0.63.0-restricted-files` (Research 415); unpublished `0.56.1` and `0.59.1` stay excluded; later stable points may be visible `UnverifiedNewer`; selected ACP route advertises no close or delete | connection and process cleanup only; provider state is preserved |
| `gemini-cli.headless` | `unsupported` | `no` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | maintained `0.51.0..=0.61.0` excluding unpublished `0.56.1` and `0.59.1`; delete exit and provider prose cannot confirm removal, while `--list-sessions` may invoke summary inference and mutate history | durable runs preserve the transcript; the opt-in owned cleanup profile issues one joined delete attempt and reports removal unconfirmed without listing |
| `kimi-code.acp` | `unsupported` | `no` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | exact qualified `0.28.1` plus `0.29.0..=0.38.0` under `QualifiedOnly`; exact `0.39.0` and `0.39.1` are incompatible because the agent-core-v2 ACP terminal runner replaces fail-closed errors with an uncontained local host-process spawn under the `terminal: false` capabilities this route advertises, and Research 325 proved that surface through `0.43.0` and Research 403 reproduced both terminal-disabled and non-Bash local-spawn branches through official stable `2.1.1`; every point above `0.38.0` fails closed, including published `0.40.0..=0.43.1` and `2.0.0..=2.1.1`; the `2.0.0` reset adds an unmapped available-command filter without changing the stop; selected ACP route supports separate catalogue/import; initialize may advertise close/delete, which stay unmapped | catalogue/import joins its process and releases leases; interactive connection cleanup preserves provider state |
| `kimi-code.headless` | `unsupported` | `no` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | exact qualified `0.29.0..=0.32.0` under v1; `0.33.0..=0.43.1` and `2.0.0..=2.1.1` qualify under v2 with `system.version` preamble; `0.43.2`, `1.x`, and `2.0.3` remain outside the segments and exact `2.1.0` is excluded for its effective filesystem-authority change; later stable points may be visible `UnverifiedNewer`; each run may retain provider-owned session state without exposing its identity | process and task cleanup only; provider state is preserved |
| `kimi-code.local-server` | `supported` | `yes` | `supported` | `supported` | `unsupported` | `unsupported` | exact qualified `0.28.1` plus `0.29.0..=0.39.1`, `0.40.0..=0.43.1`, and `2.0.0..=2.1.1` under `AllowUnverified`; profile and disabled-tool controls require `0.29.0`; `0.31.0` has a distinct subagent-status revision, `0.31.1` a refresh-stable revision, `0.32.0..=0.34.0` optional-meta-flags, and `0.35.0..=0.39.1`, `0.40.0..=0.43.1`, and `2.0.0..=2.1.1` heartbeat-ping; from `0.40.0` Bash `cwd` is not checked against the workspace; unpublished `0.39.2`, `0.40.2`, `0.41.1`, `0.42.1`, `0.43.2`, `1.x`, and `2.0.3` stay incompatible; later stables may be visible unverified newer | joins WebSocket and task work, answers application ping with pong, releases the server-bearer lease, preserves provider state, and stops only an owned foreground child |
| `muse-code.headless` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | exact opaque `0.2.1-R1215.1`; every run disables the session log and admits no reusable provider-session identity | process and task cleanup only; local Meta account/config state is preserved |
| `command-code.headless` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | 33 exact published points from `1.65.0` through `1.79.1` (Research 402); behavior v1 through `1.72.4`, model-selection v2 from `1.73.0`; structured runs use `--no-session`; interactive turns privately retain only an exact session id with no public load/resume binding | process and task cleanup only; local Command Code account/config state and project transcripts are preserved |
| `cline.acp` | `unsupported` | `no` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | maintained `3.0.55..=3.0.74` except unpublished `3.0.59`; Swallowtail exposes no close, load, or delete operation; upstream `session/load` is not mapped | connection, process, and task cleanup only; provider-owned session state is preserved |
| `cline.headless` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | published `3.0.55`–`3.0.70` excluding `3.0.59`; one print run and no reusable provider-session identity | process and task cleanup only; local Cline account/config state is preserved |
| `goose.acp` | `unsupported` | `no` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | exact points `1.50.1`, `1.51.0`, `1.52.0`, `1.53.0`, `1.54.0`, `1.55.0`, `1.56.0`, `1.57.0`, `1.58.0`, `1.58.1`, and `1.59.0`; interstitial `1.57.1` and `1.58.2` remain incompatible, and later stable points remain unverified; selected ACP route advertises no close, load, or delete | connection, process, and task cleanup only; provider-owned session state is preserved |
| `kiro.acp` | `unsupported` | `no` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | exact `2.21.4`; selected ACP route advertises no close, load, or delete | connection, process, and task cleanup only; provider-owned session state is preserved |
| `deepagents.acp` | `unsupported` | `no` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | maintained package window `0.1.30..=0.1.34`; selected ACP route advertises no close, load, or delete; in-process sessions are not durable across restart | connection, process, and task cleanup only |
| `copilot-cli.acp` | `unsupported` | `no` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | exact `1.0.80`; selected ACP route advertises no close, load, or delete | connection, process, and task cleanup only; provider-owned session state is preserved |
| `opencode.acp` | `unsupported` | `no` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | deprecated `1.18.18..=1.18.30`; maintained `1.18.31..=1.18.35` and `1.19.0..=1.19.4`; unpublished `1.18.36` is incompatible; `1.19.5` and `1.19.6` remain `UnverifiedNewer` pending native ACP recovery enforcement and evidence ([Research 500](../research/500-opencode-acp-native-recovery-producer.md)); cleanup sends `session/close` then joins; no public load, resume, or delete | connection, process, and task cleanup only; provider-owned session state is preserved |
| `mistral-vibe.headless` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | maintained `2.25.4..=2.26.0`, excluding unpublished `2.25.6` and `2.25.9`; one print run and no reusable provider-session identity | process and task cleanup only; local Vibe config state is preserved |
| `qoder.headless` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | maintained `1.1.54..=1.1.65` (Research 389); one print run with an adapter-owned eight-turn ceiling and no reusable provider-session identity | process and task cleanup only; local Qoder config state is preserved |
| `deepseek-harness.jsonrpc` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | exact `0.1.0rc6`; one operation-owned process and no provider session identity | process and task cleanup only; host Cordis configuration is preserved |
| `zcode.app-server` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | exact `0.16.3`; one operation-owned process and no provider session identity | process and task cleanup only; host settings remain host-owned |
| `deepseek-harness.local-server` | `supported` | `yes` | `supported` | `unsupported` | `unsupported` | `unsupported` | exact selected RC points through `0.1.1-rc.2`; `0.1.2-rc.1` onward remains unqualified pending browser-auth adaptation (Research 411); provider sessions remain provider-owned; control-free history, native fork, and archive are qualified without public load/resume or import | joins HTTP/WebSocket and task work, then stops and joins the owned `dsh web` child; passes `--no-open` from `0.1.0-rc.8`; host Cordis configuration and provider state remain host-owned |
| `oh-my-pi.rpc` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | qualified `17.2.9..=17.4.2` (retained, deprecated) and `18.0.0..=18.13.2` (maintained) with exclusions `18.0.2`, `18.1.7`, `18.4.7`, and `18.6.2`, plus incompatible `17.4.3`/`17.4.4`; synthetic later stable `18.13.3` remains visible `UnverifiedNewer` (Research 461) | operation process and materialized attachment cleanup only; local OMP auth/config state is preserved |
| `pi.rpc` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | `pi.package` baseline `0.80.10`; prior segments retained (including Deprecated `1.1.0`–`1.4.0` and `1.5.0..=1.5.2` on the `1.1.0` aborted-settlement revision), plus Maintained `1.6.0..=1.6.1`, `1.7.0`, and `1.8.0` on `pi.rpc.strict-lf-v1.6.0-aborted-tool-pairs` with session-scoped `cache_warm` notice handling (Research 496); exact gaps and later `UnverifiedNewer` points are listed in the [prepared integration guide](pi-rpc-prepared-integration.md); current RPC operation has no management binding | attachment and process cleanup only |
| `pi.sdk-sidecar` | `supported` | `yes` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | exact published package points `0.84.2`, `0.84.3`, `0.84.4`, `0.85.0`, `0.85.1`, `0.86.0`, `0.86.1`, `0.87.0`, `0.87.1`, `0.99.0`, `0.99.1`, `0.99.2`, `1.0.0`, `1.0.1`, `1.0.2`, `1.0.3`, `1.0.4`, and `1.1.0`; unpublished gaps stay excluded; maintained Node `22.23.2..=22.23.3` segment (Research 396), and exact v1 wire and source-tag points (Research 400), plus opt-in v2 with SDK `1.1.0` (Research 495); load attaches with the expected-cwd gate and bounded typed replay before readiness, resume attaches without replay; no archive, restore, or delete surface | durable SDK session state in the application-provisioned session directory is preserved; close command, process join, and leased resource and credential release only |
| `qwen.headless` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | deprecated `0.19.11..=0.20.1` and `0.21.0..=0.21.14`; exact maintained `0.21.15` plus same-revision maintained `0.22.0..=0.27.2` excluding unpublished `0.22.4`, `0.23.5`, and `0.25.4`; unpublished `0.21.16` incompatible; current structured-run operation has no provider session | resolve and release the read-only working-resource lease around each run/turn child; reject the reserved SSH workspace path before process start |
| `opencode.http` | `supported` | `yes` | `unsupported` | `unsupported` | `supported` | `ProviderDataDeleted` | `1.14.48` through `1.19.5` across exact published segments, including `1.18.11..=1.18.35` and `1.19.0..=1.19.4`, plus exact `1.19.5`; unpublished `1.18.36` is incompatible; later stable points may be visible `UnverifiedNewer`, with exact `1.19.6` barred from prompt-capable operations | structured runs delete their operation-private session; interactive attachment cleanup preserves the external server |
| `anthropic.messages` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | exact `anthropic-2023-06-01` facade; one-attempt inference has no provider session | request and stream cleanup only |
| `kimi-platform.chat` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | exact `kimi-platform-chat-2026-07-21` facade; one-attempt inference has no provider session | request and stream cleanup only |
| `deepseek.continuation` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | exact opaque `deepseek.openai-chat-facade` revision; continuation is consumer-owned | request and stream cleanup only |
| `alibaba.conversations` | `supported` | `yes` | `unsupported` | `unsupported` | `supported` | `ProviderDataDeleted` | exact `openai-conversations-responses` facade; only the separate retained profile issues a management binding and load authority | operation-owned close deletes its conversation; retained close preserves it, while separately authorized management deletes items before conversation |
| `openai.background` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | exact opaque `openai.responses-background-facade` revision; retained run is not a reusable thread | ordinary runs use bounded retrieval and native cancellation, then terminal response deletion; detachment-qualified runs with omitted service tier preserve the exact checkpointed response for read-only run reconciliation, while selected-tier checkpoints reject reconciliation |
| `anthropic.managed-agent` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | exact opaque `anthropic.managed-agents-facade` revision; session and environment are operation-owned | ordinary close deletes its created session, then environment; the opt-in recoverable profile emits separate exact-run observation and inactive-resource cleanup authority, never user-directed session management |
| `grok-build.catalogue` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | `QualifiedOnly` window `1.0.30..=1.0.92` with a deprecated `1.0.30..=1.0.45` segment and a maintained `1.0.46..=1.0.92` segment; every older or newer point fails closed; Research 443 decodes the interpolated default-not-in-list header and Research 491 extends the same revision; catalogue has no provider session | process and time cleanup only |
| `grok-build.acp` | `unsupported` | `no` | `unsupported` | `unsupported` | `unsupported` | `unsupported` | deprecated `0.2.114..=0.2.117` plus maintained `1.0.4..=1.0.46` (Research 385; Research 444 identity stop leaves `1.0.47` through `1.0.70` unverified-newer); mid-gap `0.2.118..=0.2.121` incompatible; stripped artifacts and no deterministic load transcript cannot prove complete client-visible replay, so no continuation-recovery, lifecycle, or management mapping is qualified | attachment, process, credential, and working-resource cleanup only; provider-owned session state is preserved |
| `xai.responses-websocket` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | exact opaque `xai.responses-websocket-facade` revision; continuation is connection-local | connection and response cleanup only |
| `openai.realtime` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | exact opaque `openai.realtime-facade` revision; media session is connection-scoped | response and connection cleanup only |
| `gemini.live` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | exact opaque `gemini.live-facade` revision; media session is connection-scoped | provider rollover and connection cleanup only |
| `bedrock.runtime` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | semantic SDK points `1.136.0` and `1.139.0..=1.153.0` under `AllowUnverified`, excluding `1.137.0`, `1.138.0`, and yanked `1.144.0`; exact Runtime service revision; inference attempt has no provider session | request and EventStream cleanup only |
| `bedrock.catalogue` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | semantic SDK points `1.148.0`, `1.150.0..=1.155.0`, and `1.157.0..=1.166.0` under `AllowUnverified`, excluding unqualified `1.149.0` and yanked `1.156.0`; exact control-plane service revision; catalogue has no provider session | request cleanup only |
| `ollama.attached` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | accepted `ollama.runtime` segments; attached inference has no provider session; `0.40.0` through `0.40.2` chat may disclose provider-owned local compatibility migration without changing selected tag/digest identity; `0.40.3` through `0.40.11` leave that call commented out | request cleanup only; for qualified points the external runtime is preserved; provider-owned migration is a disclosed inference side effect, not Swallowtail store ownership |
| `llama-cpp.attached` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | exact opaque `b9910-f5525f7e7` and `b11429-d81235049` members; published stable `v0.2.0` through `v0.5.0` remain unqualified gaps; attached inference has no provider session | request cleanup only; the external server is preserved |
| `llama-cpp.owned` | `not-applicable` | `no` | `not-applicable` | `not-applicable` | `not-applicable` | `not-applicable` | exact opaque b10069/178a6c449 revision; serving lifecycle is not session management | stops and joins the owned server; model and provider state are not managed |
<!-- provider-session-lifecycle-matrix:end -->

## Kimi Code Route Selection

Kimi Code has three independent harness routes:

| Choice | Use it for | Transport and topology | Management |
| --- | --- | --- | --- |
| `kimi-code.acp` | the smallest installed-harness path, including resource-scoped discovery/import, provider load replay, and resume | ACP v1 over an attached or owned stdio process | imported binding only; no archive, restore, or delete |
| `kimi-code.headless` | one bounded prompt with the smallest consumer-facing operation shape | stream-JSON over one owned stdio process | durable provider state is explicit; no reusable session or management binding |
| `kimi-code.local-server` | one retained structured prompt or a reusable Web-style session with explicit approvals and questions | REST plus WebSocket v2 against an attached loopback server or a Swallowtail-owned foreground child | archive and restore after interactive handle close; no delete |

The installed `prepare_kimi_code` facade requires explicit `Acp` or `Headless`
selection; it never infers one from the requested operation. Local-server
topology and access are different enough to retain their own facade. No route
is an authority fallback for another. Local-server preparation
requires a host-approved loopback endpoint and opaque bearer lease. That bearer
authenticates the local server; it is not a Kimi account credential, Platform
API key, or transferable membership token. Kimi retains its own account and
configuration authority.

Owned topology starts `kimi web --no-open` directly and joins that child. It
does not require a container and does not claim a sandbox. Attached topology
preserves the external server. Permission mode and any provider or host
isolation remain explicit.

An ACP session can receive local-server archive/restore authority only through
the typed binding-import operation. Source authority, execution host,
executable version, state root, endpoint target, access profile, and observed
session must agree. A raw session id is insufficient.

Close the interactive handle before archive or restore. Handle close preserves
provider state; archive and restore are separate consumer-directed effects.
Kimi exposes no qualified hard-delete operation on either route.

Codex archive guarantees only `TargetOnly`. Its qualified delete segment
reports `ProviderHardDeleted` with `ProviderDefinedDescendants`. Claude Agent
and OpenCode report `ProviderDataDeleted` with
`ProviderDefinedDescendants`; neither claims secure erasure. Version-qualified
action absence still prepares the route for its older supported operations,
but it does not advertise the absent management action.

## Version Posture

Ordered installed-harness and native-runtime claims distinguish:

- maintained points inside the guaranteed range
- deprecated points still covered by an explicit behavior segment
- known exclusions and prereleases, which do not prepare
- exact later stable observations admitted as `UnverifiedNewer`

`UnverifiedNewer` means execution is allowed with the latest qualified behavior
when the claim permits it. It is mileage-may-vary, does not extend the
guaranteed range, and remains visible in prepared evidence. Swallowtail does
not hard-deny a later stable release solely for exceeding the maintained upper
milestone.

Opaque hosted facades, SDK packages, service revisions, and exact llama.cpp
runtime revisions are qualified only at named points. They do not infer an
ordered range or an unverified-newer attempt.

### Exact-Only Claims (Bedrock services, llama-cpp)

The Bedrock Runtime and catalogue service APIs, and llama-cpp attached and
owned axes use exact opaque compatibility claims. They do not infer ordered
ranges or unverified-newer points, per Contract 029. The Bedrock catalogue
SDK now has an evidence-backed semantic claim after its approved reopening in
[Research 386](../research/386-bedrock-catalogue-sdk-1-161-0-identity.md).
The Bedrock Runtime SDK axis has a separate semantic claim backed by
[Research 381](../research/381-bedrock-runtime-sdk-1-148-0-identity.md) and
[Research 476](../research/476-bedrock-runtime-sdk-1-153-0-and-catalogue-1-166-0-identity.md); it
preserves `1.136.0`, adds `1.139.0..=1.153.0`, and permits later stable points
as unverified.

- bedrock Runtime service, catalogue service, and llama-cpp attached/owned
  prepare and classify against their exact opaque revisions
- the catalogue SDK preserves exact `1.148.0`, qualifies
  `1.150.0..=1.155.0` and `1.157.0..=1.166.0`, and keeps `1.149.0` and
  yanked `1.156.0` incompatible
- both Bedrock SDK axes resolve the corrected Smithy graph that drops
  `pin-utils` from the workspace lock; the resolved closure and removal
  proof are frozen in Research 476
- the route and feature matrices keep the catalogue SDK, catalogue service,
  Runtime SDK, and Runtime service axes distinct
- ordered compatibility for another exact-only axis still requires a
  separate evidence-backed qualification

The active [installed-harness maintenance inventory](../research/074-installed-harness-and-protocol-maintenance-inventory.md)
records evidence cutoffs, corpus and live-probe posture, shared ACP axes, and
the next bounded currentness source set. It does not extend any compatibility
claim by itself.

## Examples

All examples compile from their adapter crate's public API under
`effigy check:examples`.

- Installed harnesses:
  [Codex](../../crates/swallowtail-adapter-codex/examples/prepared_discovery.rs),
  [Claude Agent](../../crates/swallowtail-adapter-claude-agent/examples/prepared_claude_agent_acp.rs),
  [Claude Code headless](../../crates/swallowtail-adapter-claude-agent/examples/prepared_claude_code_headless.rs),
  [Claude Code response only](../../crates/swallowtail-adapter-claude-agent/examples/prepared_claude_code_response_only.rs),
  [Gemini CLI ACP](../../crates/swallowtail-adapter-gemini/examples/prepared_gemini_acp.rs),
  [Gemini CLI headless](../../crates/swallowtail-adapter-gemini/examples/prepared_gemini_headless.rs),
  [Kimi Code ACP](../../crates/swallowtail-adapter-kimi/examples/prepared_acp.rs),
  [Kimi Code headless](../../crates/swallowtail-adapter-kimi/examples/prepared_headless.rs),
  [Muse Code](../../crates/swallowtail-adapter-muse/examples/prepared_muse_headless.rs),
  [Command Code](../../crates/swallowtail-adapter-command-code/examples/prepared_command_code_headless.rs),
  [Pi](../../crates/swallowtail-adapter-pi/examples/prepared_pi_rpc.rs),
  [Qwen](../../crates/swallowtail-adapter-qwen/examples/prepared_qwen_headless.rs), and
  [ZCode](../../crates/swallowtail-adapter-zcode/examples/prepared_zcode_app_server.rs),
  [Cline ACP](../../crates/swallowtail-adapter-cline/examples/prepared_cline_acp.rs),
  [Cline headless](../../crates/swallowtail-adapter-cline/examples/prepared_cline_headless.rs),
  [Goose ACP](../../crates/swallowtail-adapter-goose/examples/prepared_goose_acp.rs),
  [Kiro ACP](../../crates/swallowtail-adapter-kiro/examples/prepared_kiro_acp.rs),
  [Deep Agents ACP](../../crates/swallowtail-adapter-deepagents/examples/prepared_deepagents_acp.rs),
  [Copilot CLI ACP](../../crates/swallowtail-adapter-copilot-cli/examples/prepared_copilot_cli_acp.rs),
  [OpenCode ACP](../../crates/swallowtail-adapter-opencode/examples/prepared_opencode_acp.rs),
  and [Mistral Vibe headless](../../crates/swallowtail-adapter-mistral-vibe/examples/prepared_mistral_vibe_headless.rs)
- Attached harnesses:
  [OpenCode](../../crates/swallowtail-adapter-opencode/examples/prepared_opencode_attached.rs),
  [Kimi local server](../../crates/swallowtail-adapter-kimi/examples/prepared_local_server_attached.rs),
  [Kimi retained structured run](../../crates/swallowtail-adapter-kimi/examples/prepared_local_server_structured.rs),
  [Kimi interactive session](../../crates/swallowtail-adapter-kimi/examples/prepared_local_server_interactive.rs),
  [Kimi owned lifecycle](../../crates/swallowtail-adapter-kimi/examples/prepared_local_server_owned_lifecycle.rs),
  and [Kimi ACP binding import](../../crates/swallowtail-adapter-kimi/examples/prepared_local_server_imported_management.rs)
- Hosted and provider-owned state:
  [Anthropic direct](../../crates/swallowtail-adapter-anthropic/examples/prepared_direct.rs),
  [Kimi Platform](../../crates/swallowtail-adapter-kimi-platform/examples/prepared_kimi_platform_direct.rs),
  [DeepSeek](../../crates/swallowtail-adapter-deepseek/examples/prepared_direct_continuation.rs),
  [Alibaba](../../crates/swallowtail-adapter-alibaba-model-studio/examples/prepared_provider_conversation.rs),
  [OpenAI background](../../crates/swallowtail-adapter-openai/examples/prepared_background_response.rs), and
  [Anthropic managed](../../crates/swallowtail-adapter-anthropic/examples/prepared_managed_agent.rs)
- Realtime:
  [xAI](../../crates/swallowtail-adapter-xai/examples/prepared_responses_websocket.rs),
  [OpenAI](../../crates/swallowtail-adapter-openai/examples/prepared_realtime_session.rs), and
  [Gemini Live](../../crates/swallowtail-adapter-gemini/examples/prepared_live_session.rs)
- Embedded SDK:
  [combined Bedrock facade](../../crates/swallowtail-adapter-bedrock/examples/prepared_bedrock.rs),
  [Bedrock Runtime](../../crates/swallowtail-adapter-bedrock/examples/prepared_runtime.rs), and
  [Bedrock catalogue](../../crates/swallowtail-adapter-bedrock/examples/prepared_catalogue.rs)
- Local runtimes:
  [Ollama](../../crates/swallowtail-adapter-ollama/examples/prepared_attached.rs),
  [llama.cpp attached](../../crates/swallowtail-adapter-llama-cpp/examples/prepared_llama_cpp_attached.rs), and
  [llama.cpp owned](../../crates/swallowtail-adapter-llama-cpp/examples/prepared_llama_cpp_owned.rs)

## Consumer-Owned Inputs

The prepared path still requires the consumer to select or authorize every
material choice relevant to the route:

- adapter route, configured-instance identity and revision
- execution host and host-approved target
- access profile, credential reference where required, and access evidence
- model and route where the operation uses one
- prompt or media, output bound, tools, schema, attachments, working resource,
  network, search, retention, and deadline where supported

Consumers retain prompts, authorization policy, workflows, retry policy,
persistence, memory, routing preferences, and UI.

## Non-Goals

There is no umbrella provider facade, universal prompt method, automatic
provider or model router, ambient credential discovery, implicit sign-in,
installation or update flow, endpoint fallback, billing fallback, mandatory
sandbox, or conversion between harness access and public API access.

Preparation failure is failure for the selected row. It does not authorize
another route.
