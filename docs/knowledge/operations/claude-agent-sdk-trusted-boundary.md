# Claude SDK trusted boundary proof

Offline integration evidence for the
[trusted workspace contract](claude-agent-sdk-trusted-workspace.md), task 439.
Exact pair: SDK `0.3.337` / native `2.1.337`, bound by the
[frozen identity](../../../crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-0.3.337/identity.json).
The `0.3.317` workspace control keeps its own fixture and assertions.
Defaults, the restricted route and support claims are unchanged.

## Candidate

- **Projection.** The host copies `CLAUDE.md`, its in-root imports and named
  passive skills into a new directory outside the project. In-root links
  become regular files. The source is only read.
- **Refusals.** Escaping links, hard links, unsupported imports, skill scripts,
  shell or substitution syntax, and frontmatter beyond `name` and
  `description` stop the projection before its first write.
- **Discovery.** The projection is the native cwd, with
  `settingSources: ["project"]`, one named skill, exact `claudeMdExcludes` for
  ancestors and user files, `disableSkillShellExecution` and strict MCP.
- **Gate.** An SDK `PreToolUse` hook with `onFailure: "block"` sees every call.
  It allows the admitted skill and unchanged admitted files, sends Bash to
  `canUseTool`, and denies everything else.
- **Bash.** The callback is bound to the call the hook saw. One host decision
  covers one exact command. A replay is denied.

## Observations

Owned fakes run first. Their discovery and permission rules are assumptions,
labelled `simulated`. Original results come from requests that reached the
owned endpoint, host callbacks and effect files. The
[SDK workflow](https://github.com/inflatable-cookie/swallowtail/actions/workflows/sdk240-trusted-native.yml)
stores both in the `boundary` section of `result.json`.

All 11 original cases passed on Linux x64 and Darwin arm64 at checkout
`6c156c1a976544214288252a5cea63cb59d990b2`, with clean native exits
([run](https://github.com/inflatable-cookie/swallowtail/actions/runs/51146748534)).
Its restricted case started from the projection. That case now starts from the
raw project and requires an empty tool list.
The [paired #439 receipts](claude-agent-sdk-trusted-boundary-439.json) preserve
the sanitized observations from
[run 51168588169](https://github.com/inflatable-cookie/swallowtail/actions/runs/51168588169)
at checkout `3033fafbbf928cdd0cae383efc2d2381421a67d9`. Both archive SHA-256
digests matched the forge metadata. Both original `0.3.337` controls started
from the raw project, advertised an empty tool inventory, showed no selected
contents, recorded no effects and exited cleanly. The separate
`0.3.317` / `2.1.317` control had an empty tool inventory and no project,
skill or reference content at its endpoint on either platform.

| Case | Original pair result |
| --- | --- |
| Allow | Project instruction, skill body and reference reached the endpoint. The outside read failed. Bash ran once after approval, and its replay was denied. |
| Deny | Same discovery. Bash failed and left no marker. |
| Retargeted | Source links changed after admission had no effect. A link planted in the projection was denied. |
| Gate throws or hangs | Skill, both reads and Bash were all blocked. |
| Callback only | Skill and pre-approved Read never reached `canUseTool`. The outside file's content reached the endpoint. |
| Separate `projectConfigRoot` | Skill and reference loaded. The projected `CLAUDE.md` did not. |
| Raw project, open | The parent instruction loaded. Project hook, MCP server, skill shell and Bash all ran with no host callback. |
| Raw project, settings only | Skill shell and MCP stayed off. The project hook and Bash still ran with no callback. |
| Raw project, gated | Skill shell and Bash were stopped. The project hook still ran. |
| Raw project, restricted | No instruction, skill or tool was advertised. The project and user hooks, MCP server and skill shell did not run. |

Parent, user, local and sibling decoys were absent from every projected case.

## Limits that block enablement

- `canUseTool` is not a boundary for auto-allowed tools. Without the blocking
  hook, launch must fail closed.
- The gate does not cover settings hooks. The project's own settings must stay
  out of the native configuration root.
- The gate checks a file before native opens it. The host must keep the
  projection immutable between those steps.
- Approval authorizes a Bash command; it does not confine it. A process
  sandbox is still required.
- `InstructionsLoaded` cannot attest what loaded. Delivery varied between
  cases and runs on both platforms while the instruction loaded every time.
  The receipt records it without requiring it.
- `initializationResult` listed a skill outside the `skills` option.
- Managed settings and hooks, resume, subagents, streaming edits and other
  tools were not exercised.

The fixture pins these limitations as exact expectations. A changed result
fails the proof. Candidate requirements are checked separately, so an edited
expectation cannot admit a leak.

## Leased checkout experiment

The #449 fixture uses one session from the isolated projection. It requires
the instruction, passive skill and a Read of the skill's relative reference
before the scripted endpoint requests host work. The blocking hook admits
only projected Skill and Read requests and the named tools on the explicit
stdio server. It checks the reference against the projection’s admitted files.
Native process, edit and shell tools are absent from the advertised inventory.
The synthetic project's hooks, settings and MCP decoy are present in the
lease. The projection admits only instructions and passive skill files.

The stdio host owns a distinct, committed synthetic Git checkout. It reads a
single fixed fixture file and takes an immutable snapshot before the
simulated approval decision. The grant covers one request, exact content and
the captured file identity. A second check after the decision precedes
atomic replacement. The approval record and pending observation precede
the effect record. The endpoint requires a draft, a revision that retains it,
and a result from the fixed `check-draft` CLI. Replays, a wrong lease, an
out-of-lease path, a symlink retarget, a stale decision and denial
leave the last revision in place.

The fake uses the same host and carrier and simulates native discovery and
hook delivery. The hosted workflow runs the same sequence with the frozen
original pair against an owned, scripted loopback endpoint. Host approval,
stale decisions and retargeting are scripted in both modes. The host holds
exclusive control of the checkout during each
synchronous commit and keeps the projection immutable during native reads.
The host fixes the CLI path, arguments and cwd. The conclusions apply to the
fixture and pinned artifacts.

In the first [Linux original job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51181982795/job/158078562181),
the endpoint sent a relative file path and native presented an absolute path
to the hook. The session completed the host sequence and exited cleanly.
The receipt check failed because it expected the fake's relative hook input.
Artifact `17600980069` matched archive SHA-256
`bb803c4f0e319f589a5398ff0ffa41fd59a33c19ce31c2e82947e0d547675ad0`.
The revised assertion requires the exact projected file in either form
and pins the input form per execution mode.

### Host-approved reference reads

The #452 extension preserves the linked skill's text in the projection.
The scripted endpoint invokes the same discovered skill and checks for its
literal links in the request context before it asks for host reads. The
local reference still works through native Read. Native
Read refuses the source guide and the projected configuration path. In the
source checkout, `.claude/skills/<name>` links to `system/skills/<name>`.
Lexical resolution from the copied skill would put `../../tool-config.json`
under `.claude`. The fixture puts a decoy at that location in the lease and
checks that the projection omits it. From the canonical source skill the
same spelling selects `system/tool-config.json`.

The explicit stdio carrier adds one read-only fixture operation. The host
selects the exact request, link spelling and root-relative file independent
of the skill body. It resolves the selected local reference,
`../other-skill/SKILL.md`, `../../../docs/guide.md`,
`../../../docs/widgets.md#section` and `../../tool-config.json` from
`system/skills/<name>`. The host records `section` separately and reads the
whole `docs/widgets.md` file. The receipt checks the selected path, one-use
approval and the delivery digest. The endpoint checks the exact returned
text. The sibling skill is returned as file content while discovery still
lists only the original skill. The configuration is returned as JSON text
through the read operation.

The host refuses unlisted or mismatched paths, a traversal outside the root,
an absolute path in another checkout, linked files and directories,
hardlinks and oversized files. A retarget after approval, stale approval,
cancellation, denial and replay return a reason without file content. The
host checks the root and file identities, bounds the descriptor read and
checks the path and file again before releasing bytes. The fixture owns its
checkout during the synchronous read. Concurrent hostile replacement of
ancestor directories would require descriptor-relative lookup that binds
each component to the leased root.

The owned fake exercises simulated discovery. The frozen original uses
the same scripted endpoint through the existing disposable hosted
loopback workflow. The script supplies the native requests and the host
injects the approval decisions and adverse cases. These receipts cover
transport and byte delivery for the exercised requests. They supply no
evidence of autonomous invocation.

The [first Linux original job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51195330584/job/158124514363)
delivered the approved reference texts and refusal reasons. Its receipt
check looked for the skill body only in the `Skill` tool result. The revised
check uses the full early request context and checks the projection's bytes
separately.

### Interrupt with a pending lease edit

The #459 fixture keeps the approved draft and revision and the one fixed CLI
invocation in a successful first turn. A second turn requests one edit through
the same stdio host. The blocking hook admits the exact synthetic edit in
that turn. The host records the lease, fixture turn, tool use ID, MCP request
ID and approval generation with the proposed text and captured file identity.
The edit waits for an answer over an owned loopback connection. A pending
message synchronizes the driver with the outstanding approval.

The driver waits for the host to acknowledge revocation before calling
`Query.interrupt()`. Revocation clears the pending action and advances its
generation. The driver submits a late allow, repeats it, then tries it with
a different tool use ID. The host rejects each answer and verifies that the
captured file identity and contents still match. The journal requires exactly
the first turn's replacements and CLI invocation. The checkout still contains
the approved revision.

The receipt separates the SDK call, matching original stdio control request
and response, SDK acknowledgement, and second-turn result. An explicit
MCP `notifications/cancelled` records the request ID and whether the host
call was still active. The driver allows a bounded acknowledgement window
before releasing the revoked call. A byte relay connects native stdio to a
lease host owned by the driver. The driver observes the relay disconnect,
closes the host input, and waits for the host to finish its work and exit.
It waits separately for the native peer. A native exit with code 1 is
accepted only with the matching interrupt acknowledgement and
`error_during_execution` result. The host must exit cleanly.

The owned fakes send a matching MCP cancellation during the call, after it
settles, and omit it entirely. For the first two cases, the fake sends a
ping after the notification and waits for the host's reply on the same
stdio stream. That reply establishes delivery independently of traffic on
the approval connection. Local revocation preserves the draft and CLI record
in all three cases.
Original propagation requires evidence from the frozen SDK `0.3.337` /
native `2.1.337` pair in the hosted loopback workflow. An acknowledged
original interrupt with no matching notification establishes SDK interrupt
and local revocation for the observed call. A notification after the host
call settled proves delivery of the notification without demonstrating
cancellation of outstanding host work. The host revokes its own approval
authority before asking the SDK to interrupt.

The first [Linux](https://github.com/inflatable-cookie/swallowtail/actions/runs/51217307970/job/158198382005)
and [Darwin](https://github.com/inflatable-cookie/swallowtail/actions/runs/51217307970/job/158198381375)
original jobs at checkout `f25458a8e437df6ac98a9904ca4212c501faf774` recorded
the SDK's successful interrupt response, an `error_during_execution` terminal,
and an MCP cancellation for request 30 after the host journaled the refusal.
The approved draft and single CLI invocation were preserved on both
platforms. Both jobs failed their clean native exit assertion and had no
host EOF or join record. The archive hashes matched forge metadata.

| Platform | Archive ID | Archive SHA-256 | `result.json` SHA-256 |
| --- | --- | --- | --- |
| Linux x64 | `17614277621` | `63df7e75b45706de6281e1b2a3ac5dfd2b80ee5ec2c1214a698033c10c4c7138` | `51c880b4adf009732f21870f4a86c1bb99989fa60f6eb3d9187fcd3c43dbb1cc` |
| Darwin arm64 | `17614922274` | `8f4db75765f258d38c085dd4e5f4498514bef7d18768f083332c2cdd4317bc25` | `0b9ddda7b5fe24ca5b385a50ad3ce63159603f359d3df969ce06897fd960cf1e` |

The [next Ubuntu job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51219741676/job/158206543877)
at checkout `23c86a15929ff81db5d4c16ac57f9d295c4da841` stopped in the owned
fake. It observed the notification after the refusal because writing to
stdio could race with settling approval on loopback. It did not reach the
original SDK step.

### Prepared Rust route interrupt

Task 460 exercises the prepared `claude-agent.sdk` facade against a scripted
sidecar peer, the real stdio courier and the real host bridge. A pending
`canUseTool` request exposes the active runtime turn, a callback ID, a provider
request reference and the carrier tool name. The registered action's
arguments and MCP request ID arrive separately at the bridge. The dispatcher
sees the validated arguments, the typed call ID and the lease binding. That
binding's turn is derived from session open and is identical across both
runtime turns in the proof. The fixture's explicit sequencing supplies the
association between these observations.

At interrupt claim, the adapter closes the turn's callback exchange and sends
the turn-targeted interrupt, then denies its unanswered sidecar callbacks.
The peer holds the terminal until the test checks that wrong-turn, late and
repeated approvals have produced no allow. A decision already claimed before
interrupt may have reached the provider. This check covers pending callbacks.

For an action already in the dispatcher but waiting to apply its synthetic
effect, the host fixture revokes its decision before interrupt. A pending
receipt synchronizes the test with dispatch. The peer acknowledges interrupt
and reports the cancelled terminal with the session lease still open. During
the next turn the host rejects old, repeated and wrong-turn grants. The old
MCP ID receives only the refusal, and replaying it fails before dispatch. One
fresh approval produces the next turn's sole effect and its own MCP result.
Final close joins the courier and releases the listener and lease within the
test bound. The fixture reports root-only completion for the sidecar process.

The host prevents the old effect with or without a delayed MCP cancellation
record. The delayed record is sent after both calls have settled. The current
courier rejects `notifications/cancelled` and exits, so the record supplies
no active-call revocation. The no-revocation control shows the gap directly.
The dispatcher's cancellation observation stays clear after the turn
interrupt and terminal. The old call can still produce an effect and a
successful reply on its original MCP ID while the next turn is active. That
reply never acquires the next call's ID.

Trusted activation needs a host-verifiable association from each registered
call to the live runtime turn on its lease, with one-use approval bound to
that call and action. Turn interrupt and terminal must revoke that authority
before later effect or successful result delivery, independent of provider
notification. A cooperative host must enforce the check at the effect
boundary. An action already applied cannot be undone by interrupt. This
proof supplies no native notification or propagation claim.

### Tool-call identity across the hook and stdio boundary

Task 462 closes the correlation question exposed by #460 before modifying the
prepared bridge. Under the supported SDK `0.3.337` declarations (`PreToolUse`,
`CanUseTool`, `McpStdioServerConfig`) and MCP `2025-11-25` `tools/call`, no
declared carrier field binds a hook or permission request to one specific
`tools/call` on a session-lived stdio server:

- `PreToolUse` and `CanUseTool` receive the model/endpoint-authored
  `tool_use_id`/`toolUseID` and the SDK `control_request.request_id`, never
  the MCP `tools/call` JSON-RPC `id`.
- `McpStdioServerConfig` and MCP `2025-11-25` `tools/call` declare no
  host-verifiable correlation field on `params` or `params._meta`.
- In #459, `turn: "interrupt-turn"` and `toolCall: "lease-interrupt-edit"`
  were host-synthesized from the model-authored `arguments.request` value,
  not independently verified carrier evidence.

The extended #459 isolated leased fixture adds two consecutive correlation
turns before the interrupt turn. Both turns request `mcp__lease__replace_file`
with identical arguments. The fixture separates synthetic IDs
(`endpoint_tool_use_id`, `arguments.request`, `arguments.lease`,
`host_turn_label`, `host_generation`) from independently verified carrier
evidence, and records sanitized `PreToolUse` event keys, native
`control_request` keys (when running the frozen original pair), and stdio
`tools/call` envelope, `params`, and `_meta` keys with hashed non-argument
digest checks against observed hook `tool_use_id` and SDK `request_id`.
The raw receipt records echo paths and `registeredHostAdmission: false`.
The older `hasHostVerifiableCarrierIdentity` and `independentlyVerifiedCarrier`
fields in the archived #462 receipts mean only that an echoed value matched.

**Observed native frames (Linux x64).** The hosted
[Linux original job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51235868060/job/158260595116)
at checkout `77a4b22933c4a31ef5e7ddfc47c5d73cf9b8775f` (artifact `17622343994`,
archive SHA-256
`691dcb21f27e9d78c85b04b28cdb68e9f6b9ff2e5e9ded2c38ec76471fdc3545`,
`result.json` SHA-256
`ab157911ddc5a110b643b19e7886f18febc3b77b4adf080b00490bfab3eea869`) falsified
the absent-carrier assumption on frozen `0.3.337` / `2.1.337`:

- On all three correlation stdio `tools/call` frames, frozen native `2.1.337`
  sent `params._meta` with keys `["claudecode/toolUseId", "progressToken"]`.
  `_meta["claudecode/toolUseId"]` matched the exact `tool_use_id` observed in
  `PreToolUse` and `control_request` (`hook_callback`), while
  `control_request.request_id` never appeared on stdio.
- `_meta["claudecode/toolUseId"]` is **undocumented native metadata** (not
  declared in SDK `0.3.337` or MCP `2025-11-25`) carrying the
  model/endpoint-authored `tool_use_id` outside `params.arguments`. A host
  relying on it can preserve strict `additionalProperties: false` product
  schemas without disclosing a bearer, provided it pins the behavior to
  observed native versions, enforces per-session `tool_use_id` uniqueness at
  hook/permission admission (rejecting duplicates before admission), binds
  `(lease, turn, toolName, canonicalInputDigest, one-use state)`, and fails
  closed whenever `_meta["claudecode/toolUseId"]` is absent.
- The owned fake simulates standard MCP `2025-11-25` without
  `_meta["claudecode/toolUseId"]` as the executable negative control
  (`missing_carrier_identity`, effect-free). On native `2.1.337`, the fixture
  pins `_meta.claudecode/toolUseId` presence and refuses the unbound raw
  probes effect-free (`unverified_native_meta_probe`).

The [Linux x64 job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51237777736/job/158266557812)
and [Darwin arm64 job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51237777736/job/158266558979)
both passed at `9b910750c930d592d1f108e2910073ba6a3a02d7`. Both captured the
tool-use ID echo and the strict-schema violation from `updatedInput`.
The downloaded archives matched the forge hashes.

| Platform | Archive ID | Archive SHA-256 | `result.json` SHA-256 | Native lease `stdout.json` SHA-256 |
| --- | --- | --- | --- | --- |
| Linux x64 | `17623906560` | `7dd16ee3efee4c15ca4bfe85b576f2bad5a6954ce2cdbc543b6ce4cbf6a0434d` | `cadf00c01bc82ea044e43a0aa9203f8f5504b74a7a638e68f8e3c7bf8385901e` | `2749f279d34cd307a2354ec7d745b9a4c5a5a2ebfc68592da620a68fea535e27` |
| Darwin arm64 | `17624731260` | `b3372a639bfbe397455e9878145a391f7b6e2f57ed760e78de69a75c0aeba0b5` | `f40505e4e8e97cdd4951925d241fe4e8cfffbe366f3f5b6e3b0a76a76a830b44` | `d635061f02f7f6a238de13523c09edaca606fe57a2557060a3e36a7bf51325b6` |

**Hook `updatedInput` assessment.** In the same Linux original job, frozen
native `2.1.337` forwarded the non-reserved `hostCorrelationProbe` key from
`PreToolUse.hookSpecificOutput.updatedInput` into stdio `tools/call`
`params.arguments` with the exact host-minted nonce
(`outcome: "forwarded_mutating_arguments"`, `extraKeyPresent: true`,
`probeNonceMatched: true`, `violatedStrictSchema: true`, refused effect-free
as `schema_altered_by_hook_transform`). Without carrier-side stripping,
`updatedInput` mutates strict `additionalProperties: false` product schemas on
the wire and remains subject to native `2.1.300+` reserved-key refusal. A
carrier-side strip of a non-reserved key preserves the strict product schema
on the host side (exercised end-to-end in the simulated verifier below),
subject to non-disclosure of `updatedInput` to the model.

**Simulated private verifier.** Kept separate from session/native observations
under `correlation.simulatedVerifier` (`provenance: "simulated-adverse"`), a
private verifier binds each host-minted one-use non-bearer handle to the
lease, tool name, canonical argument digest, and observed hook ID, and rejects
duplicate `hookToolUseId` registrations within a session. It never relies on
arrival order, current turn, argument equality, model-authored IDs alone, or
bearer disclosure; turn transition or interrupt acts only as an explicit
revocation input on prior bindings, never as the identity signal. On a
dedicated `correlation-target.txt`, it refuses missing identity, a
model-authored `tool_use_id` alone (rejected by the verifier's own binding
table as `unknown_carrier_identity`), a delayed revoked request arriving
during an identical consecutive turn, conflicting arguments, tool name, or
hook ID, and post-consume replay—all effect-free—while admitting one fresh
control and one simulated hook-transform strip-and-verify control.

**Scope.** Local validation runs owned fakes only. Frozen original `0.3.337` /
`2.1.337` observations run through the existing hosted disposable loopback
workflow (`sdk240-trusted-native.yml`). This fixture also runs the #449,
#452 and #459 lease, reference, and pending-interrupt checks.

### One-use approval on the isolated lease host

Task 463 adds `replace_approved`, a private fixture operation on a separate
synthetic file. The SDK driver's blocking `PreToolUse` hook registers an
admission over IPC inherited by the lease host. The SDK process and its
stdio relay receive only the MCP route. The host binds the hook admission to
the session, lease, host turn generation, tool, canonical arguments, and
file snapshot. On a strict stdio call, `_meta["claudecode/toolUseId"]` selects
the admission. Only a fresh decision for the host's exact pending scope,
including the MCP request ID, can approve the effect. The hook sends no
`updatedInput` on this path and the tool schema carries no approval material.

The SDK hook session ID must match the SDK's session initialization. Turn
provenance comes from the owned script. The driver opens one generation
before yielding its prompt and waits for the SDK terminal before closing it
and opening the successor. Each prompt has a distinct expected hook ID
that the loopback endpoint emits for that prompt. The hook requires that ID
in both callback fields. This schedule supplies the turn association that
the SDK hook API lacks. A general endpoint can author the echoed ID, so the
experiment does not establish independent turn provenance for an arbitrary
endpoint or an overlapping turn.

The host retains admitted IDs for the session, including after expiry. At
16 admissions it refuses new entries. Expiry, cancellation, interrupt,
terminal, and control channel closure revoke outstanding authority. The
host consumes an allow before rechecking the snapshot, writing the effect,
and handing the result to stdio in one synchronous callback. A revocation
handled first prevents both the effect and the success reply. It cannot
undo an effect and reply that the host has already committed to stdio.

The scripted endpoint requests identical inputs on two successive turns.
The driver approves the first pending call and denies the second, and the
receipt requires each result under its own endpoint tool-use ID. The local
fake also drives delayed, replayed, malformed, cancelled, stale, expired,
and unregistered calls through the same host and checks that they have no
effects. Those adverse cases have separate provenance. Missing metadata,
hook registration, or a matching result cannot qualify the native case.

The paired #463 hosted [Linux x64 job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51244712330/job/158289377106)
and [Darwin arm64 job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51244712330/job/158289377500)
both passed at checkout `67287d3563f2c9d5d99dc7ad0c0d5bdb688cea57` with zero
failures. Both archive SHA-256 digests matched the forge metadata.

| Platform | Archive ID | Archive SHA-256 | `result.json` SHA-256 | Native lease `stdout.json` SHA-256 |
| --- | --- | --- | --- | --- |
| Linux x64 | `17626890223` | `41ef318f3d7eef1e7a9dffd9a66171feefc224125de8a1596cd92b93fd530401` | `435b3c508af0f0696aedb9052cc8ddc18457e8d508d21450544bc76108a4a508` | `64a4d83ce45b0c273dde37c5ebc16f5c2cea3dab5956d42f4dda5247e5df10bf` |
| Darwin arm64 | `17625179550` | `38ce0967c2ef2bb75c94e3384fd717b3101e84d862801cdfb3a0bcf76b2d859d` | `acb826b3c4f2d7f0dbda073b3e2577db16103952afa4034989ae86be21d254b3` | `2482a03c6d8008f0392428556fed56defea8cfae28ec3de64a3a12f0714a3050` |

### One-prompt-per-query turn isolation with native resume

Task 464 resolves #463's scripted turn provenance in a separate isolated
experiment (`scripts/claude-agent-sdk-trusted-turn-isolation*`) while keeping
the existing single-query lease controls intact. It uses the same exclusive
committed synthetic checkout, immutable projection, and pinned SDK `0.3.337` /
native `2.1.337` pair, with explicit session persistence (`persistSession: true`)
under the isolated `CLAUDE_CONFIG_DIR`.

Each user prompt runs in its own single-prompt SDK `query()` bound to an
immutable host generation:

- **No preannounced hook IDs or active-turn lookup.** The host mints a
  monotonic generation number before opening each query. That generation is
  captured immutably in the query's `PreToolUse` hook closure and enforced
  server-side on a dedicated per-generation private control channel and a
  fresh per-generation stdio MCP carrier.
- **Revoke and join before opening the successor.** Before generation `g + 1`
  can open, the host revokes generation `g`, destroys its private control and
  stdio sockets, closes its listeners, and waits for generation `g`'s native
  peer exit and host join record. Attempting to open a successor while a
  predecessor is active fails with `predecessor_active`.
- **Native conversation resume only.** Generation 1 seeds the session with
  `persistSession: true` and no `--resume` flag. Successor generations pass
  `persistSession: true` and `resume: sessionId` (verified on native spawn
  arguments) with only the new prompt and no manual history replay. Both
  `system/init` and `result` must keep the exact same session identity.
- **Preserved #463 approval invariants.** One-use host approvals remain bound
  to `(session, generation, lease, tool, hookId, rpcId, inputDigest,
  snapshotDigest)` with strict `additionalProperties: false` schemas, no
  authority through metadata, and session-lifetime `hookId` tombstones
  (capacity 16) for cross-generation replay resistance.

The isolated sequence exercises an approved draft (generation 1), a fresh
approved revision via resumed context (generation 2, verifying the owned
endpoint sees prior context once and the new prompt), a resumed denial
(generation 3), a resumed cross-generation reused-ID refusal (generation 4),
and a missing-resume-state probe (generation 5, failing safely with zero
endpoint requests and zero effects). While generation 2 is open, the driver
also probes generation 1's retained hook closure and closed control/stdio
ports (`staleFirstGenChecks`, labelled `simulated-adverse`). In owned-fake
mode, a separate `simulated-adverse` suite exercises predecessor-active
refusal, stale stdio destruction on revocation, cross-generation consumed and
revoked replays, malformed metadata/arguments, cancellation, stale decisions,
changed root (before admission and while pending), changed snapshot, and
table exhaustion against the real host process.

- **Costs.** Each user prompt incurs one native CLI process spawn/teardown,
  one fresh stdio MCP server initialize/`tools/list` handshake, and disk I/O
  for reading and appending persisted session state.
- **Persistence requirements.** Native resume requires `persistSession: true`
  with a writable isolated `CLAUDE_CONFIG_DIR` retained across turns of the
  same session (`projects/` and `sessions/`). Deleting or omitting that state
  causes resume to fail closed rather than silently starting a new session.
- **Cleanup.** Each generation revokes authority, closes its private control
  and stdio servers, and joins its native peer before opening the next
  generation. After the final generation and host shutdown, the driver deletes
  the persisted session directories under `CLAUDE_CONFIG_DIR` and verifies
  zero remaining session files.
- **Limits.** This is an isolated feasibility test only: it makes no change
  to prepared defaults, public API, or the account gate. Dummy-key resume
  does not establish account continuity. The host still depends on frozen
  native `2.1.337` echoing `tool_use_id` in undocumented
  `_meta["claudecode/toolUseId"]` to select a registered admission, and host
  approval decisions remain simulated. Original `0.3.337` / `2.1.337`
  observations run only through the existing disposable hosted loopback
  workflow (`sdk240-trusted-native.yml`).

### Incremental text and tool progress on isolated turns

Task 468 adds a separate run of the #464 fixture with
`includePartialMessages: true` on its private SDK queries. The loopback peer
flushes the first text delta of the draft, resumed revision, and resumed
denial, then holds the rest of that response for up to eight seconds. The
peer releases the remaining frames only after the display projection
acknowledges the first delta or the gate expires. Qualification requires a
successful acknowledgement in each turn. The rest of the stream supplies
another text fragment, a tool identity with fragmented input, and distinct
text after the tool result.

The receipt records SDK observations and host journal entries in arrival
order. SDK partial events supply assistant text and tool identity. The host
supplies the pending approval, decision, effect or refusal. The SDK user
message supplies the correlated tool result, and the SDK result owns turn
terminal. A denied call still has an SDK tool result and a terminal, with
no host effect. The display accepts text only from active, top-level partial
messages in its bound query and ignores complete assistant snapshots for
display. Exact per-turn text digests and byte counts detect duplicate
snapshots, missing fragments and replayed text on resume. The receipt keeps
tool arguments, tool result content, and reasoning out of the display trace.

Owned-fake cases exercise resumed and cancelled generations, repeated and
foreign frames, hidden reasoning, and truncation at a valid UTF-8 boundary.
Those cases supply fixture evidence only. The frozen originals run through
the existing disposable hosted loopback workflow after the owned fake and
the unmodified #464 controls.

The [Linux x64 original job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51267899173/job/158365381707)
passed at checkout `bf6731b0b0248846a9e6a19503db61ca069e728e` with SDK
`0.3.337` and native `2.1.337`. All three first-text gates released.
Each opening text block produced two visible deltas and a complete assistant
snapshot before the tool identity. The two approved calls produced one
effect each. The denied call produced a host refusal and an SDK error tool
result. The two post-tool deltas appeared once per turn, followed by a
complete assistant snapshot and terminal. The resumed revision displayed
44 bytes of new text and the loopback request carried the prior context once.

| Platform | Archive ID | Archive SHA-256 | `result.json` SHA-256 | Native progress `stdout.json` SHA-256 |
| --- | --- | --- | --- | --- |
| Linux x64 | `17636151569` | `b5498cbbaef2a4fb318c32b51fabff61a63b3f1b8afe5e3d39842bb937e77715` | `9830ab8ffa9783db90d6115e807f4ddbc16c84a39416772d14bdd3819092f9fb` | `729d3fe413bf906b92596d548ff53f2fb22d77d24b5a3584ea2018c2194495ab` |

The public prepared route defaults to `includePartialMessages: false`.
The exact pair can opt into the text extension under
[Contract 044](../contracts/044-observable-agent-activity-and-disclosure.md#prepared-claude-sdk-incremental-text).
The public preparation proof uses the shipped sidecar and an owned SDK fake.
The hosted loopback evidence above records the original SDK and native
observations.

### Prepared Rust registered-tool resume refusal

Task 465 transfers the opening and retirement sequence to the restricted
prepared `claude-agent.sdk` route. The Rust driver uses a scripted sidecar,
the real registered courier and the local operation bridge. It opens with
`persistSession: true`, sends one seed prompt, observes a correlated
`canUseTool` callback and records one synthetic dispatch after Allow. It
retains the resume binding issued by that handle. Close revokes the lease
and joins the courier and listener within the fixture bound. The retired
courier and a replayed SDK callback grant produce no further dispatch.

The same prepared plan accepts the issued binding as a resume request. The
adapter then returns `swallowtail.claude-agent.sdk.unsupported_input` for
registered tools on resumed sessions. It does so before credential or
workspace acquisition, registered admission, listener creation or sidecar
launch. There is no successor prompt, lease generation or revision. This
early refusal dominates registered resume even before validation of
persistence or attachment drift. The fixture supplies no evidence of
successor-specific refusal for missing provider state, root or tool
definition drift, or failed predecessor cleanup.

The missing contract is a resume attachment that can verify the prior
session's exact canonical root and registered definitions and confirm
predecessor revocation and join before acquiring fresh host authority. The
durable binding must preserve the logical plan and conversation without
carrying courier or grant authority. A new attachment needs a distinct
lease generation and a fresh, one-use approval tied to the new registered
call before it can revise anything. Missing persistence or a failed check
must refuse without starting a new conversation. Contract 017's binding
alone does not attest cleanup or provide a new Contract 063 admission.

This is provider-free refusal evidence. Trusted open and resume still
require the positive provider evidence in the
[trusted workspace contract](claude-agent-sdk-trusted-workspace.md).

### Registered resume host prerequisites

Task 466 checks the attachment offline beside task 465. A seed turn with a
denied registered callback issues the Contract 017 binding through the prepared
driver. The scripted sidecar starts the real registered courier, and the local
bridge reports its live generation for the seed request. The workspace port
records the exact issued resource lease and opens the canonical directory
while that lease is active. The test uses the open directory's device and
inode to detect replacement at the same canonical path.

The fixture issues a process-local retirement receipt only after the session
reports clean close, the host observes process wait, the courier and bridge
generation and listener are gone, and the resource port confirms release of
the issued lease. The receipt is bound to that observation and can be consumed
once. Pending and failed close, an absent, foreign or replayed receipt, a
different plan or policy, a replacement workspace issuer or directory, and
same-name schema drift all refuse. Full selection equality covers schema
documents, execution, effect and retry posture, bounds, transport and courier
recipe, even when a registration reuses its name and revision.

The matching control establishes the host checks above. It still gets
`unsupported_input` from the public resume path before resource resolution,
sidecar traffic or any successor bridge generation. The live registry can
identify a generation after bridge admission. It exposes no pre-admission
evidence that binds a distinct generation to this exact resumed session. The
retired generation and the Contract 017 binding supply no such authority.
The fixture's process-tree evidence comes from the scripted host. It proves
neither real native containment nor durable provider state or account
continuity.

[Contract 063](../contracts/063-registered-tool-operation-bridge.md#opt-in-claude-registered-resume--2026-12-23)
records Tom's 2026-12-23 approval of an opt-in resume path and its first slice.
Task 471 implements that same-host slice on prepared `claude-agent.sdk` behind
`ClaudeAgentSdkSessionProfile::with_same_host_registered_tool_resume()` (and
`ClaudeAgentSdkRegisteredOnlyBinding::with_same_host_registered_tool_resume()`).
Default `resume_session` and all `resume_session_at` calls with registered tools
still refuse with `swallowtail.claude-agent.sdk.unsupported_input` before any
host or sidecar work.

When opted in with explicit persistence and a qualified registered-tool binding,
clean close (`CleanupOutcome::Clean`, `OwnedTreeEmpty`, joined pump, clean
registered bridge teardown, and released leases) records one bounded,
process-local, single-use retirement entry bound to the surviving bridge and
workspace issuers, the exact issued `SessionResumeBinding`, logical
`PreflightPlan`, policy, complete `RegisteredToolSelection`, and open canonical
root directory `(dev, ino)` (at most 64 open directory handles in one host
process until consumed, evicted FIFO, or pruned after their host dies). Opt-in
`resume_session` atomically consumes that entry, verifies a distinct bridge
lease generation before provider work, spawns a fresh courier, sends only the
new prompt on the same provider session, and requires a fresh one-use
`canUseTool` approval and live admission check for each call. A successor that
closes without a confirmed first turn consumes the predecessor record and mints
no new one. Pending, degraded, or failed cleanup, durable bindings alone after
host restart, replaced issuers, independent conversation mismatch,
plan/policy/schema or root drift, missing provider persistence, and stale or
concurrent replays all fail closed with zero leaked leases or listeners.

This remains provider-free evidence using a scripted sidecar peer, the real
local bridge, and the real courier; it makes no claim of trusted account
activation, native original launch, or restart-surviving resume. Resume after
restart would need independently verifiable durable evidence of retirement, an
owner that can establish there is no live predecessor, durable replay
protection, a definition of workspace identity across host lifetimes and a way
to bind a fresh bridge generation after those checks. That stays outside the
approved slice. In every case the conversation binding remains separate from
ephemeral admission and any fresh one-use tool approval.

### Registered resume under local process supervision

Task 473 runs the prepared driver with the shipped sidecar, an owned fake SDK
and native child, `LocalProcessHost` process supervision, and the real registered
courier and local operation bridge. The explicitly persisted, opted-in seed
completes a turn with one approved dispatch and issues its own Contract 017
binding. Bounded close observes native-child exit and a successful sidecar
root wait with `ProcessTreeCompletion::RootOnly`. The courier exits, the
rendezvous, bridge generation and listener are gone, and the workspace and
delegated credential leases are returned through their issuers. The adapter
reports `Degraded` with `swallowtail.claude-agent.sdk.close_root_only_degraded`.
Retirement stays absent. The same prepared plan and surviving host refuse the
issued binding with
`swallowtail.claude-agent.sdk.registered_resume_retirement_missing` before
successor resource resolution, credential acquisition, registered admission,
listener or process launch, or dispatch. The #471 scripted control supplies
`OwnedTreeEmpty`, returns `Clean`, and admits a successor with fresh authority.

The new registered case was run on Darwin arm64. The paired [SDK 0.3.356
qualification receipts](claude-agent-sdk-trusted-qualification.md#sdk-03356-originals)
independently observed root-only degraded cleanup in prepared lifecycle cases
on Linux x64 and Darwin arm64. Those receipts exercised a different scope.
The [common local supervisor](../../../crates/swallowtail-host-local/src/process_exit/supervision.rs)
constructs root-only evidence on every build. The cross-platform statement
describes the implementation.

The shipped local host supports the documented restricted route with root-only
cleanup. No shipped host can supply registered-resume retirement evidence.
A consumer that knows it uses `LocalProcessHost` can rule out eligibility before
open. Prepared preflight and host service presence supply no machine-readable
tree-attestation capability or pre-open retirement check. Contract 010 requires
an observed empty set for the exact owned tree, with exclusive ownership and
migration denied even across session changes, descriptor closure, or
reparenting. Contract 019 also requires a bounded join that distinguishes
observed completion from expiry. A signal sent to a group and a successful
root wait supply only root completion, even with independently joined courier
and native-child handles.

### Root-only registered retirement

Task 525 uses the shipped sidecar, `LocalProcessHost`, the registered bridge
and real courier with an owned scripted SDK. The SDK starts a bounded
synthetic descendant with an open append descriptor to a conversation in the
fixture home. A second case also retains a sidecar stderr writer. The test
closes the witness over an independent loopback connection. EOF and a watchdog
bound its lifetime if the test process dies. The project workspace supplies no
settings. The [#523 parent-aware owner](../contracts/010-execution-host-services-and-inputs.md#process-service)
adds a macOS supervision option. It cannot attest that escaped descendants
are gone.

| Retained path | Offline result |
| --- | --- |
| Active predecessor | The preparation refuses the issued binding with `registered_resume_predecessor_active` while the issuing session is open. |
| SDK approvals | A pending predecessor callback and a previously used allow both fail after close, including while a different generation is listening. The fresh generation dispatches once on its own allow. Its deny and the replay of its allow give zero additional dispatches. |
| Courier, listener and generation | Close removes the predecessor rendezvous and its exact bridge generation, with zero remaining leases or listeners. A new courier using the old launch arguments fails even while the fresh listener is up. The independent host transport tests exercise stale lease and transport generations, closed connections and refusal to reauthenticate. |
| SDK output and host leases | With no inherited output writer the caller observes `RootOnly` and `close_root_only_degraded`. With the writer held open the caller gets `close_root_unconfirmed` within the bound. Both cases observe released workspace and credential leases. The same-host resume refuses with `registered_resume_retirement_missing` before starting another sidecar or acquiring a credential. |
| Already admitted effect | In the joined control, the consumer applies a synthetic effect before close, observes cancellation and accounts for the applied result before returning. The bridge joins and retires the lease, with no successful delivery or retry. The uncooperative host transport control times out, reports failure and retains ownership of its bridge resources. Dropping a result or asking for cancellation cannot settle an unknown effect. |
| Native persistence and overlap | While the independent fresh session is live, the witness reads the predecessor's conversation by path and appends through its retained descriptor. A reader already holding the conversation open sees the new bytes. The bridge counter stays unchanged during the write. This falsifies exclusive conversation access even when the old registered path is fenced. The synthetic file models retained access and supplies no claims about Claude's native store format or transactional behavior. |

The listener checks its own bearer, the lease and transport generations and
the server name. It pins the connection to a registration and rechecks the
registration after reading the frame body. The proxy then checks its
negotiated connection and the kernel revalidates admission before dispatch
and again before delivery. Keeping an old writer or retaining a frame cannot
bind it to a replacement registration. [Listener](../../../crates/swallowtail-host-local/src/operation_bridge/listener.rs),
[proxy](../../../crates/swallowtail-host-local/src/registered_tool/proxy.rs),
[transport controls](../../../crates/swallowtail-host-local/tests/registered_tool_proxy.rs).

The real fresh open is an independent control. The #471 tree-attested fixture
remains the positive control for resuming the same conversation with a fresh
generation, one-use decisions, and only the new prompt. Its negative cases
cover conversation, policy, issuer, selection and canonical cwd device/inode
drift. The process-boundary control exports a genuine binding after a clean
scripted close. A second process restores the binding with the same logical
attachment and refuses before acquiring anything because retirement is missing.
The original issuer still reaches the account check, where the drifted account
refuses before turn acceptance. That failed open consumes the local receipt.

Same-host cooperative close can join the pump, freeze and join registered
dispatch, remove the exact listener and generation, and return the issued
leases. Those steps alone leave the native file boundary open. The smallest
missing mechanism for root-only retirement is a provider-supported persistence
handoff, or an enforced host boundary that fences reads and writes through
both paths and already-open handles. It must produce exclusive, versioned
conversation state for the successor and include any admitted effect whose
outcome is still unknown. Revoking a lease, renaming the file or changing the
socket generation does not close an inherited descriptor.

Restart or crash loses the process-local active, retired and consumed slots.
Only the opaque conversation binding and persisted provider state can survive
on their existing stores. A restart-capable design needs an independently
verifiable revocation and persistence fence tied to the predecessor's exact
identity, a durable single-use claim committed before successor allocation,
and crash recovery that reconciles incomplete closes, consumed claims and
admitted effects before another open can proceed. An interrupted claim must
stay fenced until recovery proves who owns the conversation. The fresh
generation must derive from that decision rather than a reset local counter.
Existing account checks and project isolation still apply. The root-only
refusal stays in force.

### Continuing-session draft and revision

On ordinary macOS a consumer can request a text draft and then a text revision
in two successive turns on one still-open restricted session. The second turn
uses the live conversation on the same handle. This path can omit registered
tools and provider persistence. Applying a proposal through a registered
tool is a separate effect.

Task 481 exercises this through public preparation and the shipped Node
sidecar on `LocalProcessHost`, using an owned fake SDK and the
`0.3.337` / `2.1.337` incremental-text selection. The fixture observes one
query receiving each new prompt once, text before the gated snapshot, and
no duplicated output or late cancelled text in the next turn. The
nonpersistent handle issues no resume binding. Close observes the sidecar
root and its direct synthetic child and releases the leases within the
deadline. The host reports root-only degraded cleanup. This proof covers
the prepared text path with no tool calls. [Driver test](../../../crates/swallowtail-adapter-claude-agent/tests/claude_agent_sdk_driver/continuing_draft.rs)

The [#460 prepared interrupt proof](#prepared-rust-route-interrupt) has a
turn-scoped callback and a session-scoped bridge lease. The registered MCP
request still lacks a host-verifiable live runtime turn association. A
delayed call can reach its effect after interrupt without explicit host
revocation. The [#463 lease experiment](#one-use-approval-on-the-isolated-lease-host)
binds one-use approval to hook identity, request, arguments and snapshot. Its
script supplies turn provenance. The [#464 isolation experiment](#one-prompt-per-query-turn-isolation-with-native-resume)
attributes calls to a turn through a separate one-prompt query with immutable
generation, private control and carrier, and revoke-and-join before native
resume. That evidence is for the isolated fixture.

Registered draft and revision effects on the continuing prepared route need a
host-verifiable binding from each MCP call to its exact live runtime turn and
one-use approval for the call and effect. The host must enforce revocation at
the effect and result-delivery boundaries after interrupt or terminal. The
prepared session-scoped carrier has no such independent provenance. Using
#464's per-query lifecycle there would need a separate design decision and
qualification.

#### Continuing-query prompt provenance experiment

Task 475 tests prompt provenance on one still-open nonpersistent query
(`persistSession: false`, two successive prompts, no restart or `--resume`) in
a separate isolated fixture (`scripts/claude-agent-sdk-trusted-prompt-provenance*`),
keeping all #449–#468 controls unchanged. Both prompts run on the same live
query handle over an exclusive synthetic checkout and immutable projection,
with one session-lived stdio MCP carrier (`mcp__lease__replace_approved` and
`mcp__lease__read_file`), a blocking `PreToolUse` hook (`onFailure: "block"`),
and a passive `UserPromptSubmit` observer.

Each prompt yields a distinct host-minted RFC 4122 v4 `uuid` on
`SDKUserMessage` and asks the scripted loopback endpoint for a text proposal
(prompt 1) followed by a text revision (prompt 2) together with an
identical-argument `replace_approved` call on both prompts. The driver uses no
preannounced `tool_use_id`s, no active-turn lookup, and no arrival-order
inference. Prompt 1 emits the exact proposal text; prompt 2 receives prompt 1's
prompt and proposal text exactly once at the loopback endpoint and emits only
new revision text without repeating prompt 1. Zero persistence files are
created under `CLAUDE_CONFIG_DIR`.

The fixture inspects frozen `0.3.337` `sdk.d.ts` declarations (verified by
SHA-256 in native mode) and scans real frames across native stdin `user`
messages, `UserPromptSubmit`, `PreToolUse`, `canUseTool`, native
`control_request` (`hook_callback` and `can_use_tool`), stdio `tools/call`,
and `SDKMessage` stream frames for hashed matches of either host-supplied
prompt UUID.

**Observed frozen `0.3.337` / `2.1.337` frames (Linux x64).** The hosted
[Linux original job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51494838749/job/159139407557)
at checkout `e5a236bfbb89d23702086719e947e3052349b6a4` (artifact `17731970890`,
archive SHA-256
`1ece763820dc368caf9ec31ea72e4bb88c647fa146aeb741a8d4f68c3ec4e926`) recorded:

- **Frozen `sdk.d.ts` (`2efad5954766518f193898de2071fe54a632619954544f8b443fd4b5e08ea389`):**
  `SDKUserMessage` declares `uuid`; `SDKAssistantMessage`, `SDKResultSuccess`,
  and `SDKResultError` declare `uuid` and `user_message_uuid` /
  `user_message_uuids`; `BaseHookInput` declares `prompt_id` (not
  `user_message_uuid`); `PreToolUseHookInput`, `UserPromptSubmitHookInput`,
  and `CanUseTool` options declare neither `uuid` nor `user_message_uuid`.
- **Host-supplied `SDKUserMessage.uuid` propagation:** Both prompt UUIDs
  reached native stdin (`type: "user"`, `uuid`) and echoed on `SDKMessage`
  stream frames (`command_lifecycle.command_uuid`, including a late prompt-1
  `command_lifecycle` frame arriving during prompt 2; `system/init`
  `user_message_uuids[0]`; the opening `assistant` frame's `user_message_uuid`
  and `user_message_uuids[0]`, absent on the post-tool `assistant` frame; and
  `result` `user_message_uuid` / `user_message_uuids[0]`). Neither host UUID
  ever reached `UserPromptSubmit`, `PreToolUse`, `canUseTool`, native
  `control_request`, or stdio `tools/call`.
- **Runtime-generated `BaseHookInput.prompt_id`:** Native `2.1.337` sent a
  runtime-generated `prompt_id` on `UserPromptSubmit` and `PreToolUse` that
  did not match either host-supplied `SDKUserMessage.uuid`. Without
  arrival-order inference, active-turn lookup, or prompt-text matching, the
  host cannot bind a runtime-generated `prompt_id` back to a specific host
  prompt submission. Both `PreToolUse` calls were refused as
  `unknown_prompt_uuid` (and as `missing_prompt_provenance` in the owned fake
  without `prompt_id`), leaving zero effects, zero successful tool replies,
  zero persistence files, and the draft file unchanged while both text
  proposal and revision turns completed cleanly on the single open query. That
  earlier job failed only because its assertion expected
  `missing_prompt_provenance` before `BaseHookInput.prompt_id` was observed;
  the revised assertion pins the exact `prompt_id` / `unknown_prompt_uuid`
  refusal on `0.3.337` / `2.1.337`.

In owned-fake mode, a separate `simulated-adverse` suite
(`scripts/claude-agent-sdk-trusted-prompt-provenance-adverse.mjs`, omitted from
native receipts) exercises the real isolated host process across ten controls:
absence refusal, non-authority of a raw UUID or `hookId` echo on stdio, a
hypothetical supported causal-link positive control bound to a private
`(session, promptUuid) -> generation` table and one-use #463 approval,
reused `promptUuid` refusal, a delayed prior hook first arriving during the
successor with identical arguments (`prompt_revoked`), reused `hookId` across
prompts (`duplicate_hook_id`), invented `promptUuid` (`unknown_prompt_uuid`),
identical arguments on the successor binding to a fresh generation, interrupt
revocation of a pending call plus late/repeated allow refusal, and
post-terminal hook, stdio, and allow refusals.

- **Smallest missing provider signal.** Enabling host-mediated actions across
  multiple prompts on one continuing nonpersistent query requires the SDK and
  native runtime to propagate a host-verifiable prompt or turn identity (such
  as the host-supplied `SDKUserMessage.uuid`) into `PreToolUse` / `canUseTool`
  / `control_request` independently of model-authored IDs, so the host can map
  it privately to a non-revoked #463 admission without treating any echo itself
  as authority.
- **Alternative host-owned proposal workflow.** Without that provider signal
  and without #471's clean process-tree retirement on `LocalProcessHost`,
  ordinary macOS Desktop can keep continuing-session draft and revision
  text-only on one nonpersistent query and perform any workspace apply step as
  a separate host-owned action outside the model turn (or adopt a separately
  qualified per-query isolation design).
- **Scope.** Local validation runs owned fakes only; frozen `0.3.337` /
  `2.1.337` declaration and frame observations run through the existing
  disposable hosted loopback workflow (`sdk240-trusted-native.yml`). Scripted
  loopback requests remain explicitly separated from SDK observations. No
  production code, public API, activation, cleanup, or consumer policy changed.

#### Tool-bearing assistant frames

Task 480 extends the #475 fixture with an opening tool block and a second
tool block after the first refusal on each of two prompts. Both rounds
use the same canonical input. The endpoint sends its own distinct UUID
in both response-envelope fields, `user_message_uuid` and
`user_message_uuids`. Each host submission independently mints its UUID.
The original #475 observation above and the paired reruns at
`cedff77ef9440725cf22b17217c8911a6a8698ab` are the baseline.
Both archives contain the direct-hook `prompt_id` / `unknown_prompt_uuid`
refusal and the same frozen declaration digest.
[Linux](https://github.com/inflatable-cookie/swallowtail/actions/runs/51496922509/job/159145942223)
[macOS](https://github.com/inflatable-cookie/swallowtail/actions/runs/51496922509/job/159145942663)

| #475 archive | Artifact | Verified SHA-256 |
| --- | --- | --- |
| Linux x64 | `17731184416` | `591e36bafe43de6a840f0aaaf85f9a6fe89bed8ee2e35e4202fcde07026eff77` |
| macOS arm64 | `17733020342` | `d7325c414a594d91d46721402f07459adca95d943d3d8dd7a3be91cbd25f9dc9` |

The receipt compares a complete `message.content[index]` tool block with the
raw `hook_callback` and SDK `PreToolUse` callback by session, tool ID, tool
name and canonical input digest. It records the block index, UUID digests,
endpoint UUID paths and replay status on
native stdout and the SDK iterator separately. The hook samples host
visibility at entry and before return. A 250 ms observation timer expires
independently of the stream and the hook always returns deny. Later frames, including
text frames and tool frames without a prompt UUID, remain in the receipt.
The direct-hook check uses the #475 refusal rules without creating an
admission. The synthetic direct-hook control that reaches the host decision
boundary also receives a denial. The fixture asserts zero effects.

**Frozen Linux x64 observation.** Hosted checkout
`b69756b99e0700346ed10c054e20b19bfe4f3ffd` ran SDK `0.3.337` and native
`2.1.337` with the same wrapper, binary and declaration digests as the
#475 Linux rerun. Artifact `17731689657` has verified SHA-256
`af9566c6194e8b1479b8ab2e01a0aac2f5fe0a49a4e504007c2ace903dbcc677`.
[Hosted Linux job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51499796608/job/159155349735)

- On both prompts, the complete opening `tool_use` block was visible at
  index 0 on native stdout and the SDK iterator before the matching raw
  `hook_callback` and SDK `PreToolUse` entry. The ID, tool name and canonical
  input matched in all three surfaces. Top-level `user_message_uuid` and
  `user_message_uuids[0]` carried the corresponding host stdin UUID.
- Both later tool blocks matched their callbacks before hook entry and
  carried neither top-level prompt UUID field. The final text frames also
  lacked the fields. The endpoint's competing UUID survived under
  `message.user_message_uuid` and `message.user_message_uuids[0]` on
  every assistant frame. It never supplied the top-level value.
- The frozen `SDKAssistantMessage` declaration includes `message`,
  `uuid`, `session_id`, `parent_tool_use_id` and both prompt UUID fields.
  It has no `isReplay` field. Each prompt's runtime `prompt_id` matched
  between `UserPromptSubmit` and both `PreToolUse` calls without matching
  the host UUID. All four hooks returned deny with `unknown_prompt_uuid`.
  There were zero admissions, stdio tool calls, effects or persistence files.

**Owned synthetic controls.** A legitimate successor callback and a
delayed prior callback with the same tool ID, name and arguments produce
identical host observations when the prior frame is missing. Adding an
observed prior block with the same ID makes the visible join ambiguous.
The controls also cover duplicate blocks and UUID references, conflicting
UUID fields, cross-session frames, revocation, interruption, replay,
child frames, late delivery, and UUID echoes inside the message.

**Support boundary.** Even a unique, timely top-level block can provide
stream-level correlation only. A causal link requires the hook itself
to carry provider-bound host prompt identity or a provider-minted
per-invocation identifier shared with that frame under a documented
uniqueness and lifetime guarantee. The synthetic controls establish
this limit independently of the frozen runtime's delivery order.
