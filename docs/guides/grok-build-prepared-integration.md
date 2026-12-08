# Grok Build ACP Prepared Integration

Use `swallowtail_adapter_acp::GROK` on the [generic ACP prepared
path](generic-acp-prepared-integration.md). The route is `grok-build.acp` and
the driver ID is `swallowtail.grok-build.acp`. It selects the host-approved
`grok` executable with arguments `["--no-auto-update", "agent", "stdio"]`.

The version axis is `grok-build.executable`. The descriptor retains the
qualified claim `grok-build.acp.executable-window-2`: deprecated `0.2.114..=0.2.116`
and `0.2.117`, and maintained `1.0.4..=1.0.46`, with exact runtime build-ID
verification on `["--no-auto-update", "--version"]` (`grok <version> (<build>) [stable]`). Prereleases
and non-stable channels fail parsing; gaps fail closed; later stable releases
are classified as unverified newer under `AllowUnverified`, while the prepared
path requires qualified evidence. Absent discovery attaches frozen install
guidance. See [Research 385](../research/385-grok-build-acp-1-0-46-identity.md)
and [Research 444](../research/444-grok-build-acp-1-0-70-identity.md).

`GROK.access_profile(id)` fixes the profile ID to
`grok-build.subscription.delegated-oauth` and audience to `grok-build.subscription`
(`InteractiveOauth`, `SubscriptionAllowance`, `ProviderSupported`). The host
must bind an opaque `CredentialRef` before preparation and supply a delegated
`CredentialService`. On session open, the driver acquires and validates the
delegated `CredentialLease`, verifies `_meta.agentVersion` and the
`cached_token` auth method in `initialize`, sends `authenticate` with
`{"methodId": "cached_token", "_meta": {"headless": true}}`, and releases the
lease on close or abort. The generic route does not expose operation-private
structured runs, consumer-mediated one-shot permissions, durable-session
attachment recovery, host text-read callbacks, or consumer HTTP MCP placement.

The former `grok-build.catalogue` route was cut in Reframe M2b and remains
recoverable from tag `v0.7.1`.

[Prepared Grok Build example](../../crates/swallowtail-adapter-acp/examples/prepared_grok_build_acp.rs)
