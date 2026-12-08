# Generic ACP Prepared Integration

Select one descriptor from `swallowtail-adapter-acp`. The generic ACP
descriptors are [Goose](goose-acp-prepared-integration.md) (`goose.acp`),
[Kiro](kiro-acp-prepared-integration.md) (`kiro.acp`),
[Cline](cline-acp-prepared-integration.md) (`cline.acp`),
[Deep Agents](deepagents-acp-prepared-integration.md) (`deepagents.acp`),
[Copilot CLI](copilot-cli-acp-prepared-integration.md) (`copilot-cli.acp`),
[Gemini CLI](gemini-cli-prepared-integration.md) (`gemini-cli.acp`),
[Cursor Agent](cursor-prepared-integration.md) (`cursor-agent.acp`),
[Grok Build](grok-build-prepared-integration.md) (`grok-build.acp`),
[Kimi Code](kimi-prepared-integration.md) (`kimi-code.acp`),
[Claude Agent](claude-agent-prepared-integration.md) (`claude-agent.acp`),
[OpenCode](opencode-acp-prepared-integration.md) (`opencode.acp`), and
[Oh My Pi](oh-my-pi-acp-prepared-integration.md) (`oh-my-pi.acp`). Each keeps
its own driver identity, version axis, qualified releases, and access profile.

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
   `&GROK`, or `&KIMI`. The
   bounded probe runs `--version` on the supplied target. Preparation requires
   a qualified release. Each descriptor defines the version format, installed
   identity, and compatibility claim. Use `validate_execution_binding` before
   reusing a prepared integration against a target.
3. Pass a request ID and read-only filesystem resource in
   `AcpSessionProfileInput`, then call `prepare_session` and `open_session`.
   The child uses the descriptor's exact ACP arguments and the delegated
   environment. The adapter sends ACP v1 `initialize` and `session/new` with
   the approved `cwd`. The pilot uses ambient-host isolation. Filesystem and
   descendant-process containment remain host responsibilities.
4. Start one bounded text turn. Drain events and the terminal outcome
   concurrently. A caller cancellation sends `session/cancel`. A provider
   permission request is observed, then cancelled without selecting an
   option. The pilot declines client filesystem and terminal callbacks.
5. Close the turn and session and await joined cleanup. A working-state
   replacement opens a fresh session and carries its prepared HTTP
   declaration. Provider transcripts and interrupted turns remain provider-owned.

Initialize and session negotiation can narrow a descriptor's evidence or
stop the session. Advertisements for model options, native close, load, or
resume do not qualify those operations on either pilot. Use the portable
terminal and cleanup results and retain route-scoped diagnostics for support.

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
