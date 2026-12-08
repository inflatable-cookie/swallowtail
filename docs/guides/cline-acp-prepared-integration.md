# Cline ACP Prepared Integration

Use `swallowtail_adapter_acp::CLINE` on the [generic ACP prepared
path](generic-acp-prepared-integration.md). The route is `cline.acp` and the
driver ID is `swallowtail.cline.acp`. It selects the host-approved `cline`
executable with the single argument `--acp`.

The version axis is `cline.package`. The descriptor retains the maintained
window `3.0.55..=3.0.74` on `cline.acp.stdio-v1`, excluding unpublished
`3.0.59`. Later stable releases are classified as unverified newer and the
prepared path requires qualified evidence. See [Research 457](../research/457-cline-acp-3-0-74-identity-and-qualification.md).

`CLINE.access_profile(id)` binds the `cline.local-account` audience with
`SubscriptionAllowance` metering and leaves local account state with the host.
Initialize must report `agentInfo.name = "cline"` and the exact version
selected at preflight. A typed `auth_required` response or stop reason is
reported as `swallowtail.cline.acp.auth_required`.

Consumer HTTP MCP placement is not offered on `cline.acp`. Optional
`HarnessMode::Plan` negotiates `session/set_config_option` (`configId: "mode"`,
`value: "plan"`) after `session/new`, requires `currentValue = "plan"` before
readiness, and fails closed on mode widening during or between turns
(`swallowtail.cline.acp.mode_widened`). Negotiated model options from
`configOptions[id="model"]` are retained on the open session handle; post-open
active-session consumer-route projection rows (wire-acknowledged plan state and
model observation) are a producer gap under `lane:reframe-0-8` (removed in M2a). Upstream `session/load` is not mapped
(producer gap under `lane:reframe-0-8`, Q-006). `cline.headless` was cut in
v0.8.0.

[Prepared Cline ACP example](../../crates/swallowtail-adapter-acp/examples/prepared_cline_acp.rs)
