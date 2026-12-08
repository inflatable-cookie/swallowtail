# Cursor Agent ACP Prepared Integration

Use `swallowtail_adapter_acp::CURSOR` on the [generic ACP prepared
path](generic-acp-prepared-integration.md). The route is `cursor-agent.acp` and
the driver ID is `swallowtail.cursor-agent.acp`. It selects the host-approved
`cursor-agent` executable with the single argument `acp`.

The version axis is `cursor-agent.release-date`. The descriptor retains twelve
exact calendar-date releases and their pinned 7-hex build revisions, from
`2026-07-01` (`41b2de7`) through `2026-10-01` (`14929f9`), on
`cursor-agent.acp-v1.interactive-v1`. A different build revision on a qualified
date fails version binding. Calendar gaps stay incompatible; later dates are
classified as unverified newer under `AllowUnverified`, while the prepared path
requires qualified evidence. See [Research 395](../research/395-cursor-agent-acp-2026-10-01-identity.md)
and [Research 450](../research/450-cursor-agent-acp-headless-2026-10-22-identity.md).

`CURSOR.access_profile(id)` binds the `cursor-agent.subscription` audience with
`LocalUnauthenticated` mechanism and `SubscriptionAllowance` metering, leaving
local Cursor subscription login with the host. Initialize may omit `agentInfo`;
any reported name or version must agree with `cursor` and the selected release.
The generic route does not expose durable-session attachment recovery, host
text-read callbacks, or consumer HTTP MCP placement.

The former `cursor-agent.catalogue` and `cursor-agent.headless` routes were cut
in Reframe M2b and remain recoverable from tag `v0.7.1`.

[Prepared Cursor Agent example](../../crates/swallowtail-adapter-acp/examples/prepared_cursor_acp.rs)
