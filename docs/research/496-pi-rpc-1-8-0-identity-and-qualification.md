# 496 Pi RPC 1.8.0 Identity and Qualification

Observed 2026-12-03 for `pi.rpc` on `pi.package`. npm `latest` for
`@earendil-works/pi-coding-agent` and the GitHub latest stable release for
[`earendil-works/pi`](https://github.com/earendil-works/pi) both identify
`1.8.0`. This record extends the frozen `1.4.0`–`1.6.0` ledger in
[Research 485](485-pi-rpc-1-6-0-identity.md) through published stable hops
`1.6.1`, `1.7.0`, and `1.8.0`, and qualifies `1.5.0` through `1.8.0` under the
operator's Pi RPC route-support reframe ruling. The Pi SDK sidecar remains a
separate route.

## Artifact identity

| Package | npm publication (UTC) | GitHub release publication (UTC) | GitHub tag commit |
| --- | --- | --- | --- |
| `1.6.0` | 2026-11-20T11:09:15.529Z | 2026-11-20T11:35:03Z | `faac585884ae2c013a6b1400f3e9e77f10b34bac` |
| `1.6.1` | 2026-11-25T13:41:09.982Z | 2026-11-25T13:41:35Z | `ef4a1cfcca62b77ad3558337ff3e1c7f6beeadfe` |
| `1.7.0` | 2026-11-27T16:58:41.018Z | 2026-11-27T17:01:43Z | `fb0fe823539f6d04850f6e34748c01f01f212e1f` |
| `1.8.0` | 2026-12-03T12:40:45.354Z | 2026-12-03T12:41:14Z | `867444aa64f64a5dd69efe74a620530fa5fd37ea` |

The [frozen ledger](../../crates/swallowtail-adapter-pi/tests/fixtures/pi-rpc-1.8.0/)
records each tarball URL, SHA-256, npm SHA-1 and SHA-512 integrity, complete
recursive file inventory, tree hash, release ID, decoded npm SLSA provenance
payload digest and checkout commit, declared dependency pins, and matching
`@earendil-works/pi-agent-core` tarball digests. `1.6.0` reproduces Research 485
byte for byte. Each package has null `gitHead` and requires Node `>=22.19.0`.
Provenance comparison checked decoded payload contents without verifying
attestation signatures. No live provider prompt, credential access, package
installation, or host mutation was performed.

| Published hop | Added | Removed | Changed | Identical |
| --- | ---: | ---: | ---: | ---: |
| `1.6.0` → `1.6.1` | 40 | 38 | 160 | 1130 |
| `1.6.1` → `1.7.0` | 49 | 42 | 100 | 1188 |
| `1.7.0` → `1.8.0` | 50 | 42 | 127 | 1168 |

Embedded sourcemap `sourcesContent` for all 19 selected `agent-core` and
`coding-agent` source files matches the exact GitHub tag commit byte for byte
at `v1.6.1`, `v1.7.0`, and `v1.8.0`.

## Selected RPC surface delta (`1.6.1`–`1.8.0`)

- **`1.6.1`.** `dist/modes/rpc/jsonl.js` optimizes `onData` to scan only newly
  arrived chunk text while keeping strict-LF framing unchanged.
  `dist/modes/rpc/rpc-mode.js` registers `SIGHUP` unconditionally and calls
  `killTrackedDetachedChildren()` after `flushRawStdout()` before `process.exit`.
  The 33-command RPC table, dispositions, and `agent_settled.aborted` boolean
  are unchanged. `settings-defaults.js` groups notice toggles under `notices`.
  `agent-session.js` adds optional `fullOutputError` on bash tool results
  outside the read-only `--tools read,grep,find,ls` allowlist.
- **`1.7.0`.** `main.js` and `cli/args.js` add `--agent-dir <dir>` (setting
  `PI_CODING_AGENT_DIR` before reading the agent directory) and `resumeFlags`
  tracking for interactive resume commands. `core/sdk.js` drops the
  `settingsManager` argument from `getClientIdentity()` after removing install
  telemetry. `rpc-mode.js` and `jsonl.js` are byte-identical to `1.6.1`.
- **`1.8.0`.** `core/agent-session.js` re-checks `isStreaming` after
  `_preparePrompt` and before `_validateModelAndAuth` while preserving
  `handled`, `queued`, and `started` prompt dispositions. It adds
  extension-only `appendUsage` (`--no-extensions` skips it) and refines tree
  navigation outside selected commands. `rpc-mode.js`, `jsonl.js`, `args.js`,
  and `sdk.js` are byte-identical to `1.7.0`.

## Native cache warming and configuration posture

Shipped inspection across `1.5.0` through `1.8.0` confirms:

- `SettingsManager.getCacheWarmingMode()` reads only
  `globalSettings.cacheWarming` from `<agentDir>/settings.json`, ignoring
  project settings. `SETTINGS_DEFAULTS.cacheWarming` is `"streaming"` in
  `1.5.0` and `"idle"` in `1.5.1`–`1.8.0` (verified in bundled chunks
  `chunk-XGGZYFNG.js`, `chunk-ESCXDUHA.js`, `chunk-G5K7SYL7.js`, and
  `chunk-WWC2H74G.js`).
- No CLI flag, environment variable (`PI_CACHE_RETENTION` selects only `"long"`
  vs `"short"`), or RPC command disables `cacheWarming`. `--no-session`,
  `--offline`, and `--no-extensions` do not suppress `CacheWarmer`.
- When `CacheWarmer.refresh()` succeeds, `SessionManager.appendUsage("cache_warm", ...)`
  appends a usage entry (`type: "usage"`, `kind: "cache_warm"`, `id`,
  `parentId`, `timestamp`, `provider`, `model`, `usage`, optional `note`) and
  `AgentSession` emits `{"type":"entry_appended","entry":...}` over RPC stdout.

Under the operator's Pi RPC route-support reframe ruling, Swallowtail keeps
existing approved executable, settings, and delegated credential custody
without relocating `agentDir`, and adapts `pi.rpc` to classify recognized
`cache_warm` `entry_appended` records as session-scoped notices. They neither
fail an idle session nor enter any turn's usage, activity, callbacks, or
terminal handling, while malformed `cache_warm` entries and turn-scoped
out-of-turn events still fail closed.

## Cancelled tool batches (`1.6.0`–`1.8.0`)

`packages/agent/src/agent-loop.ts` and the bundled `executeToolCallsParallel`
span (`2d4a6334d2f2bb73c1c106ccaf5b5e83c5a47abe274260dadc6a33286199d452`) are
byte-identical across `1.6.0`, `1.6.1`, `1.7.0`, and `1.8.0`. Both sequential
and parallel loops emit `tool_execution_start` before `prepareToolCall` checks
`signal?.aborted`. Abort-skipped calls emit `tool_execution_start` followed by
`tool_execution_end` with `isError: true` and no `durationMs`, which shares the
same wire shape as other pre-execution failures (unknown tool, validation
error, blocked hook, truncated-message tool calls), while body-entered
executions always attach numeric `durationMs` (including `0`).

Swallowtail therefore qualifies `1.6.0`–`1.8.0` under a distinct behavior
revision, `pi.rpc.strict-lf-v1.6.0-aborted-tool-pairs`, without inferring
skipped execution from display text or missing duration. Consumers observe
`ProviderOwnedTool` `Started/InProgress` → `Completed/Failed` pairs for every
provider-reported call in an interrupted batch before `TerminalStatus::Cancelled`.

## Decision and proof

- Keep claim `pi.rpc.package-window-2`, baseline `0.80.10`, all prior segments,
  unpublished gaps (`1.1.1`, `1.2.1`, `1.3.1`, `1.4.1`, `1.5.3`, `1.6.2`,
  `1.7.1`), and `AllowUnverified` above `1.8.0` (`1.8.1` is the first
  unpublished later stable).
- Retain `1.1.0`, `1.2.0`, `1.3.0`, `1.4.0`, and qualify `1.5.0..=1.5.2` as
  `Deprecated` on `pi.rpc.strict-lf-v1.1.0-aborted-settled`.
- Qualify `1.6.0..=1.6.1`, `1.7.0`, and `1.8.0` as `Maintained` on
  `pi.rpc.strict-lf-v1.6.0-aborted-tool-pairs`.
- Prepared-driver fake-RPC proofs cover two-turn sessions with recognized
  `cache_warm` records in the idle gap, during turn B, and during close across
  `1.5.0`, `1.5.1`, and `1.8.0`; fail-closed rejection of malformed
  `cache_warm` and turn-scoped out-of-turn events; and `1.8.0` tool success,
  body-entry error, pre-execution rejection, interrupted two-tool batch,
  read-only allowlist, and joined cleanup.
- Limitation: proofs are provider-free against owned fakes; native cache
  warming may incur session-level provider usage outside per-turn assistant
  `message_end` usage reporting.
