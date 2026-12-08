# Goose ACP Prepared Integration

Use `swallowtail_adapter_acp::GOOSE` on the [generic ACP (M1) prepared
path](generic-acp-prepared-integration.md). The route is `goose.acp` and the
driver ID is `swallowtail.goose.acp`. It selects the host-approved executable
with the single argument `acp`.

The version axis is `goose.release`. The descriptor retains eleven maintained
exact points, from `1.50.1` through `1.59.0`, on
`goose.acp.stdio-v2.auth-required`. Unpublished gaps within that window remain
incompatible. Later stable releases are classified as unverified newer and
the prepared path requires qualified evidence. See [Research 479](../research/479-goose-acp-1-59-0-identity-and-qualification.md).

`GOOSE.access_profile(id)` binds the `goose.local-config` audience and leaves
provider and model configuration with the host. Initialize must report
`agentInfo.name = "goose"` and the exact version selected at preflight.
A typed `auth_required` response to `session/new` or `session/prompt` is
reported as `swallowtail.goose.acp.auth_required`. Provider or model resolution
failures use `swallowtail.goose.acp.host_provider_unconfigured`.

The route-owned HTTP MCP name is `swallowtail-goose-acp`. An SSE declaration
fails with `swallowtail.goose.acp.mcp_sse_unsupported`. The release evidence
covers HTTP emission. Remote tool use needs its own proof.

[Prepared Goose example](../../crates/swallowtail-adapter-acp/examples/prepared_goose_acp.rs)
