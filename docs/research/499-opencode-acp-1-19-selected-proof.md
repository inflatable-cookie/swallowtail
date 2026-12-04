# 499 OpenCode ACP 1.19 selected-path proof

Observed 2026-12-04 for `opencode.acp` on `opencode.executable`. The
official npm and GitHub stable 1.x histories end at `1.19.6`. The
published hops above the qualified ceiling `1.19.4` are `1.19.5` and
`1.19.6`.

## Artifact and boundary

[Research 489](489-opencode-acp-1-19-6-identity.md) owns the ACP source
comparison. [Research 464](464-opencode-http-acp-1-19-5-identity.md) and
[Research 486](486-opencode-http-1-19-6-identity.md) bind the tag sources and
native artifacts. This run verified the three Darwin arm64 npm tarballs
and executables against the frozen npm/GitHub SHA-256 ledger. The three tag
archives also matched. Every wire probe used the verified `acp --pure`
executable with a fresh scratch environment and working directory.

The [probe recipe and reduced observations](../../crates/swallowtail-adapter-opencode/tests/fixtures/opencode-acp-1.19-proof/README.md)
record the sandbox canaries, owned services, model requests, and ACP outcomes.
The wire client sent one text prompt per session, then sent `session/close`,
closed stdin, joined the process group, and verified that the private
backing port was free. Automatic title generation was disabled to isolate
model steps caused by the selected prompt. The cache reuse case launched a
fresh process against the same isolated login and cache state.

## GitLab

| Selected evidence | 1.19.4 | 1.19.5 and 1.19.6 |
| --- | --- | --- |
| Workflow catalogue IDs after `gitlab/` | `duo-workflow-claude-haiku-5-5`, `duo-workflow-gemini-4-argon-vertex` | `duo-workflow-haiku-5-5`, `duo-workflow-gemini-4-argon` |
| Default model chosen from the host config | ACP advertised the configured fallback workflow ID or Haiku 4.5 chat | ACP advertised the configured static workflow ID or Haiku 5.5 chat |
| Workflow transport | Same-instance discovery, token grant, creation and WebSocket; the wire omitted the detected namespace | Same audience and workflow model reference; the WebSocket carried the detected numeric namespace |
| Agentic access and refresh | Instance grant 401 triggered OAuth refresh and an isolated login write; gateway 401 triggered a second model request with a fresh grant | Same audiences and retry count |
| Grant persistence with cache opt-in | A fresh child fetched a grant | A fresh child reused the grant from an isolated mode `0700` directory with a mode `0600` entry and no remaining lock |

The GitLab instance received the host-owned access bearer. The OAuth refresh
token went to that same instance, and the rotated record stayed in the
isolated OpenCode login file. The separate gateway received only its grant
bearer and supplied headers. The independent MCP fake received its own
dummy header. The adapter leases no GitLab credential and has no authority
over the login file or provider-owned cache.

The workflow service requested the advertised fixture MCP tool on its
WebSocket. The one-shot permission request and pending, running and
completed tool updates shared the same ACP tool-call identity, even though
the permission request arrived before the first tool update. The approved
fixture result returned on the same workflow action. Agentic chat announced
the pending tool first. Allow-once reached MCP and the next model step.
Reject-once reached no MCP tool call. The prepared adapter's wire action
of returning a cancelled permission response and sending `session/cancel`
also reached no MCP tool call. This is confined proof of the selected
declaration and activity. Live streamable-HTTP MCP honouring remains the
exact [1.18.18 evidence point](349-opencode-acp-http-mcp-live-honouring.md).

A finished workflow sent text, a context usage update and `end_turn`.
A failed workflow sent its checkpoint text followed by a usage update
and a JSON-RPC error. With the newer GitLab dependency, agentic `refusal`
produced ACP `refusal`. The tested `pause_turn`,
`model_context_window_exceeded` and `max_tokens` produced `end_turn`.
On the baseline, the unknown pause, context and refusal finishes proceeded
to the next model step. The baseline's `max_tokens` produced `end_turn`.
ACP supplied no length distinction for these fixtures. Context usage and
the final prompt usage are wire evidence only.

## Image history and recovery

An MCP tool returned 34 generated PNGs in one result. The fake model received
all 34 on `1.19.4` and `1.19.5`. On `1.19.6`, 11 oldest images became
placeholders and the same 23 remaining PNGs reached the model. The stored
tool result and the native completed-tool update on every binary still
contained all 34 unchanged images. That update was about 68 MiB. Swallowtail
keeps its 64 KiB ACP frame bound and fails closed on oversized updates. The
provider-bound image reduction gives no additional adapter input authority.

One model response with status 400 and message `multimodal data size is too
large` distinguished the hops. An HTTP 413 with `request body too large`
already recovered on the baseline when automatic compaction was enabled.

| Exact case | Model calls inside one ACP prompt | Wire settlement |
| --- | --- | --- |
| 1.19.4 or 1.19.5, auto-compaction enabled, new 400 form | Original | Context update with zero used, then JSON-RPC `APIError` |
| 1.19.6, auto-compaction omitted or enabled | Original, summary, resumed answer | Summary and answer as ordinary text chunks, then context usage and `end_turn` with answer usage |
| 1.19.6, `compaction.auto: false` or `OPENCODE_DISABLE_AUTOCOMPACT=1` | Original | Context update with zero used, then JSON-RPC `ContextOverflowError` |
| 1.19.6, summary also overflows | Original, summary | Context update with zero used, then `ContextOverflowError` |
| 1.19.6, overflow after a successful summary | Original, summary, resumed answer, second summary | Summary text, zero-used context update, then `ContextOverflowError`. The completed summary recorded 12 input and 2 output tokens in scratch. |
| 1.19.6, cancel at the summary request | Original, summary | `session/cancel` targeted the same session. Zero-used context update preceded `cancelled`. Close and process join succeeded. |

The prepared fixture replay separates completion from JSON-RPC failure even
when text and context usage precede failure. Today it sees the summary and
resumed answer as ordinary output deltas, leaves wire usage unprojected, and
conservatively fails on the unsupported ACP refusal. ACP provides no reliable
marker in these frames that separates recovery output from other assistant
output. The current frame decoder retains the JSON-RPC code and message
while discarding the native error data. A new mapping needs supported
evidence for each distinction.

## Qualification decision needed

Keep `1.19.5` and `1.19.6` `UnverifiedNewer`. Preserve the existing
behavior segments and `1.18.36` gap. The selected GitLab gateway already
retried on the baseline. The newer 400 form in `1.19.6` adds automatic
summary and continuation in the default configuration. The prepared
profile binds an opaque approved environment and working resource. It can
neither inspect the effective auto-compaction setting nor require a
recovery agreement before starting the harness. Disabling auto-compaction
in the confined fixture does not disable GitLab's gateway retry.

The version-currentness planner owns the [Contract 042 ruling](../knowledge/contracts/042-harness-managed-recovery-and-active-turn-reattachment.md#managed-recovery-agreement)
and follow-up proof. An ACP-specific agreement must determine the exact
authorized GitLab gateway retry and, separately, overflow compaction. A
recovery-prohibited path needs a configuration or process boundary that
enforces the chosen prohibition before effects. On an opted-in path the
adapter still needs qualified recovery evidence and truthful output and
terminal projection. The attached HTTP ruling is scoped to its own route.

## Sources

- [Official npm 1.x publication history](https://registry.npmjs.org/opencode-ai)
- [OpenCode 1.19.4](https://github.com/anomalyco/opencode/releases/tag/v1.19.4), [1.19.5](https://github.com/anomalyco/opencode/releases/tag/v1.19.5) and [1.19.6](https://github.com/anomalyco/opencode/releases/tag/v1.19.6)
