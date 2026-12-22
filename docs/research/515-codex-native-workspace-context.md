# 515 Codex native workspace context and approval evidence

- Status: offline observation and source trace
- Scope: `codex.app-server` on Darwin arm64, with a synthetic trusted repository
  and one local workspace root
- Date: 2026-12-22

## Artifacts

| Release | Tag commit | Official Darwin arm64 archive SHA-256 | Extracted CLI SHA-256 |
| --- | --- | --- | --- |
| [0.179.0](https://github.com/openai/codex/releases/tag/rust-v0.179.0) | `def35dcf1e9d26e96d542cbe87d9db15d088cb6b` | `284f2bc9c57035c21502ccbec64ffee0f3b10f869f84c639b2cfaf636c9bfb60` | `dff4bebb18d09865a49a8175b4872cbeebeef752e60cdce0d061fa94ad5ab7bf` |
| [0.174.0](https://github.com/openai/codex/releases/tag/rust-v0.174.0) | `2d42293d1d32079068f1e4ed8aa70fdbf146ec01` | `129aec211a2fcaffc7292fca4b7d9a413daa87b1cb562b83b31ed3058bb222d0` | `5a636cfee64f3f39399a37ba9808fdeb737c6d90c5534dfa90deab7b8b9126c7` |

The peeled official tags resolve to the commits above. Both
`codex-aarch64-apple-darwin.tar.gz` archives match the digests in the
corresponding GitHub release records. The 0.174.0 executable also matches the
npm bytes recorded in [Research 502](502-codex-exec-app-server-0-174-0-identity.md).
The test checks extracted bytes before startup and checks the version and
fixture Codex home returned by the process.

## Reproduction

Use the exact extracted executables from the official release archives. On
Darwin arm64 set `SWALLOWTAIL_CODEX_WORKSPACE_0179` and
`SWALLOWTAIL_CODEX_WORKSPACE_0174` to their absolute paths and run
`effigy validate:current-codex-app-server`. The test for each unset path skips
the artifact run. Both variables are required to repeat the comparison. The
default suite still runs the scripted discovery and reference fixture.
The 0.179.0 variable also runs the internal leased discovery test in
`app_server_suite`. With that variable unset, its early return records no
native leased discovery evidence.

The artifact probe creates a fresh home, Codex home, temp directory and
synthetic checkouts for each run. Its child starts with a cleared environment
under an independent Seatbelt profile that denies network access and confines
writes to the fixture. The profile also denies reads from the host home and
blocks keychain service lookup. The test uses local file credential storage
with an empty auth store. It sends initialize, local discovery and configuration
reads, and ephemeral thread starts. It closes and joins app-server on EOF.
The probe guard protects the experiment. The returned workspace policy is
wire evidence about the initialized thread.

## Offline observations

Both artifacts returned the following evidence.

| Case | Observation |
| --- | --- |
| Trusted project skill | `skills/list` at the root and its nested cwd returns one enabled synthetic repo row with the canonical `system/skills/<name>/SKILL.md` path reached through `.agents/skills/<name>`. That directory is fixture-owned. It is separate from Codex's bundled `.system` cache. |
| Wrong root | A separate trusted checkout omits the fixture skill, loads its own instructions and resolves its own unrelated model setting. |
| Repository instructions | An ephemeral root thread reports the repo's `AGENTS.md`. A nested thread reports root `AGENTS.md` followed by nested `AGENTS.override.md` even though the two files contain identical text. Nested `AGENTS.md` is shadowed. |
| Trust and startup settings | An explicitly untrusted checkout omits its project model setting and its own `AGENTS.md` source. The trusted root exposes its test model and disabled stdio MCP entry in `config/read`. Hooks are disabled explicitly. Neither command marker appears. |
| Invalidation | Adding a distinct project-local descriptor yields `skills/changed` with empty params. An explicit fresh list shows that descriptor and the updated canonical skill descriptor. Canonical-target edits alone have no demonstrated watcher guarantee. |
| Retarget and relative reference | A reference symlink outside the selected skill leaves the descriptor visible. An explicit reload after in-fixture retargeting reports the new canonical path with repo scope. The local fixture reads the original relative reference and declines both changed targets. |

`instructionSources` reports loaded file provenance. It supplies no prompt
body. The fake frames and local reference reads demonstrate test behavior.
Native `skills/list` is a cwd discovery snapshot. The matching row supplies
descriptor evidence and the watcher supplies an invalidation signal. A
selected-session skill roster, invocation, relative-resource use by Codex,
and model delivery and compliance all remain unproved.
[0.179.0 list implementation](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/request_processors/catalog_processor.rs#L544-L630),
[watcher](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/skills_watcher.rs#L89-L174),
[project instruction loader](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/agents_md.rs#L68-L113),
[turn-time skill handling](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/session/turn.rs#L1665-L1710).

## Leased discovery on 0.179.0

The leased test launches the pinned app-server through the same independent
Seatbelt guard and the local process host. That host issues a real read-write
filesystem lease for the canonical synthetic repository. A host-selected CLI
override yields `origins.model.name.type = sessionFlags`. The test supplies
`WorkspaceDiscovery` with an independently fixed expected config, including the
release's serialized defaults and null fields. Only fixture-owned paths vary.
Root and nested cwd return the same expected config. A changed value or an
unreviewed field still fails the full comparison.

| Evidence | Native and scripted comparison |
| --- | --- |
| Root recognition | `config/read` projects the packaged `project_root_markers = [".git"]`. The prior null-only check refused an unchanged default. Both shapes use `.git` as the sole marker. The empty list and additional markers still fail. |
| List and metadata | With `[skills.bundled] enabled = false`, the sole row at both cwds is the selected enabled repo descriptor at its canonical in-root path. A synthetic entry under the bundled cache is excluded. The pinned loader excludes system roots in this mode. Native omits the short description, interface and dependencies and sends a null plugin ID. This fits the scripted descriptor-only contract. An extra system row remains a refusal. |
| Provenance and reuse | An ephemeral root thread reports root `AGENTS.md`. The nested thread reports root `AGENTS.md` followed by nested `AGENTS.override.md`. Both bind to the same single workspace root. Revalidation rereads config, reloads the list and checks those native sources against leased files. |
| References | `references/guide.md` resolves beneath the selected canonical skill directory. The fixture also contains the destinations of `../other-skill/SKILL.md`, `../../../docs/guide.md#section` and `../../tool-config.json`. Each is refused as a selected reference at the parent component before an RPC, including the guide link with a fragment. The lease covers the repository, while the reference check requires a path beneath the skill directory. |
| Drift and cleanup | The nested project config change blocks reuse there. A reference edit makes the snapshot stale, and a link to a file outside the lease fails path verification. Adding a descriptor under the watched project skill root advances the real connection's invalidation generation. The old snapshot is stale and fresh discovery refuses the unselected row. Closing stdin joins the pump and reaps a successful process exit before lease release. |

[Packaged defaults](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/config/defaults.toml#L15),
[default marker](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/config/src/project_root_markers.rs#L5-L49),
[effective config projection](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/config_manager_service.rs#L157-L184),
[bundled-root selection](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/ext/skills/src/host_service.rs#L282-L311).

The test guard, isolated home, empty file credential stores and synthetic
trust apply to this launch. Codex loads managed configuration during startup
and queries forced macOS preferences through Core Foundation. A trusted host
launch still needs independent control of those layers and side effects
before the first RPC. `config/read` observes configuration after startup.

Thread startup reports `never` approval and the legacy `workspaceWrite`
policy with network and temporary-directory exceptions disabled. The nested
thread's legacy `writableRoots` lists the one bound root explicitly. The
root thread's list is empty because its cwd already names that root.
The pinned projection adds explicit writable paths that differ from cwd.
Effective command and patch sandbox enforcement still needs executor evidence.
The reference reads are host lease checks. Native skill invocation and
reference use remain unverified.
[Managed startup](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/lib.rs#L559-L585),
[macOS managed preferences](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/config/src/loader/macos.rs#L150-L170),
[legacy sandbox projection](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/protocol/src/permissions.rs#L2291-L2326).

### Individually approved host reads

The fixture binds a separate host manifest to the exact discovery snapshot
and its live repository lease. Each entry pairs one literal link with one
approved repository-relative destination. Resolution starts at the captured
`system/skills/<name>/SKILL.md` directory. The `.agents/tool-config.json`
decoy would win under lexical link-location resolution. The manifest admits
`system/tool-config.json` and refuses the decoy.

| Approved literal | Host receipt |
| --- | --- |
| `../other-skill/SKILL.md` | `system/skills/other-skill/SKILL.md` as text. Fresh native discovery still lists only the original skill. |
| `../../../docs/guide.md#section` | Bounded UTF-8 from the whole `docs/guide.md`, with `section` as separate metadata. |
| `../../tool-config.json` | JSON text from `system/tool-config.json`. The config remains inert. |

The host consumes a grant once. It revalidates the original discovery
snapshot before opening the approved file. It walks directory handles from
the verified root without following links, checks parent and file identity,
limits the read to 1 KiB of UTF-8, and checks the open file and its path again
before returning text. The scripted controls cover missing approval, anchor
changes, root escape, a foreign lease, another snapshot, revocation, expiry,
invalidation, linked paths, hardlinks, oversize, same-content replacement and
an edit during the fresh list RPC. Simulated resume checks thread provenance
again. An unused grant can succeed on that same snapshot. A consumed or
revoked grant stays refused.

The receipts stay with the host. The fixture sends discovery and thread
startup RPCs only. There are zero model turns, tool-config activations or
commands from reference text. This is a proof on an owned synthetic checkout
with a held lease. A deployed host still needs evidence for lease revocation
and stable filesystem views under concurrent hostile mutation.

For #453, the scripted selector passed first with both artifact variables
unset. The second run executed the SHA-256-matched 0.179.0 Darwin arm64 CLI
under the isolated Seatbelt guard. The leased probe returned all three host
receipts, confirmed the sole native discovery row and reaped the process
successfully before lease release.

Keep the Contract 013 descriptor-local refusal. If an integration needs these
files, use a separate host-owned exact-file read operation with approvals
bound to the live lease and the original selection. Qualify lease liveness and
revocation at use and a stable leased view across validation and read before
exposing that operation. Skill text supplies no approval, registration or
invocation authority.

## Ordinary tool executors

**Command.** The 0.179.0 built-in command handler prepares `exec_command` for
the selected local turn environment. The unified process manager runs
`UnifiedExecRuntime` through `ToolOrchestrator`. For ordinary local execution,
the runtime transforms the command and the turn permission profile into a
native sandbox launch and the process manager calls
`codex_sandboxing::spawn_process` for a pipe or PTY. Darwin selects Seatbelt.
A remote executor or a launch carrying a v2 shell snapshot uses the exec
backend branch of the same process manager. Shell Snapshot V2 is default-off
and the fixture selects the local environment. The equivalent split exists
at the qualified 0.174.0 point.
[0.179.0 tool selection](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/tools/spec_plan.rs#L1517-L1550),
[runtime launch](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/tools/runtimes/unified_exec.rs#L589-L666),
[process manager](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/unified_exec/process_manager.rs#L1487-L1666),
[sandbox selection and transformation](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/sandboxing/src/manager.rs#L413-L497),
[0.174.0 process manager](https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/core/src/unified_exec/process_manager.rs#L1420-L1520).

**Edit.** The built-in `apply_patch` handler prepares an action and passes it
to `ToolOrchestrator` and `ApplyPatchRuntime`. The runtime applies the
prepared patch through the selected environment filesystem with a
`FileSystemSandboxContext`. Restricted local writes go through
`LocalFileSystem` to the sandboxed filesystem helper built from the Codex
executable, with policy cwd and workspace roots passed to the sandbox
transform. This covers a different executor path from the command process.
0.174.0 also routes the built-in patch through the environment filesystem.
[0.179.0 prepared patch](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/tools/handlers/apply_patch.rs#L681-L722),
[patch runtime](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/tools/runtimes/apply_patch.rs#L90-L116),
[patch filesystem calls](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/tools/runtimes/apply_patch.rs#L157-L212),
[local filesystem routing](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/exec-server/src/local_file_system.rs#L71-L118),
[filesystem helper](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/exec-server/src/fs_sandbox.rs#L110-L183),
[0.174.0 patch runtime](https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/core/src/tools/runtimes/apply_patch.rs#L173-L213).

These are source paths for the two ordinary model tools. The offline wire
probe starts zero model turns. The existing approval fixture exercises simulated executions for both tools.
Native tool success, write denial, network denial and retry containment remain
unproved.

## Approval boundary

Keep `Never` for the Contract 013 profile. Ordinary execution can be
admitted by the configured workspace policy, and `Never` blocks the
sandbox-escalation retry path. The generic one-action `accept` decision
resolves the pending callback. It carries no executor-bound action digest or
effective sandbox attestation. The file callback carries no patch body.
Session decisions and policy amendments have broader authority than the
required single action.

A 0.174.0 command approval can carry into an unsandboxed retry. 0.179.0
requires a distinct approval for a sandboxed command retried without its
sandbox. A patch or previously escalated command still has conditional
approval reuse. The source makes the retry selection independently from the
callback reply, including an unsandboxed retry path. The command retry ID
improves correlation. Managed human-only command review gives a narrower decision list, skips the
session approval cache, and checks approval posture and cancellation. Granular
settings govern whether Codex may ask. A one-shot command lifetime governs
process interaction. These mechanisms supply no immutable action and permission
binding at the executor. Initial command sandbox selection also depends on the
execution policy and requested permissions, independently of the prompt posture.
Permission grants enlarge execution authority. No supported mechanism was found
that binds both command and patch to the same root, network denial and sandbox
across attempts.
[0.174.0 retry](https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/core/src/tools/orchestrator.rs#L457-L522),
[0.179.0 retry](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/tools/orchestrator.rs#L410-L519),
[callback envelopes](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server-protocol/src/protocol/v2/item.rs#L1698-L1804),
[managed command review](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/tools/approvals.rs#L824-L898),
[initial sandbox selection](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/tools/sandboxing.rs#L265-L299).

The missing proof is a supported executor admission bound to the exact
session, turn, item, typed request ID, retry approval ID and immutable
action. It must be consumed once, expire at resolution or close, and deny
a retry with wider authority. Qualification would also need native command
and patch evidence of in-root success and out-of-root and network denial
under the same policy on every admitted attempt. The probe ends at
discovery and thread startup.
