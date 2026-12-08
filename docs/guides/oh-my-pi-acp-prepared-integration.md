# Oh My Pi ACP Prepared Integration

Use `swallowtail_adapter_acp::OH_MY_PI` on the [generic ACP (M2) prepared
path](generic-acp-prepared-integration.md). The route is `oh-my-pi.acp` and the
driver ID is `swallowtail.oh-my-pi.acp`. It launches the host-approved `omp`
executable with the single argument `acp`.

This descriptor replaces the retired `oh-my-pi.rpc` route with one bounded ACP
v1 stdio session. The version axis is `oh-my-pi.package`. The descriptor admits
exact `18.3.4` on `oh-my-pi.acp.stdio-v1` under `QualifiedOnly`, accepting
`omp/18.3.4` or `18.3.4` on `--version`. Initialize must report
`agentInfo.name = "oh-my-pi"` and the exact version selected at preflight.

`OH_MY_PI.access_profile(id)` binds the `oh-my-pi.local-account` audience
without a credential lease, leaving `~/.omp` credentials with the host. The
route-owned HTTP MCP name is `swallowtail-oh-my-pi-acp`; SSE declarations fail
with `swallowtail.oh-my-pi.acp.mcp_sse_unsupported`, and emission does not claim
live honouring (`is_honoured() == false`).

[Prepared Oh My Pi ACP example](../../crates/swallowtail-adapter-acp/examples/prepared_oh_my_pi_acp.rs)
