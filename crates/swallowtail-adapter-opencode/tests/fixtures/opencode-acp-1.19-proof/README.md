# OpenCode ACP 1.19 selected proof

[Research 499](../../../../../docs/research/499-opencode-acp-1-19-selected-proof.md)
records the outcomes and the recovery authority gap.
[Shipped observations](shipped-observations.json) retain service operations,
model IDs, stable tool aliases, update order, final evidence and file modes.
[Prompt frames](prompt-frames.json) are replays reduced to fields used by
the prepared adapter. Request and session IDs are fixture values, command
metadata and error messages are replaced, and usage size and cost are
fixture values. Raw service requests, provider identifiers and credentials
stay out of these files.

## Reproduction

1. In fresh scratch, download the exact `opencode-darwin-arm64` npm tarballs
   for 1.19.4, 1.19.5 and 1.19.6. Before using an executable, verify both
   the tarball and `package/bin/opencode` against the Darwin arm64 rows of
   the [shared native ledger](../opencode-http-1.19.6/native-inventory.json).
   No npm lifecycle runs.
2. For each case use fresh HOME, XDG data, state, cache and config, tmp and
   working directory. Use `OPENCODE_DISABLE_MODELS_FETCH=1`, disable
   autoupdate, sharing, LSP and the title agent, and set the global
   `server` config to an allocated loopback port with mDNS off. Use a
   dedicated dummy Basic password for the private backing server. The
   runner connects to the child through stdio only.
3. Run the child in its own process group with a deny-default macOS
   sandbox. Allow dyld bootstrap and system library reads, reads of the
   verified executable and Git, and case-local file reads and writes.
   Permit exec of the exact binaries and tested canary. Bind and accept
   loopback on the private backing port. Permit outbound loopback only to
   that port and the allocated fake ports. Before launching, the canary
   must read an inside file, fail an outside read and truncate, connect
   to each fake port, reject a different listening loopback port and
   reject a non-loopback address. Verify the private bind and deny a
   process signal to the parent and an unrelated exec from a forked
   child. Verify that child inherits file and network denials and joins.
   Failed sandbox preflights can produce macOS crash diagnostics.
4. Send ACP v1 `initialize` with client fs and terminal capabilities off.
   Check the emitted exact executable version. Send `session/new` with
   the absolute scratch cwd and an empty list or one route-owned MCP
   entry. Send one text `session/prompt` per session. Check every update
   for the same session ID. Send `session/close`, require its response,
   close stdin, join the process group and check the backing port is
   reusable. Join the fake services.

## Fake service cases

- **GitLab.** Initialize a scratch Git repository with the fake instance
  as origin. Seed OpenCode auth with a dummy expired OAuth record whose
  `enterpriseUrl` matches that instance. Restrict enabled providers to
  GitLab. Use the root `model` setting to select the discovered Haiku
  workflow ID or the agentic Haiku ID shown in the observations. The
  project endpoint provides an ID and numeric namespace. The project-scoped
  GraphQL result returns `claude_haiku_5_5` and `gemini_4_argon_vertex`.
  The workflow token and creation endpoints accept the instance bearer.
  The WebSocket acknowledges the workflow start and sends a `FINISHED`
  or `FAILED` checkpoint with synthetic text. In the tool case, send
  `runMCPTool` first and wait for the correlated action response.
- **Agentic gateway.** The instance direct-access endpoint issues a grant
  with its own bearer and a gateway-only header. Send one instance 401,
  verify OAuth refresh uses the original dummy refresh token and configured
  dummy client identity, then issue a grant on the rotated instance bearer.
  Send one gateway 401 before streaming content and accept the retry on the
  next grant. Serve Anthropic SSE with 17 input, 5 output, 2 cache-read and
  3 cache-write tokens. Repeat after process restart using the same scratch
  login and opted-in cache directory. Exercise success, the distinct
  Anthropic finish values, and a tool call on separate sessions.
- **MCP.** Use streamable HTTP with the route-owned `swallowtail-opencode-acp`
  declaration and a separate dummy header. Reply to `initialize`,
  `tools/list`, and `tools/call` for one `observe` tool with empty
  arguments. Set only that tool to ask. Compare one-shot allowance,
  one-shot rejection, and the adapter's cancelled permission response plus
  session cancellation. For images, return 34 distinct 512×512 RGB PNGs
  generated from deterministic random bytes. Use an image-capable
  OpenAI-compatible fake model, select the MCP tool on the first exchange,
  then count and match image bytes in the next model request, the native
  completion update and scratch storage.
- **Overflow.** Use a fake OpenAI-compatible model with a 128,000 context
  and 4,096 output limit. Return HTTP 400 and
  `{"error":{"message":"multimodal data size is too large"}}` on the
  selected original call. Supply a text summary with 12/2 input/output and
  an answer with 13/3, or repeat the 400 on the chosen step. Distinguish the
  summary request by its empty tool list. Compare omitted, enabled and
  disabled auto-compaction. In the cancel case withhold the summary response
  and send `session/cancel` once the fake sees the request. Inspect scratch
  storage for prior summary usage while taking terminal truth from ACP.
  Use HTTP 413 with `request body too large` as the baseline recovery
  control.

## Native recovery limits

[Native recovery observations](native-recovery-producer.json) extend the
same fixture boundary for Research 500. Keep the MCP declaration and the
one-shot tool permission. Use a fresh child and approved fake services
for every row.

- For each exact GitLab executable, disable auto-compaction and use the
  same agentic model and synthetic SSE usage as the earlier probe. Send
  gateway responses in the order 401, MCP tool call, 401, final answer.
  Match the whole request body within each pair and check that only the
  second pair contains the fixture tool result. Match the bearer to the
  active grant at every send. Run the no-401 control with the same
  tool call and answer. Compare ordered ACP fields, prompt result and
  usage after replacing synthetic identities with fixture aliases.
  On separate prompts, return two consecutive gateway 401s or one
  HTTP 403 with Anthropic error type `permission_error` and message
  `expired token`.
- For overflow, use the same model and 400 body above. Return it to the
  original call and the first resumed answer. Complete each summary with
  12/2 input/output and complete the second resumed answer with 13/3.
  Compare default compaction, explicit `compaction.auto: false`, and
  enabled config with `OPENCODE_DISABLE_AUTOCOMPACT=1`. Cancel the same
  session when the fake receives the second summary request. For the
  no-overflow control, send both summary strings and the answer as one
  ordinary response. After close, count successful assistant summary
  records in scratch storage.

The fixture tests replay retained evidence without vendor binaries or
provider services.
