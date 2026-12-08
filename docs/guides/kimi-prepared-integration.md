# Kimi Code ACP Prepared Integration

Use `swallowtail_adapter_acp::KIMI` on the [generic ACP prepared
path](generic-acp-prepared-integration.md). The route is `kimi-code.acp` and
the driver ID is `swallowtail.kimi.acp`. It selects the host-approved `kimi`
executable with the single argument `acp`.

The version axis is `kimi-code.executable`. The descriptor retains claim
`kimi.acp.executable-window-5` under `QualifiedOnly`: deprecated exact `0.28.1`
and maintained `0.29.0..=0.38.0`, with `0.39.0` and `0.39.1` explicitly
excluded. Every point above `0.38.0` through official stable `2.1.1` fails
closed because [Research 403](../research/403-kimi-code-acp-2-1-1-currentness-stop.md)
found no shipped per-session control covering both provider-local spawn
branches under [Contract 015](../knowledge/contracts/015-acp-v1-negotiation-and-client-callbacks.md).
The generic adapter advertises `terminal: false` and never widens process
authority.

`KIMI.access_profile(id)` binds the `kimi-code-membership` audience
(`InteractiveOauth`, `SubscriptionAllowance`, `IntegrationMaintainerSupported`).
The host must bind an opaque `CredentialRef` before preparation and supply a
delegated `CredentialService`; the driver acquires the delegated lease on open
and releases it on close or abort. Initialize must report
`agentInfo.name = "Kimi Code CLI"` and the exact version selected at preflight.
The generic route does not expose resource-scoped session catalogue/import,
load/resume, plan mode, reasoning selection, host text-write callbacks, or
consumer HTTP MCP placement.

The former `kimi-code.headless` and `kimi-code.local-server` routes were cut in
Reframe M2b and remain recoverable from tag `v0.7.1`.

[Prepared Kimi Code example](../../crates/swallowtail-adapter-acp/examples/prepared_kimi_code_acp.rs)
