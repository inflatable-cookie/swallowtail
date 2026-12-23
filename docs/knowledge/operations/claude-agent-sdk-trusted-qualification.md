# SDK disposable trusted-runner qualification

The [0.3.356 originals](#sdk-03356-originals) qualify the 15 published
package/native pairs after `0.3.337` through `0.3.356`/`2.1.356` on Linux x64
and Darwin arm64 for the restricted route.

For the earlier qualification through 0.3.322/2.1.322, Linux x64 and Darwin
arm64 each passed 100 original cases at
9e5ee425dd7ec53a65402dc42a1d24595d988bc7.

Tom's decision1ec44a26-3d20-45ab-84e9-1523c2dfbbe4 v2 on2026-11-17
replaces the bespoke test-host admission ladder with trusted disposable
GitHub-hosted Linux x64/macOS arm64 runners and ordinary OS/runtime libraries.
Rolling image builds are observed metadata, not admission pins. Recursive
ELF/OpenSSL/Python custody, cache chmod, ptrace/pidfd/adoptee/cgroup attestation
and caller-provenance catalogues are retired prerequisites for this test
procedure. The three consumed manual failures and exact source history remain
in [retirement provenance](claude-agent-sdk-prototype-retirement.md).
No original execution or installation is authorized on the persistent Mac.

## Original route proof

[Run44092489812](https://github.com/inflatable-cookie/swallowtail/actions/runs/44092489812)
checks out9e5ee425dd7ec53a65402dc42a1d24595d988bc7 explicitly. The
[receipt](claude-agent-sdk-trusted-qualification.json) binds tested source,
artifacts, results and exact Node22.23.3 bytes. GitHub's reported SHA is the
PR merge context; it is recorded separately from the actual checkout.

Each platform's matrix has 100 cases across the317 control and318/319/321/322:
35 direct SDK cases,30 shipped-sidecar cases and 35 through the actual Rust
prepared facade, LocalProcessHost, permission exchange, event projection and
session lifecycle. The original SDK modules and matching native binaries are
verified against the unchanged frozen plan; no fake receives qualification
credit. Owned-fake self-tests first exercise the same runner and assertion
function, including mutations for missing, misordered and incorrect outcomes.

Allow and deny cases require Write activity, permission before effect, exact
callback counts and continued output. Shipped/prepared user settings remain
excluded by settingSources:[] and denial stays callback-mediated. A separate
direct SDK control selects user settings: from319, both selected-user and
managed denyInsteadOfPrompting suppress the callback, deny the tool and
continue the turn.317/318 retain their observed callback behaviour. Each newer
pair is executed; the318-to319 source delta agrees with these observations.
Package/native behaviour v1 stays through318 and v2 starts319;320 is excluded.

Prepared cancellation requires Cancelled after an explicit request; the caller's
real deadline API requires TimedOut without that request. A real 400 API error
requires ProviderFailed. Strict assertions require ordered activity/results,
denial continuation, actual native exit and driver wait, and a successful
cooperative close receipt. Two minimal product fixes classify the native's
requested aborted_streaming result as cancellation and retain a timed-out turn
to drain exactly one expected native abort before close. Other late events and
duplicate terminals still refuse; no new activity or permission is projected.

The ordinary host reports root-only completion as Degraded with the exact
close_root_only_degraded diagnostic. Proof retains that limit: positive native
and driver waits do not attest an empty descendant tree or hostile same-user
containment. Every case uses isolated HOME/settings/workspace, explicit dummy
credentials, owned loopback peers, finite process limits and controlled effects.
Linux uses a standard network-none Trixie container; Darwin uses the existing
loopback-only OS sandbox. Bounds remain 45s/case plus 5s stop/join, 1MiB output
per case, 16MiB artifacts and 20min jobs. No live provider or paid turn runs.

## Retained scopes and failures

The earlier 140 observations at61ac73331ad94ed35c449b075bea8811c1d65213
([44072626492](https://github.com/inflatable-cookie/swallowtail/actions/runs/44072626492))
remain direct SDK/sidecar components. Their timer-labelled deadline was an abort
control, not typed Rust deadline proof. They are not transferred as prepared
route evidence. Earlier44070325578 retained incorrect user-setting assumptions
and a Darwin limit failure; corrected direct44071249908 passed its component
scope. Run44087907051 then exposed a Linux container ABI mismatch and incomplete
prepared deadline waits. The Trixie correction at392b09faf68da7cb4be0e59b61c9dac812557a5a
([44089153111](https://github.com/inflatable-cookie/swallowtail/actions/runs/44089153111))
left five Linux and one Darwin deadline-wait failures. None is relabelled a pass.
The new deadline regression also retained a failed virtual-clock fixture setup
before its correction; 52 focused adapter tests and nine owned harness tests pass.

The Node22.23.2..22.23.3 axis, older pairs/default, live evidence and exclusions
remain separate. No Node22.23.4 widening, Windows or ACP transfer is claimed.
This evidence qualifies only the tested trusted-machine selected flows; normal
review/CI and planner hold release remain the merge gates.

The private reuse invariant is stricter than public completion: a TimedOut
recipient remains bound until its exact native terminal has drained and its
correlated interrupt command has settled. Expiry, event dispatch and replacement share the
connection lock; a pending or unknown drain returns typed turn_active without
sending another query. Bounded session close still owns stop and actual waits.
Normal completion/reuse and public permission/projection semantics stay intact.

GitHub could not acquire a hosted arm64 runner for the macos-latest job in
[44114321537](https://github.com/inflatable-cookie/swallowtail/actions/runs/44114321537/job/134148083380).
No command ran, so that cancelled job supplies no test evidence. The existing
qualification job now selects macos-15, a standard arm64 label in
[GitHub's runner table](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).
This stays within the trusted disposable OS ruling; the actual image is
observed metadata, not an admission pin. SDK/native/Node identities and bounds
stay unchanged.

## Deadline recipient and reuse repair

[Run 44125722281](https://github.com/inflatable-cookie/swallowtail/actions/runs/44125722281)
passed 15 original two-turn cases per platform at 8b7223e2622490ef74183b2e54a7be887374202e:
deadline, cancellation and normal reuse on all five frozen pairs. Every first
deadline returned TimedOut and observed typed busy before a genuine next turn
completed. Cancellation stayed Cancelled; normal and next outcomes completed.
Raw ordering requires the old native terminal before the next start. Permission,
continuation, actual native/driver waits and root-only Degraded limits remain
strict. The receipt binds actual Linux and macos-15 arm64 artifacts and Node
bytes. Earlier 200-case evidence keeps its original source scope.

The owned tests now checkpoint native start before virtual expiry and terminal
dispatch before close; the prior timing-dependent cleanup failure stays failed.
They hold the old terminal while attempting a second query, cover missing,
duplicate, stale and racing terminals, and observe normal reuse after settlement.
Receipt scheduling may return only bounded typed busy before admission; it is
not assumed synchronous with wire dispatch. No product permission or projection
policy is weakened. Normal CI 44125722318 passed after the fixture correction.

Deadline-task setup refusal is a separate pre-query boundary: if reservation or
worker creation fails, synchronized rollback releases only the same unfinished,
non-expired registration. No query or native terminal exists for that attempt.
Ordinary completion and timeout drain still use the strict reuse predicate.
Owned reservation/spawn refusal controls prove zero queries before recovery,
then a genuine completed turn and actual close waits after capacity returns.
The private states are registered-unsent, query-committed/active, publicly
finished but draining, and reusable. Query commitment is monotonic under the
same recipient lock and precedes every query enqueue/write; send errors never
restore rollback authority. Normal canonical-main integration preserves the
landed ACP0.106.0/v7-v8 claims, shared security fix and both test surfaces.
The retired manual SDK host entrypoint stays removed; its commits/runs remain
history. Local rollback/integration validation passed: 56 focused SDK tests, 11 owned
runner tests, compile/lint/format, routing/docs/routes/retired, semantic API and
package assembly. [Run 44153209142](https://github.com/inflatable-cookie/swallowtail/actions/runs/44153209142)
passed 15 original two-turn cases per platform at 86e2f90d4, after the production
fix and main integration. The JSON receipt and report index distinguish checkout
from GitHub synthetic merge metadata, with exact hashes and actual wait/order
facts. Earlier 100 cases/platform and component 140 remain at their old scopes.
Final independent review, required CI and planner hold release remain gates.

The ordinary process tests follow the
[hosted process coverage policy](../../guides/validation-tiers.md#hosted-process-coverage).
SDK240 originals use the separate trusted-native qualification workflow and
its pinned runtime.

## SDK 0.3.337 originals

[Research 505](../../research/505-claude-agent-sdk-0-3-337-identity.md) binds
all 15 published pairs after 0.3.322 to their exact artifacts. The receipt
records the executed checkout and the GitHub workflow SHA separately.

Linux x64 and Darwin arm64 each passed 165 original cases with Node 22.23.3.
Every pair passed the selected prepared and direct settings controls.

The first Linux run passed the nine cases per pair outside declared MCP.
Its 30 MCP cases refused the native status row before a turn.
[Run 47853490197](https://github.com/inflatable-cookie/swallowtail/actions/runs/47853490197)
passed those 30 Linux x64 original cases at `90bea3e4b54c3a4fc64bf4bb4ca019a3543f81e1`.
Twenty used argv and ten used initialize. Every row reported the stdio
transport. Each allowed tool dispatched once and each denied tool
dispatched zero times. The prepared cases kept the root-only degraded
cleanup receipt and observed native and driver waits.

[Darwin job 146816088998](https://github.com/inflatable-cookie/swallowtail/actions/runs/47858807518/job/146816088998)
retained 23 passing cases. These cover every selected case for `0.3.323`
and `0.3.324` and the prepared Allow case for `0.3.325`. The following case
recorded driver and native waits, then failed to retain its observer file.
The observer now saves its evidence before sending the close receipt.
[Darwin job 146862893024](https://github.com/inflatable-cookie/swallowtail/actions/runs/47883907544/job/146862893024)
passed the remaining 142 cases at `cb774a169dc2b33ba012e89198f1cf79ceb04c66`.
Across both jobs, 150 prepared sessions observed native and driver waits
with root-only degraded cleanup. Fifteen each classified provider failure,
deadline and cancellation. All 45 two-turn cases completed the next turn.
The 30 stdio MCP cases matched Linux's delivery and dispatch counts.
Three hosted arm64 allocation failures ran zero steps and supply no proof.

The authenticated Bovine registered-tool tuple remains scoped to the
accepted [Research 301](../../research/301-claude-sdk-registered-tool-live-acceptance.md)
observation. Requalifying it on 0.3.337 requires a separately authorized
live run.

## SDK 0.3.356 originals

[Research 516](../../research/516-claude-agent-sdk-0-3-356-identity.md) binds
the 15 published pairs after `0.3.337`. The runner retains the separate `.317`
workspace and `.337` boundary controls on their frozen identities.

The first [Linux x64 job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51185623377/job/158091237805)
ran checkout `0c3dc70260e4c88e3c92373394012a22f314feec` against Node
`22.23.3` in the Trixie network-none container. All 165 restricted
lifecycle cases passed. The job failed its three supplemental resume cases
(`.341`, `.348`, `.356`) because the fixture expected completion after
the prepared adapter's first-turn check returned `resume_account_mismatch`.
The peer uses a dummy API key and provides no plan-account continuity evidence.
Artifact `17599669606` has SHA-256
`600f50a31b02aee62ef043c7f9cd10871c292e664345b540756112a74f647eaa`.

The final exact-head [run 51195096968](https://github.com/inflatable-cookie/swallowtail/actions/runs/51195096968)
passed on both [Linux x64](https://github.com/inflatable-cookie/swallowtail/actions/runs/51195096968/job/158123719749)
(artifact `17605896135`, SHA-256
`b1a127230556f2aab1bfe8967c643a6944c6f8439c484d8de9a8d3449b78fbfd`) and
[Darwin arm64](https://github.com/inflatable-cookie/swallowtail/actions/runs/51195096968/job/158123719397)
(artifact `17608223942`, SHA-256
`82b3f07d6cc9adedec5adce6f9da4a6cb9fd12d8f68c2ee395b247f248fdf723`) at checkout
`f5b4d6fd2be02322471a19a81e6332ff97981450` (workflow context
`3959fe766f4b2715c811e8c6a4aee620cca3f083`). On each platform, all 165
restricted lifecycle cases and all three owned API-key resume controls
(`.341`, `.348`, `.356`) passed with zero failures; all 150 prepared lifecycle
cases observed native and driver waits with root-only degraded cleanup
(`RootCompleted` / `close_root_only_degraded`). All three resume controls on
both platforms recorded zero model requests during resume open, one resumed
request containing history and the new prompt after turn submission,
`nativeInitBeforePromptFrame: false`, typed `resume_account_mismatch` refusal
from first-turn readiness, and observed native and driver waits. The same dummy
API key ran on seed and resume: these controls are not a real account
transition, supply no pre-dispatch guarantee, and do not activate trusted
admission. The [receipt](claude-agent-sdk-trusted-qualification.json) binds the
final exact-head identity, Node, runner images, artifacts, and result digests,
and keeps the earlier receipts separate below.

The earlier [Linux x64 job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51190327382/job/158107448737)
(artifact `17602433050`) passed 165 restricted lifecycle cases and three owned
API-key resume controls at `eb6ac4ae537afe13c804cfd13c0f46fdb7118dcc`. The
[intermediate Linux job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51188122314/job/158099868699)
and the earlier [Darwin arm64 job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51188122314/job/158099867916)
(artifact `17603159641`) ran checkout `ed503872a6a1c88cbf455ef417d34875d045deea`
and passed the same 165 restricted lifecycle cases and 150 prepared waits,
while failing an assertion that expected the resume flag and ID as separate
arguments instead of `--resume=<id>`. Those earlier failed controls lacked
retained peer request observations. Later implementation changes affect only
the fixture's argument assertion and evidence collection; the prepared adapter
and shipped sidecar are byte-identical across these proof checkouts.
