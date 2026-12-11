# 511 Claude Agent ACP minimal surface through 0.117.0

> Disposition: this record established the 2026-12-11 ruling to cut
> `claude-agent.acp` in `0.10.0` ([route dispositions](../knowledge/architecture/route-dispositions.md)).

The generic descriptor remains qualified through `0.100.0`. Removing consumer
MCP closes the silent retry branch. An ordinary session open can still start
Remote Control, and an ordinary text prompt can still enter the plugin command
subprocess path. Those branches sit behind provider behavior, outside ACP
capability negotiation. The [minimal-surface ruling](../knowledge/architecture/route-dispositions.md)
requires them to be unreachable using the generic descriptor.

## Official identities

On 2026-12-11, npm `latest` and GitHub's latest stable release agreed on
`0.117.0`. The [identity ledger](https://github.com/inflatable-cookie/swallowtail/blob/c80dc5de8dde9c0d14d6df90f26e1a44337ccb0b/crates/swallowtail-adapter-acp/tests/claude_agent/fixtures/claude-agent-acp-0.117.0/identity.json)
covers baseline `0.100.0` and all 26 published stable points above it through
`0.117.0`. For each npm tarball, the downloaded SHA-512 matched registry
integrity and the GitHub release tag resolved to npm's `gitHead`. The ledger
records the tarball SHA-256, pinned SDK versions, selected source digests and
whole package tree digest. For the tree digest, sort the regular files by
package-relative path, write one line per file as SHA-256, two spaces, path
without the `package/` prefix, then LF, and hash that UTF-8 manifest with SHA-256.
The per-hop counts compare the previous published tree. Dependency artifacts
have their own version axes.

| Published points | First missing patch on those minors |
| --- | --- |
| `0.101.0`, `0.101.1`, `0.102.0`, `0.103.0`, `0.104.0`, `0.104.1`, `0.105.0`, `0.106.0` | `0.101.2`, `0.102.1`, `0.103.1`, `0.104.2`, `0.105.1`, `0.106.1` |
| `0.107.0`, `0.107.1`, `0.107.2`, `0.107.3`, `0.108.0`, `0.108.1`, `0.109.0`, `0.109.1`, `0.110.0`, `0.110.1`, `0.111.0`, `0.112.0` | `0.107.4`, `0.108.2`, `0.109.2`, `0.110.2`, `0.111.1`, `0.112.1` |
| `0.113.0`, `0.114.0`, `0.115.0`, `0.115.1`, `0.116.0`, `0.117.0` | `0.113.1`, `0.114.1`, `0.115.2`, `0.116.1`, `0.117.1` |

`0.100.1` is also unpublished. Only the listed stable points were published
between the old ceiling and the new release. Preview tags confer no admission.

Sources are the [npm package](https://www.npmjs.com/package/@agentclientprotocol/claude-agent-acp),
[upstream tags](https://github.com/agentclientprotocol/claude-agent-acp/tags),
and [v0.117.0 release](https://github.com/agentclientprotocol/claude-agent-acp/releases/tag/v0.117.0).

## Reachability on the shipped ACP v1 path

The proposed surface keeps host-approved executable and environment, local
subscription access, the working-resource lease, plain text prompt and events,
cancel, and joined teardown. It would send `session/new` with only `cwd` and
`mcpServers: []`. Below, paths and line numbers refer to the unpacked npm
tarballs in the identity ledger. The first point for each branch and all
published successors were checked.

| [Research 493](493-claude-agent-acp-0-113-0-evidence.md) branch | Result with the proposed surface | Shipped source |
| --- | --- | --- |
| Silent MCP drop, present from `0.111.0` | **Unreachable.** The retry flag requires a name from the wire list or the SDK MCP map in `_meta.claudeCode.options`. With both empty, a sideload refusal propagates and the wrapper cannot retry without MCP. This finding concerns consumer-supplied MCP. | `0.111.0` `dist/v1/acp-agent.js:7542`; `0.117.0` `dist/v1/acp-agent.js:8269` and `dist/mcp-servers.js:102,137`. |
| Remote Control at startup, present from `0.113.0` | **Reachable after session open.** `newSession` schedules the startup call through `afterSetupResponse`. The query's native initialize result supplies `remote_control_auto_enable`, which can reflect settings, provider policy or rollout. An eligible idle query connects before any prompt. Client capabilities affect the notice format, leaving the connection decision with the query. | `0.113.0` `dist/v1/acp-agent.js:7440,8565`; `0.117.0` `dist/v1/acp-agent.js:690,1659,7817,8975`, `dist/v1/remote-control.js:10`, and `dist/remote-control.js:66,75,142`. |
| Plugin command subprocess, present from `0.113.0` | **Reachable from text.** The supported text prompt is forwarded as one text block. In an idle local session, a plugin command can be handled by the adapter when the query does not offer the command itself. That dispatch uses `runPluginCommand` and its default `execFile` path, independent of command advertisement or client callbacks. | `0.113.0` and `0.117.0` `dist/plugin-command.js:163,230,408`; `0.117.0` `dist/v1/acp-agent.js:1376`, `dist/v1/adapter-commands.js:50`, and `dist/adapter-command.js:22,39`. |

The earlier idle-compaction boundary also persists. From `0.101.0`, session
registration creates an idle compactor that can submit its own `/compact` turn
after a prompt, subject to cache, context and settings. Dropping an advertised
capability does not remove that timer. See `0.101.0` `dist/acp-agent.js:9686`,
`dist/idle-compaction.js:130,180`, `0.117.0` `dist/v1/acp-agent.js:8979`, and
[Research 483](483-claude-agent-acp-0-106-0-evidence.md#selected-boundaries).

## Scenario result and disposition

The prepared-route [fake scenario](https://github.com/inflatable-cookie/swallowtail/blob/c80dc5de8dde9c0d14d6df90f26e1a44337ccb0b/crates/swallowtail-adapter-acp/tests/qualification.rs)
covers version selection, launch and access, session open, prompt events,
cancel, joined teardown and pre-launch refusal of guarded points. The new
artifacts were inspected statically. Their setup and prompt paths already
disprove the required reachability boundary, so the exact-artifact scenario
stopped before execution. The historical guarded proof does not establish
stock behavior. A successful live turn would also leave those branches reachable.

Before the `0.10.0` cut, `QualifiedOnly` admitted deprecated `0.53.0..=0.65.0`
and maintained `0.66.0..=0.100.0`, excluding `0.58.0`. Based on the reachability
findings above, Tom ruled on 2026-12-11 to cut `claude-agent.acp` in `0.10.0`
([route dispositions](../knowledge/architecture/route-dispositions.md)), with
`claude-agent.sdk` remaining the Claude route. Historical `claude-agent.acp`
artifacts stay recoverable from `v0.9.0` and `c80dc5de`.
