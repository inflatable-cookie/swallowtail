# 498 OpenCode HTTP 1.19.6 schema fidelity

Observed 2026-12-04 for `opencode.http` on `opencode.server`. npm
`opencode-ai` latest and GitHub's stable 1.x releases both end at
`1.19.6`, tag commit `f4e363c8295fa90a03dddc451882fffe8fbce357`.
`1.19.7` is unpublished. OpenCode 2 and ACP have separate claims.

## Artifact and method

The Darwin arm64 npm tarball and executable matched the SHA-256 digests
in [Research 486](486-opencode-http-1-19-6-identity.md). Reused
[Research 497](497-opencode-http-1-19-5-gitlab-and-1-19-6-overflow.md) for
GitLab, retained history, and text recovery and cancellation evidence.

Each schema case used a fresh scratch project, server process group, HOME,
and XDG state. The previous proof's sandbox and canaries allowed outbound
traffic to the allocated fake model port, blocked an unrelated loopback
port and a non-loopback destination, and denied an out-of-scratch read.
Dummy HTTP Basic credentials covered the attached endpoint. The fake
OpenAI-compatible service checked its separate dummy bearer. Each case
used one accepted `prompt_async` with an inline JSON Schema 2020-12 object
requiring an integer `answer` and `retryCount: 0`. The probe closed the
SSE connection, confirmed session deletion and a subsequent 404, stopped
the process group, and joined the fake service.

The [observations](../../crates/swallowtail-adapter-opencode/tests/fixtures/opencode-http-1.19-proof/schema-observations.json)
retain tool choice, terminal evidence, usage order, and replay results.
The exact default and callback-enabled create permissions were tested.
The remaining cases allowed only the built-in `StructuredOutput` tool in
addition to the usual read tools, isolating failure from tool filtering.
Invalid output, recovered text, and failure after summary usage also
reproduced with the callback-enabled permissions.

## Shipped results

| Case | Provider calls and outcome |
| --- | --- |
| Default permissions | The request specified required tool choice, but the wildcard deny removed `StructuredOutput`. Plain text produced an assistant `StructuredOutputError` and idle after one call. |
| Callback-enabled or targeted schema-tool allowance | One `StructuredOutput` call stored and emitted `{"answer":7}` on the assistant with a `tool-calls` finish. |
| Invalid tool argument | The tool accepted and stored `{"answer":"invalid"}` as structured data with no error. The fixture required an integer. |
| Text with the schema tool available | One call produced `StructuredOutputError` on the assistant and idle. There was no second model call. |
| Overflow and successful compaction | The initial call carried the schema tool. The summary and resumed answer lacked it. The resumed answer settled as text with no schema error. Usage arrived as 12/2 for the summary and 13/3 for the answer, in order. |
| Fatal overflow | Disabling compaction produced an overflow error and idle after one call, with no usage. Overflow during a second compaction produced a failed summary after one earlier summary usage record. Neither case produced structured output. |

The tagged `session/llm/request.ts` filters tools using merged permissions.
`session/prompt.ts` captures tool arguments via `jsonSchema` and emits a
terminal assistant error for a plain-text response to a schema prompt.
`session/compaction.ts` creates a synthetic continuation user message
without the original format in the observed recovery branch. The resumed
prompt uses that latest user message. The stored original user message
still carries the original schema and zero retry count.

In every case, the selected replay GET with `limit=100` returned HTTP
400 while encoding a stored `OutputFormatJsonSchema` record. Fetching the
original user message by ID also returned 400. The newest-only page and
the final assistant by ID returned 200 and reflected the actual assistant
value, including the invalid string. Those calls do not recover the
original user message. Following the newest page's cursor returned 400
on the page containing the original user message in the callback-enabled
direct case. Scratch database inspection identified the stored format and
assistant result. The attached HTTP route has no database authority.

## Qualification

Keep exact `1.19.6` `UnverifiedNewer`. The selected schema path cannot
provide harness validation, schema-preserving recovery, or complete
replay. Fixing the terminal fold or allowing the schema tool would still
leave those provider-side failures. The prepared HTTP route rejects
prompt-capable operations before access for this exact version pending
the [Contract 042 agreement](../knowledge/contracts/042-harness-managed-recovery-and-active-turn-reattachment.md#opencode-http-1196).

The 2026-12-04 closeout check of the npm wrapper's complete stable 1.x
history, GitHub's stable releases, and the official 1.x tags found
`1.19.6` at the ceiling of each. No successor artifact is available to
qualify. [Contract 042](../knowledge/contracts/042-harness-managed-recovery-and-active-turn-reattachment.md#opencode-http-1196)
defines the proof for the first official stable that fixes the failures.

## Sources

- [npm OpenCode wrapper](https://registry.npmjs.org/opencode-ai/latest)
- [OpenCode v1.19.6 release](https://github.com/anomalyco/opencode/releases/tag/v1.19.6)
- [OpenCode v1.19.6 session source](https://github.com/anomalyco/opencode/tree/v1.19.6/packages/opencode/src/session)
