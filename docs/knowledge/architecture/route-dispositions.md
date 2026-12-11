# Route Dispositions

Status: active
Owner: Tom
Updated: 2026-12-08

## Purpose

Retained-surface register for the v0.8 reframe ([vision](../vision.md#integration-ecosystem)).
One row per production route in `release-baselines/production-routes-0.7.1.txt`.
Each route change carries API, matrix, docs and behaviour proof.
Removals land under `lane:reframe-0-8`.
Cut routes stay recoverable from tag `v0.7.1`.

Consumers: [consumer runtime evidence](consumer-runtime-evidence.md#current-consumers).
Currentness by tier: [Contract 029](../contracts/029-interface-version-qualification-and-compatibility.md#currentness-by-tier--2026-12-07).

## Tiers

- **1** — specialised route; exact-version qualification and No Terminal Stop.
- **ACP** — descriptor on the one generic ACP adapter; claims bounded by qualified evidence and by ACP initialize and session
  negotiation.
- **Chat** — the one generic OpenAI-compatible route: attached,
  caller-selected Chat Completions against an approved endpoint.
- **Cut** — retired; no new adaptation tasks.

"What's lost" records the qualified surface carried by each route before the
reframe. The [provider route matrix](../../guides/provider-route-matrix.md)
tracks current source. Status
"pending Mn proof" means the move is unproven until that reframe milestone
lands: M1 generic ACP pilot or M2 thin ACP migration.

Tom confirmed every row on 2026-12-07, including cutting
`deepseek.continuation` and `llama-cpp.owned` and moving
`alibaba.conversations` to Chat.

Tom ruled on 2026-12-07 that the OpenCode 2 `opencode.http` route ships
without structured runs. OpenCode 2.4.5 and 2.4.6 expose no inline JSON
Schema input, so the harness-validated, zero-retry structured run remains a
[provider limitation](../../research/508-opencode-http-2-4-6-qualification.md#structured-run-provider-limitation).
It returns once an official release ships that input.

Tom ruled on 2026-12-11 that `claude-agent.acp` stays, and that current
`claude-agent-acp` releases qualify on the generic descriptor with a minimal
surface. Swallowtail stops offering MCP and every other capability that
reached the Research 493 risk branches, so those branches are unreachable;
it adds no per-provider launch policy. The route isn't cut.

Research 511 showed the minimal surface can't qualify past `0.100.0`: from
`0.113.0`, Remote Control can start at session open and a text prompt can
reach the plugin subprocess path, both outside ACP negotiation. On 2026-12-11
Tom ruled to cut `claude-agent.acp` in the next minor. `claude-agent.sdk`
remains the Claude route.

## Chat Route Identity

`openai-compatible.chat` is the single production route ID. Consumers bind
an explicit endpoint descriptor and model to their configured instance.
One matrix row represents the common contract. The descriptor determines
the base URL, credential audience, listing posture and wire quirks.
The old IDs are retired because they named different behaviors.
[Prepared Chat Completions](../../guides/openai-compatible-prepared-integration.md)
covers selection and per-endpoint qualification.

All four former Chat routes retire their version claims and route-specific
projections. Ollama, llama.cpp attached and Kimi Platform also retire their
addable-route handoff. Recover the old interfaces and frozen evidence from
[v0.7.1](https://github.com/inflatable-cookie/swallowtail/tree/v0.7.1).

## Shared Runtime Users

| Surface | Retained user |
| --- | --- |
| Session bindings, replay, provider-session history and reconciliation | Codex app-server and OpenCode HTTP use the provider's exact session and turn evidence. Pi SDK and Claude Agent SDK use ordinary continuation under their qualified policies. |
| Working-state restoration | Codex app-server and OpenCode HTTP reconcile after restart. Generic ACP opens a fresh session with explicit context loss. |
| Detachment and managed recovery | OpenCode HTTP detaches active turns where qualified and reports bounded gateway recovery with separate request-budget evidence. |
| Local process, credential and working-resource services | Codex, Claude Agent SDK, Pi and generic ACP use the host boundary to launch and join their operation work. OpenCode uses it for the managed server lifecycle. |
| Callbacks, registered-tool lease and stdio courier, and provider-free fixtures | Bovine Desktop exercises the Claude Agent SDK path. Longhorn exercises admission, correlated tool calls and cancellation. Soundcheck uses the Codex prepared paths. |
| `RuntimeEventKind::DirectToolCallAvailable` and its opaque ID | Soundcheck and Bovine Desktop handle this event in exhaustive progress matches. |
| Model catalogue metadata and HTTP event decoding | OpenCode projects provider display and tool support. Compatible Chat reports the display name, and OpenCode HTTP decodes bounded SSE with the shared transport. |

## Register

| Route | Tier | Consumer | Reason | What's lost | Status |
| --- | --- | --- | --- | --- | --- |
| `codex.app-server` | 1 | Bovine, Soundcheck | consumer route | nothing | retained |
| `codex.exec` | 1 | Soundcheck | consumer route | nothing | retained |
| `claude-agent.sdk` | 1 | Bovine | consumer route; registered tools and Longhorn MCP carrier | nothing | retained |
| `pi.sdk-sidecar` | 1 | none | core route choice; only Pi route with qualified load/resume | nothing | retained |
| `opencode.http` | 1 | none | core route choice | Exact `2.4.5` and `2.4.6` on `opencode.server`. Structured runs are a [provider limitation](../../research/508-opencode-http-2-4-6-qualification.md#structured-run-provider-limitation). Owned interactive sessions require `ManagedAllowed` and a pre-send gateway budget ([Contract 042](../contracts/042-harness-managed-recovery-and-active-turn-reattachment.md#opencode-http)). | Owned Darwin arm64 prompting, plus attached non-prompting roles. [Shipped proof](../../research/508-opencode-http-2-4-6-qualification.md). |
| `goose.acp` | ACP | none | thin ACP harness | none | generic ACP (M1) |
| `kiro.acp` | ACP | none | thin ACP harness | none | generic ACP (M1), with the [Kiro ACP owner-state boundary](../../guides/generic-acp-prepared-integration.md#kiro-acp-owner-only-state) |
| `cline.acp` | ACP | none | thin ACP harness | post-open active-session consumer-route projection rows (wire-acknowledged plan state and model observation; `producer_gap`, `lane:reframe-0-8`); upstream `session/load` (`producer_gap`, `lane:reframe-0-8`, Q-006) | generic ACP (M2) |
| `deepagents.acp` | ACP | none | thin ACP harness | nothing route-specific beyond one bounded session | generic ACP (M2) |
| `copilot-cli.acp` | ACP | none | thin ACP harness | route-specific reasoning-selection and built-in tool allowlist refusal evidence; specialised Copilot live-proof authorizations from Contract 023 (`v0.7.1`) retired with `swallowtail-adapter-copilot-cli` | generic ACP (M2) |
| `cursor-agent.acp` | ACP | none | thin ACP harness | durable-session attachment recovery beyond negotiation; host text-read callback | generic ACP (M2) |
| `grok-build.acp` | ACP | none | thin ACP harness | operation-private structured run; consumer-mediated one-shot permissions; durable-session attachment recovery; host text-read callback | generic ACP (M2) |
| `kimi-code.acp` | ACP | none | thin ACP harness | resource-scoped session catalogue/import; load/resume; plan mode and reasoning selection; host text-write callback; owned-process mediation ruling (claim held at `0.38.0` under `QualifiedOnly` with `0.39.0`/`0.39.1` excluded and `terminal: false`) | generic ACP (M2) |
| `gemini-cli.acp` | ACP | none | thin ACP harness | host text read/write callbacks (`lane:reframe-0-8`); exact `0.61.0` MCP live honouring (`lane:registered-tool-remaining-acp`; generic ACP cancels permission requests instead of selecting `proceed_once`) | generic ACP (M2) |
| `opencode.acp` | ACP | none | OpenCode 2 native ACP | 1.x `acp --pure` path, stdio MCP entry, and `1.18.18` HTTP MCP honouring retired; replaced with OpenCode 2 native `opencode acp` descriptor; `2.4.5` fails closed under Contract 042 because shipped `opencode acp` retries internally (`opencode/retry`, 2 HTTP requests before notification) with no pre-launch suppression switch and no `ManagedAllowed` ruling; `lane:reframe-0-8` owns the Contract 029 adaptation to qualify bounded recovery or upstream suppression; unexposed v2 session list/load/resume/fork/close/delete and model/effort/mode selection recorded as `producer_gap` (`lane:reframe-0-8`) in the feature matrix | generic ACP (M2) |
| `claude-agent.acp` | ACP | none | thin ACP bridge | specialised route retired; preserves unguarded `0.53.0..=0.100.0` (excl. `0.58.0`); [Research 511](../../research/511-claude-agent-acp-0-117-0-minimal-surface.md) finds startup and prompt paths still reachable through `0.117.0` with consumer MCP omitted; `lane:reframe-0-8` owns adaptation under Contract 029; `claude-agent.sdk` serves current Claude; dropped checked guarded launches, custom callbacks and replay, structured runs, plan-mode and reasoning selection, provider-data deletion, and live HTTP MCP honouring (Q-001 retired) | generic ACP (M2) |
| `ollama.attached` | Chat | none | OpenAI-compatible facade | native inventory and digest/runner identity; NDJSON; residency and migration observation; `options.num_ctx`; native JSON Schema; reasoning controls; bounded transcript replay | `Ollama` descriptor |
| `llama-cpp.attached` | Chat | none | OpenAI-compatible facade | build, commit, template and readiness checks; catalogue metadata; typed activity | `LlamaCpp` descriptor |
| `kimi-platform.chat` | Chat | none | OpenAI-compatible facade | K3-specific reasoning selection and summaries; usage extensions; catalogue metadata; typed provider diagnostics | `KimiPlatform` descriptor |
| `alibaba.conversations` | Chat | none | OpenAI-compatible facade | Conversations and Responses; interactive sessions, load, newest-first history, retained or delete-on-close ownership, explicit deletion and cleanup; deployable-model catalogue; typed activity | `AlibabaModelStudio` descriptor |
| `llama-cpp.owned` | Cut | none | owned serving dropped | owned process startup, readiness, endpoint reservation and joined shutdown; exact b10069 runtime; `--ctx-size` and `--reasoning off` | removed |
| `deepseek.continuation` | Cut | none | endpoint reachable through Chat | exact reasoning `low/high/max` and disabled thinking; direct continuation | removed |
| `openai.background` | Cut | none | no consumer | background Responses; native JSON Schema; service tier; detachment and reconciliation | removed |
| `openai.realtime` | Cut | none | no consumer | realtime media session | removed |
| `xai.responses-websocket` | Cut | none | no consumer | Responses WebSocket run and connection-scoped session | removed |
| `gemini.live` | Cut | none | no consumer | realtime media session; reasoning, token and compression controls | removed |
| `anthropic.messages` | Cut | none | no consumer | catalogue; web search; consumer-tool continuation; effort and adaptive thinking | removed |
| `anthropic.managed-agent` | Cut | none | no consumer | provider-hosted harness runs; reconciliation; recovered-resource cleanup | removed |
| `bedrock.runtime` | Cut | none | no consumer | Rust SDK EventStream structured run | removed |
| `bedrock.catalogue` | Cut | none | no consumer | Rust SDK model catalogue | removed |
| `claude-code.headless` | Cut | none | superseded by `claude-agent.sdk` | read-only plan-mode run; agentic-turn bound | removed |
| `claude-code.response-only` | Cut | none | superseded by `claude-agent.sdk` | tool-free bounded text response | removed |
| `pi.rpc` | Cut | none | superseded by `pi.sdk-sidecar` | RPC catalogue, run and session | removed |
| `oh-my-pi.rpc` | Cut | none | not tier 1 | RPC v2 catalogue, run, session; typed questions; model and reasoning selection | removed; `oh-my-pi.acp` generic ACP (M2) |
| `cursor-agent.catalogue` | Cut | none | not tier 1 | authenticated model catalogue | removed |
| `cursor-agent.headless` | Cut | none | not tier 1 | typed bracket model parameters; qualified high effort | removed |
| `cline.headless` | Cut | none | not tier 1 | canonical `--plan` run | removed |
| `gemini-cli.headless` | Cut | none | not tier 1 | one-prompt run with usage | removed |
| `kimi-code.headless` | Cut | none | not tier 1 | one-prompt run | removed |
| `kimi-code.local-server` | Cut | none | not tier 1 | REST/WebSocket session; turn reconciliation; replay-free resume; detachment; archive/restore | removed |
| `grok-build.catalogue` | Cut | none | not tier 1 | non-inference model catalogue | removed |
| `qwen.headless` | Cut | none | not tier 1 | catalogue; turn-scoped continuation; `--approval-mode plan` | removed; ACP descriptor only if Qwen ACP is proven |
| `mistral-vibe.headless` | Cut | none | not tier 1 | bounded max-turns run | removed; ACP descriptor only if Vibe ACP is proven |
| `command-code.headless` | Cut | none | not tier 1 | read-only run and Contract 043 turns | removed |
| `muse-code.headless` | Cut | none | not tier 1 | exact-model read-only run | removed |
| `qoder.headless` | Cut | none | not tier 1 | fixed max-turns run | removed |
| `zcode.app-server` | Cut | none | not tier 1 | explicit-model run over `zcode.cjs` | removed |
| `deepseek-harness.jsonrpc` | Cut | none | not tier 1 | JSON-RPC structured run | removed |
| `deepseek-harness.local-server` | Cut | none | not tier 1 | session catalogue/search; history; native fork, cancel, archive | removed |
| `antigravity.catalogue` | Cut | none | operator direction | model catalogue | removed (separate PR) |
| `antigravity.headless` | Cut | none | operator direction | structured run; turn-scoped continuation | removed (separate PR) |
