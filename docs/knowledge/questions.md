# Questions

Questions that block or shape work. Reference them by ID from lane documents and from
briefs. An answered question keeps only its pointer to where the answer lives.

An open question can own feature-matrix `evidence_pending` cells. It must name
the gate owner, state the decision tree converting each outcome into
`producer_gap` or `provider_limitation`, and list its cells, one
`- <route> <feature>` line each, after an `Evidence gate scope:` line. The
route-matrix check enforces this.

## Q-001 — Run a live HTTP MCP honouring gate on `claude-agent.acp`?

Status: retired 2026-12-08 (M2c)
Answer: retired with the specialised guarded `claude-agent.acp` route in
`lane:reframe-0-8` (swallowtail#324). The narrower generic ACP descriptor in
`swallowtail-adapter-acp` emits streamable-HTTP MCP without claiming live
honouring (`client_mcp_servers=No`). Historical live observations remain in
Research 352, 355, 361, 364, 492, and 494.

## Q-002 — Which command validates a fresh checkout before merge?

Answered: see [merge validation](../../AGENTS.md#validate).

## Q-004 — How should `kimi-code.local-server` qualify past `0.39.1`?

Status: retired 2026-12-08 (originally answered 2026-09-26, B, Tom).
`kimi-code.local-server` and `swallowtail-adapter-kimi` were removed in
Reframe M2b (`release-baselines/removals-0.8.0.txt`); historical evidence
remains on tag `v0.7.1` and in [Research 354](../research/354-kimi-code-local-server-2-1-1-adaptation-ruling.md).

## Q-006 — Should Cline ACP expose its advertised `session/load` operation?

Answered: see [Cline route and feature matrix](../guides/provider-route-matrix.md#installed-harnesses).

<a id="q-007"></a>
## Q-007 — Does the consumed Copilot no-child original initialize stand under decision e05b517f?

Answered: see [consumed initialize archive exception](https://github.com/inflatable-cookie/swallowtail/blob/v0.7.1/docs/knowledge/contracts/023-harness-operation-isolation-and-native-boundary.md#consumed-initialize-archive-exception).

<a id="q-008"></a>
## Q-008 — How should the frozen Copilot host-permission runner meet the Python format check?

Answered: see [runner retirement decision](https://github.com/inflatable-cookie/swallowtail/blob/v0.8.0/docs/knowledge/questions.md#q-008).

## Q-009 — How should `claude-agent.sdk` qualify past `0.3.317`?

Answered: see [trusted qualification](operations/claude-agent-sdk-trusted-qualification.md).

## Q-010 — How is the generic OpenAI-compatible chat route kept current?

Answered 2026-12-07 (Tom): per-endpoint scenario, like ACP descriptors. See
[Contract 029, Currentness By Tier](contracts/029-interface-version-qualification-and-compatibility.md#currentness-by-tier--2026-12-07).
