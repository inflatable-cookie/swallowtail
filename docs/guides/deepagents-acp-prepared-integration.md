# Deep Agents ACP Prepared Integration

Use `swallowtail_adapter_acp::DEEPAGENTS` on the [generic ACP prepared
path](generic-acp-prepared-integration.md). The route is `deepagents.acp` and
the driver ID is `swallowtail.deepagents.acp`. It selects the host-approved
`deepagents-acp` executable with no extra arguments.

The version axis is `deepagents-acp.package`. The descriptor retains the
maintained window `0.1.30..=0.1.34` on `deepagents.acp.stdio-v1` under
`QualifiedOnly`. Versions outside that window fail closed. See [Research 391](../research/391-deepagents-acp-0-1-34-identity-and-qualification.md).

`DEEPAGENTS.access_profile(id)` binds the `deepagents.provider-api-key`
audience and leaves provider API keys with the host. Because `deepagents-acp`
omits `serverVersion` and defaults `agentInfo.version` to `0.0.1`, initialize
checks `agentInfo.name = "deepagents-acp"` when present and rejects non-string
versions. Authentication errors report `swallowtail.deepagents.acp.host_auth_required`.

Consumer HTTP MCP placement is not offered on `deepagents.acp`. Nothing
route-specific beyond one bounded interactive session was lost in M2a.

[Prepared Deep Agents ACP example](../../crates/swallowtail-adapter-acp/examples/prepared_deepagents_acp.rs)
