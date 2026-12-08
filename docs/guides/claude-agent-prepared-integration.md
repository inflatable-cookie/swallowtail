# Claude Agent ACP Prepared Integration

Use `swallowtail_adapter_acp::CLAUDE_AGENT` on the [generic ACP (M2) prepared
path](generic-acp-prepared-integration.md). The route is `claude-agent.acp` and
the driver ID is `swallowtail.claude-agent.acp`. It launches the host-approved
`claude-agent-acp` executable with no subcommand arguments.

The specialised guarded `claude-agent.acp` route, the `claude-code.headless`
and `claude-code.response-only` routes, and the `.github/workflows/acp239-trusted-native.yml`
workflow are retired. Dropped guarantees relative to v0.7.1: checked guarded
launches, custom callbacks and replay, structured runs, plan-mode and reasoning
selection, provider-data deletion, and live HTTP MCP honouring (Q-001 retired).
For the specialised Tier-1 Claude integration with registered tools and the
Longhorn MCP carrier, use [Claude Agent SDK Prepared Integration](claude-agent-sdk-prepared-integration.md) (`claude-agent.sdk`).

The version axis is `claude-agent.acp-adapter`. The narrower generic descriptor
preserves the unguarded `0.53.0..=0.100.0` release claims (deprecated
`0.53.0..=0.65.0`, maintained `0.66.0..=0.100.0`, excluding `0.58.0`) on
`claude-agent.acp.stdio-v1` under `QualifiedOnly`, requiring bare semver
`--version` output. Guarded `0.101.0..=0.113.0` points governed by Research
493's binding rulings (silent MCP drop refusal, `RemoteControlAtStartup` veto,
`plugin-command.js` `execFile` denial) and `0.114.0+` fail closed without the
retired checked-process guard. Initialize must report
`agentInfo.name = "@agentclientprotocol/claude-agent-acp"` and the exact version
selected at preflight.

`CLAUDE_AGENT.access_profile(id)` binds maintainer-supported local subscription
access on `api.anthropic.com` without a credential lease. The route-owned HTTP
MCP name is `swallowtail-claude-agent-acp`; SSE declarations fail with
`swallowtail.claude-agent.acp.mcp_sse_unsupported`, and emission does not claim
live honouring (`is_honoured() == false`).

[Prepared Claude Agent ACP example](../../crates/swallowtail-adapter-acp/examples/prepared_claude_agent_acp.rs)
