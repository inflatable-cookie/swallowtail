# Kiro ACP Prepared Integration

Use `swallowtail_adapter_acp::KIRO` on the [generic ACP (M1) prepared
path](generic-acp-prepared-integration.md). The route is `kiro.acp` and the
driver ID is `swallowtail.kiro.acp`. It selects the host-approved `kiro-cli`
executable with the single argument `acp`. Text goes in the ACP `prompt`
field.

The `kiro-cli.release` axis admits exactly the installer-manifest release
`2.21.4`. `KIRO.access_profile(id)` binds the `kiro.local-account` audience.
The host owns the login or API key and explicitly delegates the environment.
Missing host authentication maps to `swallowtail.kiro.acp.host_auth_required`.
Initialize may omit `agentInfo`. Any reported name and version must agree with
`kiro-cli` and the selected release.

The owner-only state and explicit-environment boundaries are governed by
[Contract 023](../knowledge/contracts/023-harness-operation-isolation-and-native-boundary.md#kiro-acp-owner-only-state).
The `2.21.4` claim remains in force until exact ACP proof establishes the
effects of owner-only state on a later artifact.

## HTTP MCP

The route-owned name is `swallowtail-kiro-acp`. The descriptor emits the
declared HTTP entry even when initialize's HTTP advertisement is false or
unproven. The encoder records the three gates frozen in
[Research 351](../research/351-acp-routes-http-mcp-acceptance.md).

- `InitializeAdvertisementUnproven` records the absence of cited affirmative
  advertisement from the qualified binary.
- `GovernanceDisabled` records that provider governance can drop the entry.
- `AgentConfigurationOverride` records that a colliding injected entry can
  replace an agent-configured server.

Use `AcpHttpAdvertisement::from_initialize` to interpret the advertised field.
Emission evidence carries `is_honoured() == false`. Provider honouring requires
a successful remote tool invocation.

[Prepared Kiro example](../../crates/swallowtail-adapter-acp/examples/prepared_kiro_acp.rs)
