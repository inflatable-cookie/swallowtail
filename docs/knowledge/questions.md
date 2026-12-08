# Questions

Questions that block or shape work. Reference them by ID from lane documents and from
briefs. An answered question keeps only its pointer to where the answer lives.

An open question can own feature-matrix `evidence_pending` cells. It must name
the gate owner, state the decision tree converting each outcome into
`producer_gap` or `provider_limitation`, and list its cells, one
`- <route> <feature>` line each, after an `Evidence gate scope:` line. The
route-matrix check enforces this.

## Q-001 — Run a live HTTP MCP honouring gate on `claude-agent.acp`?

Status: answered 2026-09-26
Answer: yes, as recommended (Tom). One attempt, harness proof first, pinned
`claude-agent-acp` 0.79.0. Lane `claude-agent-acp-http-mcp-live`.
Asked: 2026-09-25

Research 351 wired five ACP routes to emit the Contract 063 consumer HTTP MCP
entry; only `opencode.acp` is live-proven (Research 349). Recommendation: yes,
first, one attempt, harness proof against the fake SDK before the live turn,
pinned `claude-agent-acp` 0.79.0 over the host's 0.63.0. Gemini second.
Copilot, Goose and Kiro held until a consumer needs them.

Live result: Research 352. The one attempt was not accepted (typed stop
`cleanup_failed`). The cell stays No.

Diagnosis: Research 355. The stop name was the gate's own classification and
the run kept no cleanup diagnostic. The gate now keeps the typed cleanup
diagnostic (class, code, adapter stage tag) and prints it, so a second
attempt — which still needs fresh operator authority — cannot lose it again.

## Q-002 — Which command validates a fresh checkout before merge?

Status: answered 2026-09-26
Answer: no separate Queue validation for now (Tom, 2026-09-28); GitHub CI
gates merges. `AGENTS.md` "Validate". Revisit through the Queue lead.
Asked: 2026-09-26

Queue does not yet run plain pre-merge validation. The command must validate a
fresh disposable checkout, install its own dependencies and exit 0 on pass.
Candidate: `effigy qa:docs && effigy qa:routes && effigy format:check`, with
package-scoped `effigy validate:focused` named per brief. Full `effigy qa`
runs the whole workspace test suite and is likely too slow per task.

## Q-004 — How should `kimi-code.local-server` qualify past `0.39.1`?

Status: retired 2026-12-08 (originally answered 2026-09-26, B, Tom).
`kimi-code.local-server` and `swallowtail-adapter-kimi` were removed in
Reframe M2b (`release-baselines/removals-0.8.0.txt`); historical evidence
remains on tag `v0.7.1` and in [Research 354](../research/354-kimi-code-local-server-2-1-1-adaptation-ruling.md).

## Q-006 — Should Cline ACP expose its advertised `session/load` operation?

Status: open
Asked: 2026-10-08
Gate owner: Tom, Swallowtail operator

Research 397 confirms that Cline advertises and implements ACP `session/load`.
The qualified Swallowtail route creates a new session and sends one bounded
prompt, but has no public load or resume mapping. This qualification preserves
that surface and adds no public operation.

Decision tree:

- If exact Cline artifact evidence shows that its advertised load cannot meet
  the `load_session` cell under the approved route, classify the cell as
  `provider_limitation` and cite that frozen evidence.
- If Cline supports the required load semantics and Swallowtail lacks the
  mapping, classify the cell as `producer_gap` and give the exact Queue lane
  key that will build it.
- Keep the cell `evidence_pending` while the gate owner has not established
  which condition applies; keep this question open until the matrix cites one
  of those outcomes.

Evidence gate scope:

- `cline.acp load_session`

<a id="q-007"></a>
## Q-007 — Does the consumed Copilot no-child original initialize stand under decision e05b517f?

Status: answered 2026-10-09
Answer: Approve (Tom). Limited archive-identity exception for this one
consumed diagnostic; see
[Consumed Initialize Archive Exception](contracts/023-harness-operation-isolation-and-native-boundary.md#consumed-initialize-archive-exception).
Asked: 2026-10-09

The brief named archive `98640ca0…`; the executed pairing is executable
`df347f…` with archive `f254651a…`. The stop-rule breach is not erased.
Future identity mismatches still stop. Initialize was not reached; startup
cause unknown. Parent 119 and the exact `1.0.80` claim are unchanged.

<a id="q-008"></a>
## Q-008 — How should the frozen Copilot host-permission runner meet the Python format check?

Status: answered 2026-11-21
Answer: neither option was taken; the runner was retired (Tom, authorised
2026-11-20 in lane `workspace-slimming-and-acp-consolidation`, Wave 1B).
Asked: 2026-10-11

`ruff format --check` at the pinned `0.14.1` would have reformatted
`scripts/copilot-acp-host-permission-proof.py`, whose live sha256 the frozen
task-173 plan, authority and fake-pass records bound. Reformatting would have
failed `check:copilot-acp-host-permission-task-173-binding`, and a successor
binding needed new operator authority. Wave 1B removed the runner and its
selectors instead, so there is no subject left to reformat, exempt or rebind.
Frozen plans, authority, fake-pass, original records and consumed guards, and
the retained research records, stay byte-for-byte unchanged. No formatting
decision was made, and no historical evidence was rewritten.

## Q-009 — How should `claude-agent.sdk` qualify past `0.3.317`?

Status: answered 2026-11-17; independent review/CI and planner merge-hold release remain.
Gate owner: maintainers for independent review/CI; planner for merge-hold release.

Tom's decision1ec44a26 v2 replaces the custom test-host ladder with trusted
disposable runners. [Original qualification](operations/claude-agent-sdk-trusted-qualification.md)
passed 200 cases across Linux x64 and Darwin arm64 for the317 control and
318/319/321/322 pairs, including the actual Rust prepared route, selected-user
no-callback control, distinct typed cancellation/deadline and actual native/root
waits. Shipped user settings remain excluded. Managed and selected-user denial
without callbacks starts at319; package/native v2 stays separate from v1.
Node22.23.2..22.23.3, older points/default, live evidence and exclusions remain
independent. No ACP, Windows, hostile sandbox or empty-descendant-tree claim
transfers. The earlier 140 observations remain component proof, not prepared
route or caller-deadline evidence.

Historical decisions, source and consumed attempts remain at the exact commits
and Nucleus proof records in the [retirement note](operations/claude-agent-sdk-prototype-retirement.md).
No recursive loader/OpenSSL/custody admission gate applies to this test procedure.

The final deadline-recipient repair adds 30 original two-turn lifecycle cases
across both platforms; see the owning qualification receipt for exact heads,
busy/refusal ordering, native waits and retained failures. Earlier component and
full-matrix observations are not relabelled as current-head evidence.

## Q-010 — How is the generic OpenAI-compatible chat route kept current?

Answered 2026-12-07 (Tom): per-endpoint scenario, like ACP descriptors. See
[Contract 029, Currentness By Tier](contracts/029-interface-version-qualification-and-compatibility.md#currentness-by-tier--2026-12-07).
