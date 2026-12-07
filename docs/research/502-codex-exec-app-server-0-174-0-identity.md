# Codex Exec and App-Server 0.174.0 Identity and Currentness Qualification

Status: promoted.
Date: 2026-12-07.
Scope: `codex.exec`, `codex.app-server`, and the `codex.app-server` thread
lifecycle on `codex.cli` (Contract 029 one-family currentness). Research 502.

## Question

Can `codex.exec`, `codex.app-server`, and the app-server lifecycle claim extend
their maintained `AllowUnverified` ceilings from `0.171.0` through official
stable `0.174.0` (`0.172.0`, `0.173.0`, and `0.174.0`) on their existing
behavior revisions while keeping every selected route guarantee and approved
authority intact?

## Decision

- **`codex.exec.cli-window-2` (compatible extension):** Raise
  `CODEX_LATEST_QUALIFIED_VERSION` from `0.171.0` to `0.174.0`, extending
  maintained `0.156.0..=0.171.0` to `0.156.0..=0.174.0` on
  `codex.exec.jsonl-v1` (`Maintained`, `AllowUnverified`). Preserve claim id,
  baseline `0.80.0`, older segments, and all retained exclusions (`0.82.0`,
  `0.83.0`, `0.108.0`, `0.109.0`, `0.149.2`, `0.150.2`, `0.151.1`, `0.152.2`,
  `0.154.1`, `0.155.2`). `0.174.1` is the synthetic `UnverifiedNewer` point.
- **`codex.app-server.cli-window-2` (compatible extension):** Raise
  `CODEX_APP_SERVER_LATEST_QUALIFIED_VERSION` from `0.171.0` to `0.174.0`,
  extending maintained `0.159.0..=0.171.0` to `0.159.0..=0.174.0` on
  `codex.app-server.v2.protected-aws-workspace-roots`. Preserve claim id,
  baseline `0.80.0`, older segments, thread-catalogue floor `0.105.0`, and the
  same retained exclusions.
- **`codex.app-server.lifecycle-window-1` (compatible extension):** Keep the
  `0.140.0..=0.165.0` strict-descendant-hard-delete segment and extend
  `0.166.0..=0.171.0` to `0.166.0..=0.174.0` on
  `codex.app-server.lifecycle.v1.best-effort-descendant-restore`. `Restore`
  stays `TargetOnly`, `Delete` stays `ProviderHardDeleted` with
  `ProviderDefinedDescendants`, and no public operation, capability, affected
  scope, or diagnostic code changes.
- No adapter mapping change, new public operation, or milestone was needed.

## Method

Re-probed npm `@openai/codex` `latest` and GitHub `openai/codex`
non-prerelease releases on 2026-12-07. Both agree on `0.174.0` /
`rust-v0.174.0`. Ignored the current alpha channel (`0.176.0-alpha.35`) and
every beta/native dist-tag. Walked the three published stables after `0.171.0`:
`0.172.0`, `0.173.0`, and `0.174.0`.

Hashed and inventoried the wrapper tarballs and both native
`optionalDependencies` tarballs (`darwin-arm64` and `linux-x64`) for
`0.171.0`–`0.174.0`. The local host `codex-cli 0.174.0` Darwin ARM64 binary
(SHA-256 `5a636cfee64f3f39399a37ba9808fdeb737c6d90c5534dfa90deab7b8b9126c7`)
matches the official npm `0.174.0-darwin-arm64` CLI byte for byte. No
downloaded vendor binary was executed; no prompt, login, live session, or host
mutation occurred.

Fetched all four official tags (`rust-v0.171.0`–`rust-v0.174.0`) into run
scratch, reproduced the frozen `0.171.0` hashes, computed the complete
recursive source inventories, and derived per-hop changed-file sets. The source
tree grew from 10460 files at `0.171.0` to 10473, 10512, and 10656 files. The
selected `codex.exec` ledger keeps 23 feeding files and the selected
`codex.app-server` ledger keeps 37; every changed selected file is classified
in the fixtures.

## Identity

| Version | npm published | GitHub tag | Commit | Source files | Linux `bwrap` SHA-256 |
| --- | --- | --- | --- | --- | --- |
| `0.171.0` | 2026-11-20T00:51:29.762Z | `rust-v0.171.0` | `ccf9be8cc458bd6b8336fe84d68d8893f2691a5e` | 10460 | `91a245ea678a7ae6…` |
| `0.172.0` | 2026-11-24T00:09:39.503Z | `rust-v0.172.0` | `3d86e43b075adeba2193ec5c22ac92f55afd82e6` | 10473 | `512b7d47b27de10e…` |
| `0.173.0` | 2026-12-02T02:23:00.683Z | `rust-v0.173.0` | `fcff6f6317b59220fa4a928b10c8f75cc706960d` | 10512 | `da9054d94cd60449…` |
| `0.174.0` | 2026-12-04T02:12:08.941Z | `rust-v0.174.0` | `2d42293d1d32079068f1e4ed8aa70fdbf146ec01` | 10656 | `512b7d47b27de10e…` |

Full tarball digests, npm integrity strings, tag objects, per-version source
hashes, and complete per-hop inventories live in
`crates/swallowtail-adapter-codex/tests/fixtures/codex-exec-0.174.0/` and
`crates/swallowtail-adapter-codex/tests/fixtures/codex-app-server-0.174.0/`.

## Linux `bwrap` Provenance

Each new release's `bwrap-x86_64-unknown-linux-musl.sigstore` bundle verifies
against the current Sigstore Public Good TUF trusted root with the same
procedure as Research 487: the Fulcio leaf chain verifies at Rekor
`integratedTime`, the Rekor SET verifies against the trusted Rekor log key, the
hashedrekord body binds the exact npm `bwrap` SHA-256, and the Linux `codex`
binary embeds that digest. The OIDC certificate extensions bind
`https://github.com/openai/codex/.github/workflows/rust-release.yml@refs/tags/rust-v<version>`
and the exact tag commit. All four points keep byte-identical `bwrap` source
and vendored bubblewrap C files. `0.172.0` and `0.174.0` ship the same bwrap
bytes; `0.173.0` ships distinct bytes, all built by the same release workflow.
No provenance gate remains open for these points.

## Selected `codex.exec` Classification

Selected invocation: `codex exec --json --ephemeral --color never
--ignore-user-config --ignore-rules --skip-git-repo-check --sandbox read-only
--model <M> --config approval_policy="never" --config
shell_environment_policy.inherit="none" --config hide_agent_reasoning=false
--config show_raw_agent_reasoning=false --config web_search="disabled"|"live"
[--config model_reasoning_effort=...] [--config model_verbosity=...]
[--image ...] [--output-schema ...] -`.

- `codex-rs/exec/src/exec_events.rs` and the selected config value types are
  unchanged. `config_types.rs` gains only an unselected plugins default at
  `0.174.0`.
- `exec/src/lib.rs` changes the stderr log filter, delays managed-config
  resolution, and makes the headless approval default conditional on
  `--dangerously-bypass-approvals-and-sandbox`. The selected invocation passes
  `approval_policy="never"` and `--sandbox read-only` explicitly, so the
  selected decision path is unchanged.
- `exec/src/cli.rs` adds only a doc comment to unselected `--remote`.
- The `0.174.0` Linux bwrap rewrite restructures writable aliases and
  unreadable roots and seals synthetic mounts with `--remount-ro`; selected
  read-only exec still has no writable roots and retains
  `PROTECTED_METADATA_PATH_NAMES` including `.aws`.
- Seatbelt now uses only a prepared managed-network context; selected read-only
  exec has none and keeps the same policy.
- Managed configuration still comes only from host/MDM `requirements.toml`.
  `0.172.0`–`0.174.0` defer failed config-server discovery to later reads,
  retain a successful loader's refresh worker, and accept local `gateway`
  shorthand before merge. A missing OAuth grant remains fatal and
  non-interactive, mapping to the existing bounded
  `swallowtail.codex.exec.process_failed` path.
- Unselected additions stay unmapped: remote/trust flags, realtime voice,
  Guardian v3, structured dynamic-tool replies, startup OAuth, saved side
  chats, Daybreak propagation, and plugins.

## Selected `codex.app-server` Classification

Selected invocation: `codex app-server --listen stdio://`. Selected RPCs:
`initialize`, `initialized`, `model/list`, `thread/start`, `thread/resume`,
`thread/list`, `thread/read`, `thread/archive`, `thread/unarchive`,
`thread/delete`, `turn/start`, `turn/interrupt`, plus server requests
`item/tool/call`, `item/*/requestApproval`, `item/tool/requestUserInput`, and
selected turn/item/hook/lifecycle notifications.

- Protocol v2 changes are additive optional fields, new error variants, and a
  path-type migration that keeps the JSON string wire shape. `Thread.cwd` and
  `runtimeWorkspaceRoots` remain strings; the adapter's required-text
  projections are unchanged.
- Dynamic tool replies widen to an untagged union that still accepts the
  adapter's existing `{ success, contentItems }` response. The new
  `supportedResultFormat` request field is ignored by the adapter.
- `thread/delete` gains optional `savedSideChatIds`; the adapter sends only
  `threadId`. At `0.174.0` the store preflight treats a child included in the
  same deletion set as internal, while a root-only selected delete still
  refuses before effect when an external attached child exists and keeps
  `ProviderDefinedDescendants` as the affected scope.
- `thread_lifecycle` retires prior resume replays and restores evicted MCP
  results; selected resume responses, pages, and item payloads keep their
  shape. `history_revision` remains byte-identical through `0.174.0`.
- `thread/processor` path conversion, loaded-snapshot metadata, search errors,
  and live-writer projection changes are internal. Ordinary listing still
  applies `EXCLUDE_ATTACHED_THREADS`.
- The `0.166.0` best-effort descendant restore milestone continues unchanged
  through `0.174.0`; `Restore` remains `TargetOnly`.

## Sources

- [Official npm package](https://www.npmjs.com/package/@openai/codex)
- [Codex `0.174.0` source tag](https://github.com/openai/codex/tree/rust-v0.174.0)
- [Research 487](./487-codex-exec-0-171-0-identity.md)
- [Research 488](./488-codex-app-server-0-171-0-identity.md)
- [Research 467](./467-codex-attached-child-lifecycle-and-paginated-resume.md)
- [Research 463](./463-codex-exec-app-server-0-165-0-identity.md)
- [Research 452](./452-codex-exec-app-server-0-164-0-identity.md)
