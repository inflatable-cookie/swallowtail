# Research 516: Claude Agent SDK 0.3.356 identity

On 2026-12-22 npm `latest` and Anthropic's GitHub stable release agreed on
`0.3.356`, paired with native `2.1.356`. There are 15 published SDK hops after
`0.3.337`. npm has no `0.3.338`, `0.3.342`, `0.3.343` or `0.3.344`;
the corresponding native versions are excluded on this SDK route.

The [frozen inventory](../../crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-0.3.356/README.md)
binds each complete wrapper tree to its npm tarball and each selected native
target to its exact wrapper manifest and npm archive integrity. The entering
window was qualified-only through `0.3.337`/`2.1.337`. The [original lifecycle proof](../knowledge/operations/claude-agent-sdk-trusted-qualification.md#sdk-03356-originals)
supports a compatible restricted v2 extension through `0.3.356`/`2.1.356`.
Trusted admission has a separate account-evidence gate.

## Authority

Anthropic's [October 30 Help Center update](https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan)
still places SDK use under subscription limits when signed in with a Claude
plan, and describes API credits for supported Console-key use independently.
That authority does not identify the source used by a given SDK query.
Account-managed credits are acceptable under the trusted workspace policy.

npm is the shipped-code authority. GitHub confirms publication and the native
version association. The public SDK repository does not contain the shipped
JavaScript or native source. The wrapper's root export is `sdk.mjs` at every
hop, with only Node builtins in its import closure. `stream` enters at .347 and
`stream/promises` at .354. Rotating core chunks, bridge, browser, extraction
and testing entries are outside that closure. Declarations describe the fields
the route can select or receive. Package and manifest metadata bind identity.

## Selected changes

| SDK hop | Prepared-path effect or proof boundary |
| --- | --- |
| .339 | A partially streamed failure can retain aborted text. The route consumes ordered output and a typed terminal independently. |
| .340 | Native `acceptEdits` sends `mv` to permission admission. The opt-in Bash capability does not promise that any command skips admission. The MCP peer remains the v1 SDK dependency and the selected server is external stdio. |
| .341 | Startup timeout accounting observes auth progress. Native headless account refusal is a rollout candidate. Custom header helpers and fork-specific resume changes are outside the selected options. |
| .345 | Initialization delivery for inline settings is opt-in. Restricted sends empty setting sources and no inline settings or sandbox override. The new testing export is unselected. Model selection still takes confirmed effective evidence. |
| .346 | Prompt inputs now reject control frames. The sidecar sends only user messages in its iterable and issues controls separately. The SDK session-store adapter is unselected. |
| .347 | Shell syntax can require `canUseTool` where native previously auto-admitted it. Explicit Bash remains permission-mediated when requested. MCP task, rewind and transcript-reader changes are outside this proof. |
| .348 | The CLI announces a Claude plan to Console-key resume refusal. The SDK adds usage-limit retry metadata on an unattended mode the sidecar does not set. Neither gives the host an auth-continuity receipt. |
| .349 | SDK copies query options at launch and fixes early interrupt/close with initialize delivery. The sidecar supplies the complete options before query construction. Runtime permission, stdio MCP and cancellation still need originals. |
| .350 | No separately documented SDK change. Native changes, so the selected route still needs original proof. |
| .351 | No separately documented SDK change. Its native and wrapper bytes change and need original proof. |
| .352 | Unknown plan tier on a subscription login is relabelled. `subscriptionType` remains an optional label. Resume-history recovery and empty-message and MCP handling are native-selected behavior or provider-internal changes. |
| .353 | Native interruption and fallback-result fixes can affect terminals and continuation. HTTP and in-process dynamic MCP changes, hooks and auto mode are outside the selected route. |
| .354 | Core package tree expands. Background-task output-file cleanup, structured output, subagents and forks are outside the selected route. Ordinary nonpersistent close remains in the original proof. |
| .355 | No separately documented SDK change. Native and wrapper bytes change. |
| .356 | No separately documented SDK change. Native and wrapper bytes change. The account evidence surface below still has the same limits. |

The selected restricted proof covers exact versions, model/tool/mode admission,
permissions before effect, managed and user settings, declared stdio MCP,
continued output and usage, typed failure, cancellation, deadline recipient
reuse and joined teardown. The procedure uses pinned Node 22.23.3 and owned
loopback peers on disposable Linux x64 and Darwin arm64. The proof does not
transfer registered-tool live evidence or widen the Node, source, or wire axes.

## Account evidence on the prepared path

The exact wrappers for .341, .348 and .356 construct streaming JSON input
and output and pass the resume ID as a native argument. This establishes
the SDK launch shape. The [2.1.341 rollout](https://github.com/anthropics/claude-code/releases/tag/v2.1.341)
and [2.1.348 plan-to-key refusal](https://github.com/anthropics/claude-code/releases/tag/v2.1.348)
describe `claude -p` and do not specify effective enforcement on the SDK path.

Byte inspection found Anthropic's documented history-refusal and sign-in
refusal text in all six matching native payloads. Each archive integrity and
payload size and digest matched the frozen platform row. The presence of
messages establishes that the binaries carry those messages. Activation,
request ordering on refusal, and account equality remain unobserved.
[Claude Code error reference](https://code.claude.com/docs/en/errors)

In the final exact-head run
[51195096968](https://github.com/inflatable-cookie/swallowtail/actions/runs/51195096968)
at checkout `f5b4d6fd2be02322471a19a81e6332ff97981450`, both the
[Linux x64 job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51195096968/job/158123719749)
(artifact `17605896135`) and the
[Darwin arm64 job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51195096968/job/158123719397)
(artifact `17608223942`) opened a retained synthetic transcript on `.341`,
`.348` and `.356` with zero failures. On both platforms the owned peer
recorded zero model requests during resume open (`open=0`), one seed request
(`seed=1`), and after turn submission one resumed request containing both
fixture history and the new prompt (`turn=1`). The native process received a
user frame before its `system/init` with the dummy API-key source on both
platforms (`nativeInitBeforePromptFrame: false`). The adapter returned
`resume_account_mismatch` from first-turn readiness, and the test joined both
processes. The same dummy key was configured on seed and resume. This
exercises dispatch and the adapter's negative source check; it is not a real
account transition, provides no pre-dispatch guarantee, and does not activate
trusted admission. A provider-backed transition over the same path remains
unobserved.

Earlier receipts are retained separately in the
[qualification receipt](../knowledge/operations/claude-agent-sdk-trusted-qualification.json):
the earlier [Linux job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51190327382/job/158107448737)
(artifact `17602433050`, checkout `eb6ac4ae537afe13c804cfd13c0f46fdb7118dcc`)
observed the same passing frame, peer request, refusal, and wait results, while
the earlier [Darwin job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51188122314/job/158099867916)
(artifact `17603159641`, checkout `ed503872a6a1c88cbf455ef417d34875d045deea`)
retained the frame, typed refusal, and wait observations but failed its
split-argument assertion (`--resume=<id>`) and lacked peer request counts.

| Required observation | What the SDK provides |
| --- | --- |
| Positive effective plan source before prompt | `accountInfo()` still returns the account in the initialization promise. `AccountInfo` has the same six optional fields as .337. The .352 text change can help explain a label, but the declaration does not bind it to the serving authentication path. Experimental `get_usage` projects usage and plan metadata without that request binding. |
| Account equality on resume before history or prompt dispatch | `resume` selects a transcript. The exact wrapper launch does not return an authenticated account match or a guarantee that the headless guard ran. An unchanged fixture account cannot test refusal of a different source. |
| Invalidation within a turn or retry | `auth_status` is a progress/error event and the wrapper uses it for startup timeout accounting. Re-reading `accountInfo()` returns the same snapshot. Retry metadata concerns the retry or usage-limit wait, with no effective account binding or fail-closed invalidation contract. |

An offline peer can show the frames, ordered dispatch, and cleanup it
observes. Without a supported offline source for provider-backed equality,
it cannot establish a real plan-to-plan or plan-to-Console transition or
whether the native guard would block it before a model request. The trusted
workspace lane owns obtaining a supported positive plan-source signal and
proving pre-dispatch continuity and intra-turn invalidation. Admission stays
closed under the [trusted workspace policy](../knowledge/operations/claude-agent-sdk-trusted-workspace.md#host-selected-claude-plan-policy).
The [prepared-launch baseline](./514-claude-agent-sdk-trusted-subscription-preflight-classifier.md#prepared-launch-evidence-task-445)
retains the earlier synthetic controls and their limitations.

## Sources

- [Official npm package metadata](https://registry.npmjs.org/@anthropic-ai/claude-agent-sdk)
- [Anthropic SDK releases](https://github.com/anthropics/claude-agent-sdk-typescript/releases)
- [Contract 029](../knowledge/contracts/029-interface-version-qualification-and-compatibility.md)
