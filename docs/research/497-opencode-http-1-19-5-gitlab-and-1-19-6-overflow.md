# 497 OpenCode HTTP 1.19.5 GitLab and 1.19.6 overflow

Observed 2026-12-04 for `opencode.http` on `opencode.server`. npm
`opencode-ai` latest and GitHub's stable 1.x releases still end at
`1.19.6`. The published hops above `1.19.4` are `1.19.5` and `1.19.6`.

## Artifact and setup

[Research 464](464-opencode-http-acp-1-19-5-identity.md) traces the
`gitlab-ai-provider` change from `6.19.0` to `6.23.1`.
[Research 486](486-opencode-http-1-19-6-identity.md) reconciles all 36 native
payload pairs and the two tag-tree deltas. This run extracted the Darwin
arm64 npm binaries and checked their SHA-256 digests against that frozen
npm/GitHub ledger before executing each exact point.

The [shipped observations](../../crates/swallowtail-adapter-opencode/tests/fixtures/opencode-http-1.19-proof/shipped-observations.json)
record exact selected HTTP, WebSocket, SSE, and filesystem outcomes with
identities reduced to fixture labels. The services used owned responses and
dummy credentials. One process-group-bounded macOS sandbox per server
allowed inbound traffic on its allocated loopback port and outbound
traffic only to the allocated fake service ports. Fake canaries confirmed
the allowed port, rejected another loopback port and a non-loopback
destination, and denied an out-of-scratch file read. Server environment,
HOME, XDG state, repository, auth, cache, and temporary files were confined
to fresh scratch. Only local Git project metadata was needed. Endpoint
authentication used a distinct Basic dummy. macOS recorded crash diagnostics
for failed sandbox preflights before the working profile was established.
The network boundary denied the artifact's attempted ripgrep fetch.

## GitLab on 1.19.5 and 1.19.6

Both binaries produced the same selected trace. A project-scoped GraphQL
catalogue returned `claude_haiku_5_5` and `gemini_4_argon_vertex`. The
`1.19.4` binary derived fallback catalogue IDs ending in
`claude-haiku-5-5` and `gemini-4-argon-vertex`. Both newer binaries
advertised the shorter static IDs `duo-workflow-haiku-5-5` and
`duo-workflow-gemini-4-argon`.

Selecting Haiku for a self-managed instance created a `chat` workflow for
the fake Git project. The WebSocket used the selected model reference and
the plain numeric namespace ID detected from that project. The instance
access bearer went to project discovery, GraphQL, workflow creation,
workflow direct access, and the WebSocket on the same instance. A
`FINISHED` checkpoint produced output and a step-finish record with 5 input
and 6 output tokens before idle. These workflow tokens are the dependency's
character-based estimates. A separate `FAILED` checkpoint produced
`session.error` then idle with no usage record.

The separate Haiku agentic chat path selected upstream
`claude-haiku-5-5`. The instance's first direct-access request returned
401. With a server-owned expired OAuth record and configured dummy client
ID, the dependency sent the refresh token to the instance's `/oauth/token`
and saved the rotated record in isolated OpenCode state. It retried the
grant with the refreshed instance bearer. The gateway received only the
grant bearer and its supplied headers. Its first request returned 401
before any output, causing a fresh grant and a retry with the new gateway
bearer. Subsequent steps, a new session, and a fresh server process reused
that grant with no further instance grant request. The opted-in cache
directory was mode `0700` with one mode `0600` grant entry and no remaining
lock. This is server-owned storage.

A fake gateway tool call produced a correlated OpenCode question. The
approved reply reached the one-shot question endpoint and the next step
produced the answer. The two steps each emitted 17 input, 5 output,
2 cache-read, and 3 cache-write tokens, then the session reached idle.
Both binaries also mapped Anthropic `pause_turn` to `stop`,
`model_context_window_exceeded` to `length`, and `refusal` to
`content-filter`. Each path emitted usage. The refusal also emitted
`ContentFilterError` before idle, while the other two reached idle without
a provider error. The length case used a small response below the configured
compaction threshold.

Swallowtail's authority is the prepared OpenCode endpoint and delegated
lease. GitLab configuration, OAuth, workflow dispatch, and cache custody
belong to that server.

## History and overflow on 1.19.6

The same 34 generated 512 × 512 PNGs were seeded as separate user messages
with the provider reply disabled. `1.19.5` sent all 34 to the fake model on
the next request. `1.19.6` replaced images 0 through 10 with a text
placeholder and sent images 11 through 33. All 34 original image data URLs
still matched replay byte-for-byte. The tagged conversion cuts the oldest
prefix back to the estimated 15 MiB target each time the running total
passes 25 MiB. Later images can raise the retained total before the next
cut. The placeholder tells the model the removed image is unavailable.

For overflow, the fake returned HTTP 413 with `request body too large`.
Each row is from a single accepted `prompt_async`.

| Configuration | Observed settlement |
| --- | --- |
| Auto-compaction, summary and answer succeed | `ContextOverflowError`, summary step, `session.compacted`, resumed answer step and completed non-summary assistant message, then idle. The two usage records report 12/2 and 13/3 input/output. |
| Auto-compaction disabled | The same error immediately precedes idle and has no usage. The stored assistant has `finish: error` and `ContextOverflowError`. |
| Compaction itself overflows | A second `ContextOverflowError` precedes a failed summary and idle. |
| One summary succeeds, then the answer and next compaction overflow | The session has real summary usage before a failed summary and idle. Prior usage is insufficient to prove a recovered answer. |
| Caller aborts during compaction | The same original overflow is followed by `MessageAbortedError` and idle. The original session remains the abort target. |

A completed non-summary answer after recovery and the subsequent idle mark
the successful text outcome. The initial overflow name, the idle marker
alone, and summary usage cannot distinguish it from failure. The selected
SSE sequence also contains user message echoes and server-level bootstrap
notices. These carry no assistant output.

A separate request carrying zero-retry JSON Schema settled as text in the
selected fake configuration. Its replay GET returned 400 while encoding the
stored format. Schema-preserving recovery remains unproved by this run.

## Claim decision

Use a private milestone for `1.19.5` when the prepared adapter mapping passes.
The evidence supports the existing endpoint, callback, cleanup, and usage
guarantees. Preserve the earlier segments and exact gaps.

The `1.19.6` overflow path launches further model steps inside the same
provider turn. [Contract 042](../knowledge/contracts/042-harness-managed-recovery-and-active-turn-reattachment.md#managed-recovery-agreement)
requires an exact capability and caller opt-in for harness-managed retry.
The prepared HTTP operations supply neither. The attached server's
configuration and a successful SSE result supply no pre-effect agreement.
Keep this point `UnverifiedNewer` while the version-currentness planner
resolves the recovery authority for the attached route. Completion also
needs the prepared interactive and structured-run recovery regressions,
including cancellation, ordered usage, failure after summary usage, and
joined cleanup.

## Sources

- [npm release history](https://registry.npmjs.org/opencode-ai)
- [OpenCode 1.19.5](https://github.com/anomalyco/opencode/releases/tag/v1.19.5) and [OpenCode 1.19.6](https://github.com/anomalyco/opencode/releases/tag/v1.19.6)
- [Official source delta](https://github.com/anomalyco/opencode/compare/v1.19.5...v1.19.6)
