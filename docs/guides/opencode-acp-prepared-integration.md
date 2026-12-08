# OpenCode ACP Prepared Integration

Use `swallowtail_adapter_acp::OPENCODE` on the [generic ACP (M2) prepared
path](generic-acp-prepared-integration.md). The route is `opencode.acp` and the
driver ID is `swallowtail.opencode.acp`. It launches the host-approved
`opencode` executable with the single argument `acp`.

The 1.x `opencode acp --pure` path, stdio MCP entry, and `1.18.18` HTTP MCP
honouring are retired. This descriptor targets OpenCode 2's native
`opencode acp` on exact frozen `2.4.5` ([Research 501](../research/501-opencode-http-2-4-5-feasibility.md)).
For the specialised Tier-1 attached HTTP/SSE route, use
[OpenCode Attached Prepared Integration](opencode-attached-prepared-integration.md)
(`opencode.http`).

The version axis is `opencode.executable`. The descriptor parses `2.4.5`,
`opencode 2.4.5`, or `opencode v2.4.5` on `--version`, and **fails closed on
`2.4.5`** (as well as older and newer releases) under
[Contract 042](../knowledge/contracts/042-harness-managed-recovery-and-active-turn-reattachment.md)
and [Research 500](../research/500-opencode-acp-native-recovery-producer.md):
shipped OpenCode `2.4.5` dispatches internal retries before emitting
`_meta["opencode/retry"]` with no pre-launch suppression switch, and no
`ManagedAllowed` ruling exists (`lane:reframe-0-8` is the Contract 029
adaptation owner). The generic ACP driver also rejects any observed
`opencode/retry` metadata with `swallowtail.opencode.acp.recovery_prohibited`.
OpenCode 2.4.5 advertises `loadSession` and `sessionCapabilities`
(`list`, `resume`, `fork`, `close`, `delete`), which remain unexposed by the
generic ACP bounded session and are recorded as `producer_gap` (`lane:reframe-0-8`)
in the feature matrix.

`OPENCODE.access_profile(id)` binds the `opencode.acp.host-account` audience
without a credential lease. The route-owned HTTP MCP name is
`swallowtail-opencode-acp`; SSE declarations fail with
`swallowtail.opencode.acp.mcp_sse_unsupported`, and emission does not claim
live honouring (`is_honoured() == false`).

[Prepared OpenCode ACP example](../../crates/swallowtail-adapter-acp/examples/prepared_opencode_acp.rs)
