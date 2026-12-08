# Gemini CLI ACP Prepared Integration

Use `swallowtail_adapter_acp::GEMINI_CLI` on the [generic ACP prepared
path](generic-acp-prepared-integration.md). The route is `gemini-cli.acp` and
the driver ID is `swallowtail.gemini.acp`. It selects the host-approved
`gemini` executable with the single argument `--acp`.

The version axis is `gemini-cli.acp-agent`. The descriptor retains three
maintained segments: `0.51.0..=0.61.0` on `gemini-cli.acp.v0.51.0`, exact
`0.62.0` on `gemini-cli.acp.v0.62.0-tool-updates`, and exact `0.63.0` on
`gemini-cli.acp.v0.63.0-restricted-files`, excluding unpublished `0.56.1` and
`0.59.1`. Later stable releases are classified as unverified newer and the
prepared path requires qualified evidence. See [Research 415](../research/415-gemini-cli-0-63-0-acp-policy-adaptation.md).

`GEMINI_CLI.access_profile(id)` binds the `gemini-developer-api` audience with
`ApiKey` / `PayAsYouGo` access; attach an opaque `CredentialRef` before
preparation. Initialize must report `agentInfo.name = "gemini-cli"`, the exact
version selected at preflight, and the `gemini-api-key` auth method.
Authentication errors report `swallowtail.gemini.acp.auth_required`.

The route-owned HTTP MCP name is `swallowtail-gemini-acp`. An SSE declaration
fails with `swallowtail.gemini.acp.mcp_sse_unsupported`. HTTP MCP emission does
not claim live honouring (`client_mcp_servers=No`, producer gap under
`lane:registered-tool-remaining-acp`) because generic ACP cancels permission
requests without selecting `proceed_once`. Optional `HarnessMode::Plan`
negotiates `plan` mode via ACP `modes` / `session/set_mode` and fails closed on
mode widening during or between turns (`swallowtail.gemini.acp.mode_widened`);
negotiated model options from `models.availableModels` are retained on the open
session handle. Bounded host text read/write callbacks are not exposed by
generic ACP (producer gap under `lane:reframe-0-8`); `gemini-cli.headless` and
`gemini.live` were cut in v0.8.0.

[Prepared Gemini CLI ACP example](../../crates/swallowtail-adapter-acp/examples/prepared_gemini_acp.rs)
