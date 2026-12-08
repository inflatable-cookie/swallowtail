# Copilot CLI ACP Prepared Integration

Use `swallowtail_adapter_acp::COPILOT_CLI` on the [generic ACP prepared
path](generic-acp-prepared-integration.md). The route is `copilot-cli.acp` and
the driver ID is `swallowtail.copilot-cli.acp`. It selects the host-approved
`copilot` executable with the arguments `--acp --stdio`.

The version axis is `copilot-cli.package`. The descriptor retains exact
`1.0.80` on `copilot-cli.acp.stdio-v1` under `QualifiedOnly` and
`SupportAuthority::ExperimentalObserved` (upstream public-preview). See
[Research 149](../research/149-copilot-cli-acp-1-0-80-identity.md).

`COPILOT_CLI.access_profile(id)` binds the `copilot-cli.host-account` audience
and leaves GitHub login or BYOK state with the host. Initialize fails closed if
a present `agentInfo.version` drifts from `1.0.80`. Authentication errors
report `swallowtail.copilot-cli.acp.host_auth_required`.

The route-owned HTTP MCP name is `swallowtail-copilot-cli-acp`. An SSE
declaration fails with `swallowtail.copilot-cli.acp.mcp_sse_unsupported`. The
release evidence covers HTTP emission; provider honouring remains unproven.
Route-specific reasoning-selection and built-in tool allowlist refusal evidence
were dropped in M2a.

[Prepared Copilot CLI ACP example](../../crates/swallowtail-adapter-acp/examples/prepared_copilot_cli_acp.rs)
