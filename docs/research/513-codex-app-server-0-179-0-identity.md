# Codex App-Server 0.179.0 Currentness Qualification

Status: promoted.  
Date: 2026-12-22.

## Decision

Extend the maintained app-server window from `0.159.0..=0.174.0` to
`0.159.0..=0.179.0` on `codex.app-server.v2.protected-aws-workspace-roots`
and the best-effort descendant restore window from `0.166.0..=0.174.0` to
`0.166.0..=0.179.0`. Both claims retain their IDs, older segments and
`AllowUnverified` posture. Exclude tag-only `0.177.2` in both claims and the
thread catalogue. `0.179.1` is the synthetic newer point. Exec has its own
proof and stays at Research 502's `0.174.0`.

This is a compatible extension. The selected stdio requests and mappings
preserve explicit model selection, bounded catalogue and ordered history,
replay-free resume, joined cancellation and teardown, and the existing
lifecycle scope. Archive and restore guarantee `TargetOnly`. Delete remains
`ProviderHardDeleted` with `ProviderDefinedDescendants`, retaining the
before-effect refusal for external attached children. The route sends only the
selected root thread ID for delete.

## Identity and method

npm `latest` and GitHub's latest non-prerelease release both reported
`0.179.0`. The local OpenAI-signed Darwin ARM64 binary matched the bytes in
the npm native package. The exact published sequence after `0.174.0` is
`0.175.0`, `0.176.0`, `0.176.1`, `0.177.0`, `0.177.1`, `0.177.3`,
`0.177.4`, `0.178.0`, `0.179.0`. `rust-v0.177.2` has a tag and a peeled
commit. GitHub's release lookup and npm's version lookup both return 404.

The [frozen ledgers](../../crates/swallowtail-adapter-codex/tests/fixtures/codex-app-server-0.179.0/README.md)
record publication times, tagged commits, archive integrity, package trees,
selected source changes, and schema output from each exact Darwin binary.
The native packages retain their 43 Darwin files and 45 Linux files. npm
wrapper changes are metadata, with one launcher change at `0.176.0` that
removes pane/resume environment tokens from its older Node/Windows child
fallback. Native selection and inherited stdio stay the same. Voice helpers
and their media libraries are entered by voice paths. The code-mode helper
is reached by the separate code-mode feature. The selected path neither
enables those modes nor adds helper authority. Changes to bundled `rg`
leave it an upstream search helper inside the same tool sandbox.

The Linux `bwrap` workflow's blob signatures and Rekor Signed Entry Timestamps
verify for all nine releases against the Sigstore Public Good TUF trust root.
The Fulcio signer identifies OpenAI's tagged release workflow and exact
source commit. The exact blob hash is in both the signed entry and the paired
Linux CLI. The `bwrap` crate and vendored bubblewrap source trees are
byte-identical to `0.174.0` across the hop set. Linux qualification uses
that provenance and the selected source review. The stdio smoke ran on Darwin.

## Selected path by hop

| Published point | Differential evidence |
| --- | --- |
| `0.175.0` | Account-wide quota can use a loaded thread's checked provider, or a configured usage endpoint, and spend control gains a unit. The first-party fallback keeps ChatGPT credentials on their configured path. The ordinary local read refactors rollout/SQLite selection and retains the missing-rollout refusal and history flag. The selected archive, restore and delete shapes hold. |
| `0.176.0` | Eligible approval defaults move toward manual review. Managed legacy sandbox admission checks the built-in profile and verifies a selected environment's exact roots before resolving an override. Separate catalogue reads for a named provider stop reusing the default cache. The default request still uses the active configured provider. The schema adds optional `clientTurnId` and experimental `useSearchMcp`. Routing and replay changes retain selected thread and turn IDs. |
| `0.176.1` | Selected source and normalized schemas retain the `0.176.0` inventory. Package and binary identity are recorded independently. |
| `0.177.0` | Retains protected metadata across resumed workers. Turn event and skill-dependent MCP discovery changes preserve selected IDs and schemas. Host policy can still refuse tools, and the adapter's policy continues to disable approval exchange and external search. |
| `0.177.1` | Selected source and normalized schemas retain the `0.177.0` inventory. |
| `0.177.3` | Bundled `gpt-6.3-astra` entry adds `persistent` to its effort options. The catalogue still reports model identifiers and non-empty effort strings. A bundled default does not replace the adapter's explicit model selection. |
| `0.177.4` | Selected source and normalized schemas retain the `0.177.3` inventory. |
| `0.178.0` | Saved-account management and recovery are separate operations. Startup config returns confirmation-required evidence if automatic recovery would clear an additional saved login. Stdio initialize activation, subscriber handling and turn projection change internally. Resume can expose `itemsRevision`; selected load and resume still use the legacy read/turn projections. Linux and macOS resolve overlapping workspace roots while preserving protected metadata. |
| `0.179.0` | `isolatedDynamicTools` is opt-in and defaults to false. Provider configuration is rechecked against managed policy. Default reviewer selection for eligible sessions can use auto-review. Retry now has a separate approval decision, while the selected `never` policy still refuses escalation and preserves the observer-only adapter handling. Sandbox alias handling retains write denials through the underlying native policy. |

## Authority and unmapped surfaces

- **Account and effective provider.** `account/read` and `account/updated`
  retain their selected shape for no-refresh signed-out read and account
  state notification. Account/workspace plan enums evolve independently of
  the prepared profile. Swallowtail does not request token refresh, account
  switching, or quota. The native selected `model/list` request uses
  `includeHidden: false` and omits `modelProvider`. Its default catalog
  revalidates the effective provider against managed configuration. Native
  thread-start identifies the configured provider alongside the selected
  model. A model reroute remains an upstream notification, with its schema
  stable across the hops, and does not change the prepared selection.
- **Entitlement and quota.** Provider usage URLs, quota units, rate limits,
  account plan types and bundled Astra metadata establish wire or packaging
  evidence. Actual availability and entitlement depend on the account,
  provider, managed policy and served catalogue. No account availability or
  quota was measured.
- **Skills.** `skills/list` and `skills/changed` retain their wire shapes.
  Effective plugin changes can trigger refresh and listing can filter the
  bundled settings skill. Skill mutations, local bundle selection and
  account skills remain outside the adapter route.
- **Restricted authoring.** The selected request uses `approvalPolicy: never`,
  read-only by default, or one approved writable root with external search
  disabled and a workspace-write turn policy with network access off and temp
  grants excluded. The adapter grants no approvals. Provider-owned reviewer
  selection, requirements and guarded sandbox retries do not authorize an
  escalation in the adapter. Exact selected roots and built-in path aliases
  remain bounded. Existing top-level `.aws` remains read-only. The Linux and
  macOS changes preserve denied metadata through canonical path comparisons
  and overlapping root projections. No new Windows runtime proof or process
  isolation claim follows from this evidence.
- **Continuity.** Optional turn IDs, revision tokens and image/metadata
  projection do not change the selected bounded legacy replay. The selected
  resume excludes turns. Native store `thread/delete` and attached-child
  preflight keep Research 502's behavior. Source review retains the existing
  read/recheck and writer-owned revision checks for retained model context
  without selecting new paginated operations.

## Sources

- [Official npm package](https://www.npmjs.com/package/@openai/codex)
- [Official GitHub release](https://github.com/openai/codex/releases/tag/rust-v0.179.0)
- [Research 502](./502-codex-exec-app-server-0-174-0-identity.md)
