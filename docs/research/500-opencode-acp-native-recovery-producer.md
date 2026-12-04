# 500 OpenCode ACP native recovery producer

Observed 2026-12-04 for `opencode.acp` on `opencode.executable`.
[Research 499](499-opencode-acp-1-19-selected-proof.md) records the selected
path, including credential refresh, cache custody, images, cancellation and
terminal outcomes. This proof tests the two proposed Contract 042 limits
independently and checks which evidence reaches ACP.

## Boundary

The copied Darwin arm64 binaries for `1.19.4`, `1.19.5` and `1.19.6`
matched the exact npm and GitHub executable digests in
[Research 486](486-opencode-http-1-19-6-identity.md). The source archives
matched [Research 489](489-opencode-acp-1-19-6-identity.md), and the GitLab
source maps matched [Research 464](464-opencode-http-acp-1-19-5-identity.md).
The source inspection describes candidate control and signal points.
The exact executable probes establish the effects observed here.

Each case ran `acp --pure` with a fresh scratch environment and project,
owned loopback services, and dummy credentials. Filesystem, network and
process canaries passed before launching each binary. The client sent one
text prompt, closed that session and joined the child. The probes used ACP
stdio for control and settlement. Fake services counted model calls and
compared request bodies in memory. Retained observations contain safe
fixture labels and field names. [Fixture recipe and observations](../../crates/swallowtail-adapter-opencode/tests/fixtures/opencode-acp-1.19-proof/README.md).

## GitLab gateway resend

All three versions used the built-in agentic Anthropic path with automatic
compaction off. The fake returned a 401 on the first model step, issued a
fresh grant and supplied an MCP tool call on the resend. The client approved
the existing route-owned tool once. The next step carried its result and
received another 401. That step also resent with a fresh grant before
returning an answer. The fake checked both request bodies against their
same-step duplicates. The third request used the second grant, and the
fourth used the third grant. No extra ACP prompt or tool approval was sent.

The no-401 control reached the same reduced ACP updates, permission
correlation, field sets, final usage and `end_turn` with two model
requests. Two consecutive 401 responses on the first step produced an ACP
JSON-RPC error after two requests. A 403 carrying token-expiry text also
triggered a resend and ended successfully. This preserves the observed
`1.19.4` behavior while proving the same gap on both newer executables.

In the pinned GitLab dependency, `doStreamWithRetry` stops after one
retry for that model stream and checks for content before resending.
`isTokenError` accepts numeric 401 and token-error text. A normal post-tool
step enters `doStream` with a fresh retry state. The setting and
metadata surfaces examined expose no shared prompt budget or safe retry
record. OpenCode's separate `SessionRetry` status belongs to its outer
session processor. It cannot identify these hidden GitLab resends, and
the ACP bridge uses session status to detect idle.

## Overflow compaction

The fake returned HTTP 400 with the newly recognized multimodal-size
error on the original answer request and its first continuation. It
completed both summary requests and then returned a final answer.

| Case | Model sequence | ACP settlement |
| --- | --- | --- |
| `1.19.4` and `1.19.5`, default | Original only | JSON-RPC `APIError` |
| `1.19.6`, default | Original, summary, continuation, summary, continuation | Three ordinary text chunks, usage update, `end_turn` |
| `1.19.6`, `compaction.auto: false` | Original only | JSON-RPC `ContextOverflowError` |
| `1.19.6`, config enabled plus `OPENCODE_DISABLE_AUTOCOMPACT=1` | Original only | JSON-RPC `ContextOverflowError` |
| `1.19.6`, cancel when the second summary is requested | Original, summary, continuation, summary request | First summary text, usage update, `cancelled`, joined close |
| `1.19.6`, ordinary answer control | Original only | Same concatenated visible text, usage update, `end_turn` |

The completed summary count was two in isolated backing storage on the
default success case and zero on the ordinary-text control. Both summary
and answer chunks used `agent_message_chunk` with `messageId` and
`content`. Message IDs correlate content but supply no role within
recovery. The visible text control used one chunk. The native prompt loop
can schedule another compaction after a resumed step fails. Its
`session.compacted` event follows summary work and carries a session ID.
The ACP bridge forwards the text parts without the stored summary flag.
Neither the compaction event nor a count at the fake endpoint can fence
the next dispatch or establish a final answer.

## Disposition

Both newer points remain `UnverifiedNewer`. The
[Contract 042 ruling, producer gates and caller migration](../knowledge/contracts/042-harness-managed-recovery-and-active-turn-reattachment.md#opencode-acp-recovery-design)
own the follow-up. Each proposed producer must enforce its own bound
before the extra request and emit ordered same-prompt evidence. The
ambient entry and historical qualification continue under the existing
authority.

## Sources

- [Official GitHub v1.19.6 tag](https://github.com/anomalyco/opencode/releases/tag/v1.19.6)
- [Official npm OpenCode 1.x package history](https://registry.npmjs.org/opencode-ai)
