# Changelog

All notable Swallowtail changes are recorded here. Releases are source-only
annotated Git tags from the canonical repository.

## [Unreleased]

### Added

- macOS hosts can opt into a source-built, digest-pinned process-group owner
  that signals its own group when the host exits. See the
  [bundling guide](docs/guides/macos-process-owner.md).

### Changed

- `scripts/verify-source-consumer.sh` runs its consumer Cargo commands with a
  private `CARGO_HOME` inside its run-owned temp root, so local `file://` Git
  fetches no longer collect in the shared Cargo Git cache. Hermetic fixtures in
  `scripts/tests/source-consumer-isolation.sh` cover clean and snapshot sources
  and injected failures.

### Fixed

- Start the private macOS process-group owner with only its three null stdio
  descriptors so it cannot retain the host's inheritable locks.

## [0.11.2] - 2026-12-27

See the [0.11.2 release notes](docs/releases/0.11.2.md) for compatibility, upgrade, and rollback.

### Added

- Export `codex_native_command_approval_extension()` and the accept, decline,
  and cancel constants for initial local native command approval callbacks.
- Add `prepare_signed_in_read_only_trusted_project_session` for exact Codex
  app-server `0.179.0`, with a read-only lease, native read-only policy and
  mode-bound resume under reviewed ambient host authority.
- Add opt-in `discover_native_context` and `revalidate_native_context` to
  signed-in Codex trusted-project sessions on app-server `0.179.0` and Unix
  hosts. Both modes match reported root instructions and caller-selected
  skills against leased files. The evidence withholds the path of a reported
  outside instruction file and leaves its provenance and model skill
  invocation unverified. Regression coverage pins refusal when a reported
  skill path differs from the checkout link's lexical target.

## [0.11.1] - 2026-12-27

See the [0.11.1 release notes](docs/releases/0.11.1.md) for compatibility, upgrade, and rollback.

### Fixed
- Fix registered-tool Claude SDK sessions that failed before their first prompt because the SDK sends `server/discover` ahead of `initialize`. The registered-tool proxy now answers a well-formed request for an unsupported method with a correlated JSON-RPC `-32601`, so the courier keeps its session. Supported methods and public API are unchanged ([Contract 063](docs/knowledge/contracts/063-registered-tool-operation-bridge.md)).
- Fix Claude SDK activity for registered tools. Calls to a tool in the session's registered selection now report `ConsumerOwnedTool` from start to completion instead of `ProviderOwnedTool`. Native, foreign, unselected and lookalike tools stay provider-owned. Labels, ids, disclosure, admission and public API are unchanged ([Contract 063](docs/knowledge/contracts/063-registered-tool-operation-bridge.md)).

## [0.11.0] - 2026-12-26

See the [0.11.0 release notes](docs/releases/0.11.0.md) for compatibility, adoption, and rollback.

### Added
- Add opt-in same-host registered-tool resume to `claude-agent.sdk` (`with_same_host_registered_tool_resume`). It needs verified owned-tree cleanup, which no shipped host supplies, so the shipped `LocalProcessHost` still refuses ([Contract 063](docs/knowledge/contracts/063-registered-tool-operation-bridge.md)).
- Add opt-in incremental assistant text (`with_incremental_text`) and native trusted-project selection (`with_trusted_project`) to `claude-agent.sdk`, on exact SDK `0.3.337` / native `2.1.337` only.
- Add `ClaudeAgentSdkSessionHandle::auth_evidence()`, a local launch snapshot separating the host-selected profile, whether this launch named an API-key source (`ClaudeAgentSdkApiKeySource`), and effective billing (`EntitlementMetering::Unknown` on every maintained SDK pair because no supported pre-prompt billing signal exists).
- Add `ClaudeAgentSdkPackageNativePair::maintained()`, which lists every current pair. `MAINTAINED` keeps its released fifty.
- Add a credential-free Codex ChatGPT account and model preflight (`preflight_chatgpt_model`) on exact app-server `0.179.0`. A passing check returns `Unverified`.
- Add opt-in strict Codex turn observation (`with_strict_turn_observation`) on exact app-server `0.179.0`.
- Add opt-in native trusted-project preparation (`CodexPreparedIntegration::prepare_trusted_project_session`) on exact local `codex.app-server` `0.179.0` for local unauthenticated access only, supporting `ProviderApprovalPolicy::Never` or `ConsumerMediated` initial local command callbacks after unmasked null account and auth-status startup checks. Test-only fixtures (`#811`) also verify synthetic managed ChatGPT sign-in refusal at those gates without activating signed-in native sessions.
- Add `CodexPreparedIntegration::prepare_signed_in_trusted_project_session()`, `CodexPreparedSignedInTrustedProjectSession`, `CodexSignedInTrustedProjectSessionHandle`, and `CodexSignedInAuthEvidence` for explicitly opted-in ordinary signed-in native trusted-project sessions on exact `codex.app-server` `0.179.0` using an existing first-party Codex-managed ChatGPT login. First-party config/endpoint and coherent unmasked auth observations are rechecked before open, resume, and turn dispatch; observable drift fails closed and expires pending approval grants; pre-prompt `auth_evidence()` exposes redacted attachment-bound observations with explicitly unknown account continuity, entitlement, and effective metering; verified MP-06 preflight, local unauthenticated native preparation, and all defaults remain unchanged.

### Changed
- Qualify Codex app-server and its lifecycle through `0.179.0`, excluding tag-only `0.177.2` (Research 513).
- Extend the restricted Claude Agent SDK package and native windows through `0.3.356`/`2.1.356`, with exact published pairs and explicit gaps (Research 516).
- Include the registered-tool bridge's cleanup result in the Claude SDK session close outcome.

### Fixed
- Deny unanswered Claude SDK tool approvals when their turn is interrupted, and reject late grants.

## [0.10.0] - 2026-12-12

See the [0.10.0 release notes](docs/releases/0.10.0.md) for compatibility, migration, and rollback.

### Breaking
- Cut `claude-agent.acp` (`swallowtail_adapter_acp::CLAUDE_AGENT`), its version
  claims, tests, fixtures, example, and matrix/guide entries per the
  2026-12-11 ruling on Research 511, and open the `0.10.0` minor line with new
  API, route, dependency, and removal baselines.
- Cut `kimi-code.acp` and its descriptor, version claims, fixtures, example,
  and guide and matrix entries per the 2026-12-11 ruling on Research 512.

### Fixed
- Distinguish working-resource read failures from invalid UTF-8, tighten testkit lease checks, and correct an idioms assertion (#428).

## [0.9.0] - 2026-12-11

See the [0.9.0 release notes](docs/releases/0.9.0.md) for compatibility, migration, and rollback.

### Breaking
- Remove the shared APIs left behind by the 0.8 route cuts: direct-tool continuation, provider-run checkpoints and reconciliation, recovered-resource cleanup, realtime and rollover, retired model-serving and artifact APIs, and unused credential, provider-agent, model-catalogue, billing, quota and rate-limit records. The API snapshot is `release-baselines/public-api-0.9.0/`.
- Require host access-profile evidence before sign-in completion stores credentials. The runtime checks the bound account, endpoint audience, mechanism and billing. Async completion now returns the session on failure, as synchronous completion does.
- Mark extensible core enums `#[non_exhaustive]`. Exhaustive matches need a wildcard arm.
- Freeze a session resume binding's attachment fingerprint when it is issued, imported or restored. `SessionResumeBinding::new` and `resource_free` take the issuing plan, `without_model` is removed, and `accepted_by` reissues a binding under an accepting plan. `with_idiom_source` and `IdiomSessionOption::new` take an `IdiomSourceRef`.
- Require the remote ACP connect endpoint reference to be the plan's instance target (`EndpointRef::from_instance_target`).
- Build configured instances from named required fields.

### Added
- Add the `swallowtail-protocol-sse` package. Chat, HTTP and remote ACP share its SSE framing.
- Add an opt-in durable store host service with stable per-instance identity, exclusive process custody, and separately authorized generation deletion.
- Add an opt-in durable owned OpenCode profile for exact `2.4.5` and `2.4.6`. It restores a settled session with bounded replay and continues under the host-enforced per-prompt gateway budget ([Contract 042](docs/knowledge/contracts/042-harness-managed-recovery-and-active-turn-reattachment.md)).
- Add `swallowtail_runtime::prelude` and `InteractiveSessionHandle::reasoning_effort`.

### Changed
- Scope Claude SDK interrupt and Pi SDK abort, steering, and follow-up to the originating turn. A successor start returns busy while a control is in flight.
- Let a newer Claude Agent SDK Node that passes the sidecar floor open only as observed `UnverifiedNewer`, with its version recorded.
- Bind Pi sidecar source identities to the crate version (`swallowtail-pi-sdk-sidecar@<crate version>`).
- Classify `opencode.http` session import as import-only in the route-matrix summary, per Contract 046.
- Lint the maintained shell scripts with shellcheck, the Python scripts with Ruff, and the GitHub workflows with actionlint, all pinned in `config/pins.env`. `effigy lint:deps` joins `qa` and CI, and `cargo deny check bans` runs beside the other dependency checks and denies wildcard version requirements.
- Deny `unwrap_used` and `expect_used` in library code. Locks follow one poison policy: they recover rather than panic, through the new `swallowtail_core::sync` helpers.
- Retire the frozen v0.5.4 route-ledger checks from the release front-door check, so each release note lists its package and route inventories in full.
- Give idioms the host clock in whole seconds and enforce the option's maximum. The prepared plan binds the maximum through the new `IdiomSource` and `IdiomMaximum` capability constraints.
- Reject two versions on one interface axis at preflight, and keep the changed dimension on `StalePreflightPlan`.
- Apply SemVer precedence to semantic ranges and exclusions, and keep exact pins' build identity. Validate idiom text against field-specific limits.
- Give Pi shutdown and acknowledgement windows and Codex teardown waits their intended 500 ms. The Pi sidecar process, pump and leases stay under host-owned cleanup when a caller drops an operation.
- Let HTTP callers configure the per-event bound of a successful SSE stream.
- Align focused Codex test selectors with their current proof, and fail validation when an Effigy nextest filter matches no test.

### Removed
- Remove the retired Pi installed-binary probe and its unused feature.

### Fixed
- Fix bugs found in the level-up review. The JSON-file lifecycle store fsyncs its file and directory and removes a failed staging file. A failed ACP `session/cancel` can be retried. Remote ACP cancel and close interrupt a hung send when no deadline is set. Duplicate captured HTTP response headers keep every value. A failed Claude Agent resume unregisters its turn. Generic ACP reports a release that did not come back clean as cleanup evidence.
- Bind ACP cancellation to the active prompt, settle dropped turn starts before session reuse, and reply to permission callbacks before sending `session/cancel`.
- Remote ACP close reports failed cleanup when the HTTP `DELETE` or WebSocket close frame fails.
- Bind prepared Codex launches to the probed executable artifact, apply exec deadlines during startup, and retain cleanup evidence on startup failure.
- Return typed errors when Claude Agent SDK session operations lack required host ports, and release rejected working-resource leases during a failed open.
- Reject missing Pi turn host services and retain cleanup diagnostics when sidecar startup fails.
- Distinguish cancellation from deadline expiry during OpenCode owned startup, and keep cleanup failure evidence in the open error.
- Keep inline attachment leases and Codex exec attachment and schema leases in host cleanup custody when preparation or release is dropped.
- Collapse Pi SDK sidecar response delivery into one queued path, and bound the previous turn's deadline-watcher reap by the next turn's deadline.
- Wake local process waiters and output readers after releasing the state lock, preserve cleanup evidence when local process supervision fails to start, and keep the first published wait result in scripted process fixtures.
- Give JSON lifecycle stores one writer per document, and keep the open handle in step with a committed rename when directory sync fails.
- Wake every future waiting on a `OneShotSignal`.
- Deliver valid chat, HTTP and remote ACP SSE records before a terminal decode error, independent of chunking. Mixed LF and CRLF delimiters work across chunks.
- Let generic ACP use the full event buffer. On semantic overflow, deliver accepted events in order, then surface `swallowtail.event_buffer_rejected` and report `RuntimeFailed` while cleanup joins.
- Retain completed activity IDs within an operation-wide budget, so later reuse fails closed.
- Disable automatic HTTP/2 retries for remote ACP and clarify that a send success confirms queue acceptance only.
- Refuse unrepresentable temporary filesystem resource paths before creating or registering their directories.

### Security
- Check the bearer before the operation-bridge listener routes a request, and cap concurrent connections.
- Bind OpenAI-compatible catalogue and chat requests to the verified host grant and its credential audience. Keep the request URL out of prepared-operation debug output.
- Bind working-resource I/O leases to the issuing host and enforce byte limits while reading.
- Bound expired remote ACP affinity cookies.
- Require the issuing host lifecycle for a reserved task handoff, even when two local host compositions share an execution-host ID.

## [0.8.0] - 2026-12-08

See the [0.8.0 release notes](docs/releases/0.8.0.md) for compatibility, migration, and rollback.

### Breaking
- Narrow the workspace to 16 packages and 18 production routes: five specialised routes, twelve generic ACP descriptors and one `openai-compatible.chat` route. Removed routes and packages are listed in `release-baselines/removals-0.8.0.txt`; pin `v0.7.1` to keep one.
- Replace the dedicated Goose, Kiro, Cline, Deep Agents, Copilot CLI, Gemini CLI, Cursor, Grok and Kimi adapters with descriptors in `swallowtail-adapter-acp`.
- Replace the Ollama, llama.cpp, Kimi Platform and Alibaba Model Studio adapters with `swallowtail-adapter-openai-compatible`, and retire owned llama.cpp serving.
- Require OpenCode `2.4.5` or `2.4.6` on `opencode.http`. The 1.x HTTP window and structured runs retire; v2 has no inline JSON Schema input. Attached servers no longer open, load or resume interactive sessions.
- Retire the guarded `claude-agent.acp` launch (the generic descriptor stops at `0.100.0`), 1.x `opencode.acp`, `claude-code.headless`, `claude-code.response-only` and `pi.rpc`. `opencode.acp` has no qualified release and fails closed.

### Added
- Add the `CLAUDE_AGENT`, `OPENCODE` and `OH_MY_PI` (`omp acp` `18.3.4`) generic ACP descriptors.
- Add an owned Darwin arm64 `opencode.http` session entry with explicit `ManagedAllowed`, a gateway request limit per prompt (three by default), native retry timing and refusal of excess requests before forwarding.
- Add opt-in Pi SDK sidecar wire v2 for 1 MiB PNG prompts and prompt rejection before the caller deadline. v1 plans keep wire v1.

### Changed
- Qualify `codex.exec`, `codex.app-server` and the app-server lifecycle through `0.174.0` (Research 502).
- Extend the Claude Agent SDK package and native windows through `0.3.337`/`2.1.337`. From `0.3.333` the SDK delivers declared stdio MCP servers during initialize.
- Qualify Pi SDK `1.2.0` through `1.8.0` on both sidecar wires, with preparation pinned at `1.8.0`.
- Qualify OpenCode HTTP `2.4.6` alongside `2.4.5`. A server that switches qualified release after preparation reports `swallowtail.opencode.v2.binding_mismatch`.
- Scope Contract 029 currentness by route tier and record each route's disposition.
- Keep only the release baselines the gates read; older baselines, registry-candidate evidence and uncited research are recovered from their tags.
- Record the authorized `v0.7.1` source tag, hosted CI run, and post-tag consumer verification.

### Removed
- Remove the Antigravity adapter and routes (operator ruling, 2026-12-07), the hosted API, realtime, headless and other cut routes, and the OpenAI and xAI auxiliary catalogues.

### Fixed
- Accept Pi's started-prompt callback and keep internal system messages out of typed session replay.

### Security
- Update `serde_json` to `1.0.157` for RUSTSEC-2026-0649 and RUSTSEC-2026-0650, allowing the Zlib licence for `foldhash`.
- Retire the `chrono` maintenance exception: `cbor-diag` `0.1.13` drops the chrono date path, so `cargo-deny` no longer ignores RUSTSEC-2026-0543.

## [0.7.1] - 2026-11-28

See the [0.7.1 release notes](docs/releases/0.7.1.md) for compatibility, upgrade, and rollback.

### Added
- Qualify `@agentclientprotocol/claude-agent-acp` `0.107.0` through `0.113.0` on the checked guarded Linux x64/Darwin arm64 route (`claude-agent.acp.guarded-permission-inheritance-v8`, Research 493), failing closed on 0.111+ `startAroundRefusedMcpServers`, vetoing 0.113 `RemoteControlAtStartup`, and denying 0.113 `plugin-command.js` `child_process` invocation.
- Extend `claude-agent.acp` `client_mcp_servers` HTTP MCP live honouring to exact guarded `0.106.0` (Research 492) and exact guarded `0.113.0` (Research 494) alongside `0.79.0` and `0.81.2`.

### Changed
- Refresh `Cargo.lock` to the latest compatible versions while holding the qualified Bedrock SDK graph (Research 476), the chrono maintenance disposition crates, and `serde_json` `1.0.151` at their recorded pins.
- Take outstanding private dependency majors: `agent-client-protocol` and `agent-client-protocol-http` `=2.0.0` to `=5.6.1`, `async-tungstenite` `=0.34.1` to `=0.35.0`, `base64` `0.22` to `0.23`, `getrandom` `0.2` to `0.4`, `nix` `0.31` to `0.32`, and `sha2` `0.10` to `0.11` (with `hex` `0.4`). The ACP SDK stays private to `swallowtail-transport-acp-remote`; Contract 035 records its normalization changes. No public API or MSRV change.
- Move Swallowtail's repo-local `@agentclientprotocol/claude-agent-acp` sidecar pin from `0.81.2` through `0.106.0` to `0.113.0` (`package.json`, `package-lock.json`, and `http_mcp_live_gate`) and rewrite `http_mcp_live_gate` for the checked guarded launch.
- Record the authorized `v0.7.0` source tag, hosted CI run, and post-tag consumer verification.

### Fixed
- Fix turn-end `session_info_update` race, manifest overlap checks, remote-control guard, and mode `0o700` live-gate stage directories in `swallowtail-adapter-claude-agent` and `swallowtail-host-local`.
- Update `cookie` in `Cargo.lock` to clear a security advisory, and clear validation and retained-evidence papercuts.

## [0.7.0] - 2026-11-23

See the [0.7.0 release notes](docs/releases/0.7.0.md) for compatibility, upgrade, and rollback.

### Compatibility
- qualify `qwen.headless` through official npm `latest` `0.26.6`, walking the
  four published stable hops `0.26.3` through `0.26.6` after Research 465's
  `0.26.2` ceiling, on the existing `qwen-code.headless.package-window-2`
  claim and `qwen-code.headless.v0.21.15-reasoning-control` behavior. The
  maintained segment is `0.22.0..=0.26.6`; there are no interior gaps in the
  window, and unpublished `0.20.2`, `0.21.16`, `0.22.4`, `0.23.5`, and
  `0.25.4` stay excluded. Every hop keeps selected argv, stream-json result
  subtypes, permission flow, approval mode, and the SSH workspace guard; npm
  SLSA provenance binds each tarball to the release checkout and the
  tag-to-SLSA delta stays version metadata only. The `0.26.3` workflow-mode
  option, control subtypes, and capability booleans stay unselected, and the
  initialize dispatch changes do not touch the route's single per-child
  handshake. This record bounds the experimental unified agent loop when a
  delegated environment or existing settings opts in (`0.26.6` source: same
  stream-json adapter, same abort routing, same permission scheduler, and
  frozen `--max-tool-calls`/`--max-session-turns` bytes) on frozen
  reviewed-file identity — core `config.ts`, `nonInteractiveCli.ts`, and
  `settingsSchema.ts` with mutation-checked opt-in, cancel, permission, and
  budget snippets — freezes the
  `dashscope-source-config.ts` feeding-file identity byte-identical since
  `0.26.2`, and preserves the reviewed `autofix_pr` status/attended/acting
  boundaries on a frozen `autofix-pr.ts` — the `0.26.5`+ `in_place` watches
  refuse unattended grants —
  with the exclusion-set decision unchanged. Baseline `0.19.11`, the
  deprecated segments, exact `0.21.15`, plan through `0.22.3`, and reasoning
  and budget selections stay put. No stable newer than `0.26.6` was
  published at the 2026-11-03 observation. Research 465's frozen
  observation-time fields are date-qualified, not rewritten. See Research
  475.
- qualify `goose.acp` through official GitHub stable `1.57.0` as a compatible
  extension (Research 474). The claim preserves baseline `1.50.1`, claim id
  `goose.acp.release-window-1`, behavior revision
  `goose.acp.stdio-v2.auth-required`, and `AllowUnverified`, and now maintains
  eight exact published points `1.50.1` through `1.57.0`; the unpublished
  interstitial points through `1.56.1` stay incompatible and synthetic
  `1.57.1` stays `UnverifiedNewer`. Identity freezes the single
  `1.56.0` → `1.57.0` hop with exact Darwin ARM64 asset identity and complete
  recursive tag trees whose four earlier manifests reproduce Research 456 byte
  for byte. Typed `auth_required` failures keep their code and message and
  gain only an error `data` payload the ACP decoder drops; prompt error
  detection moves post-stream; the reverse-direction client fs/terminal tool
  bridge is removed; and ACP-aware tool-update suppression reverts to the
  1.55.0 field shape. Generic provider errors and system-prompt render
  failures now fail the `session/prompt` RPC through the post-stream mapping
  instead of ending with streamed error content or the fallback prompt, and
  compaction failures emit error-kind messages the same mapping surfaces;
  the adapter reports all of them through its existing bounded failure
  classes. The selected closure adds `crates/goose/src/model_config.rs`
  because `session/new` provider and model resolution moved there with the
  same host-config default path, plus five prompt-lifecycle files on the
  reply pipeline classified per hop back through 1.53.0. Prerelease
  `v2` tags exist on the provider repository without a `v2` stable release and
  stay outside the stable channel. See Research 474.
- qualify `claude-code.headless` and, separately,
  `claude-code.response-only` through official stable `2.1.317` on their
  existing revisions (Research 473). Headless extends maintained
  `2.1.287..=2.1.317` on private `claude-code.headless.stream-json.v2`;
  response-only extends maintained `2.1.282..=2.1.317` on
  `claude-code.response-only.stream-json.v3`. Claim ids, baselines, deprecated
  segments, `AllowUnverified`, and the maximum-turn exact-version set stay.
  npm `latest`, npm `next`, and GitHub latest stable agree; npm `stable` is
  the delayed `2.1.311` channel. The single published hop from `2.1.316` adds
  no CLI option, changes no selected surface: the settings-hook decisions,
  safe-mode isolation, init fields, strict empty MCP, and forked-stream
  description keep every decision token, with only identifier remangling,
  chunk hashes, and the version banner differing, and three surfaces
  byte-identical. The extraction tooling reproduces every frozen `2.1.316`
  window byte-for-byte before reading `2.1.317`. `2.1.317` adds the
  flag-gated `cc-plugin-privacy` builtin whose `tool.check` hooks cover web
  and shell tools neither route selects; it contributes no MCP server.
  `2.1.318` is `UnverifiedNewer`, and the two routes stay separate from
  `claude-agent.acp` and `claude-agent.sdk`.
- qualify `claude-agent.sdk` through npm `latest`/`next` `0.3.317` and its exact
  embedded native `2.1.317` as a compatible extension of the retained coupled
  `0.3.284`/`2.1.284` baseline (Research 472). The package claim stays baseline
  `0.3.284` with claim id `claude-agent.sdk.package-window-1`, QualifiedOnly
  posture, behavior revision `claude-agent.sdk-v1`, and no exclusions; the
  native claim mirrors it to `2.1.317`. Every published hop `0.3.296` through
  `0.3.317` is qualified point-for-point; the unpublished `0.3.297`, `0.3.298`,
  and `0.3.313` points and their native mirrors are explicit claim exclusions
  (so they assess incompatible on the claims themselves) and stay outside the
  finite maintained pair map, and nothing is published after `0.3.317`. The
  default pair stays `0.3.293`/`2.1.293`, the
  registered-tool live point stays exact `0.3.259`/`2.1.259`, and the Node
  `22.23.2..=22.23.3`, wire, and sidecar source axes are unchanged. Identity
  tokenized each published `sdk.mjs` bundle with an exact per-hop string
  ledger: the option defaulting, selected `Query` method bodies, argv builders,
  and `SIGTERM`/`SIGKILL` cleanup bodies are identical at every hop, no route
  flag literal was added, removed, or changed, and the added non-builder
  `--` strings are SDK-internal git/cache constants plus a nested-session argv
  detection predicate. New declarations (hook `onFailure` gates, new message
  variants, cache-creation usage splits, settings rows) sit outside the
  sidecar's configuration and projection. See Research 472.
- qualify `claude-agent.acp` through official stable `0.100.0` as a compatible
  extension of `claude-agent.acp.initialize-meta-extensions-v7` (Research 469,
  470, and 471). The maintained segment is `0.66.0..=0.100.0`. Baseline
  `0.53.0`, claim id `claude-agent.acp.window-2`, the seven milestones,
  exclusions `0.52.0` and `0.58.0`, and `AllowUnverified` stay. The published
  stable hops after `0.98.0` are `0.99.0`, `0.99.1`, and `0.100.0`; `0.100.1`
  is `UnverifiedNewer`. Failure codes move to protocol error codes the adapter
  already maps to one rejected-request class; the model config option always
  lists `currentValue`; prompt content-type validation, config value-type
  checks, per-session config serialization, MCP-server-failure transcript
  text, a clear-context `usage_update` site, and a command-name filter all sit
  inside already-decoded classes and kinds. A protocolVersion 1 client still
  gets the v1 agent; background work and paused statuses stay v2-only.
  `session-ultracode` is reclassified mapped-adjacent because it reaches
  `configOptions`. HTTP MCP live honouring stays exact `0.79.0` and `0.81.2`.
  The repo-local pin stays `0.81.2`. Claude Code and `claude-agent.sdk` claims
  stay on their existing bounds.
- qualify `claude-code.headless` and, separately,
  `claude-code.response-only` through official stable `2.1.316` on their
  existing revisions. Headless extends maintained `2.1.287..=2.1.316` on
  private `claude-code.headless.stream-json.v2`; response-only extends
  maintained `2.1.282..=2.1.316` on `claude-code.response-only.stream-json.v3`.
  Claim ids, baselines, deprecated segments, `AllowUnverified`, and the
  maximum-turn exact-version set stay. npm `latest` and GitHub latest stable
  agree; npm `stable` is the delayed `2.1.309` channel. The published hops are
  `2.1.314`, `2.1.315`, and `2.1.316`; `2.1.313` was never published and joins
  the exclusion list, and `2.1.315` has no public tag or release. The selected
  argv, stream-json help lines, v2 hook decisions, init fields, strict empty
  MCP, and safe-mode plugin filter are unchanged, and the two routes stay
  separate from `claude-agent.acp` and `claude-agent.sdk`. npm `next` advanced
  to `2.1.317` during the run; it is not the official stable and stays
  `UnverifiedNewer`. See Research 466.
- qualify `oh-my-pi.rpc` through official stable `18.13.2` on the existing
  `oh-my-pi.rpc-v2-v18.0.0` revision (Research 461). npm `latest` and GitHub
  latest stable agree. Maintained `18.0.0..=18.13.2` keeps claim id
  `oh-my-pi.rpc.package-window-2` and `AllowUnverified`. The retained
  `17.2.9..=17.4.2` segment, unpublished gaps `18.0.2`, `18.1.7`, `18.4.7`,
  and `18.6.2`, incompatible `17.4.3`/`17.4.4`, and the frozen `17.2.9`
  decoder corpus stay. `18.13.3` is `UnverifiedNewer`. The selected 14
  commands, tool schemas, frame caps, schemes, and startup fields stay.
  `18.13.2` adds unselected `abort_branch_summary`, `dictation_start`,
  `dictation_stop`, `navigate_tree`, and `set_label`. Optional `input.secret`
  and `PromptError.code` `cost_cap` stay unmapped. `pi.rpc` and
  `pi.sdk-sidecar` are untouched.
- qualify `qwen.headless` through official stable `@qwen-code/qwen-code`
  `0.26.2` on the existing `qwen-code.headless.package-window-2` claim and
  `qwen-code.headless.v0.21.15-reasoning-control` behavior. The maintained
  segment is `0.22.0..=0.26.2`, excluding unpublished `0.22.4`, `0.23.5`,
  and `0.25.4`. The `0.26.1` to `0.26.2` hop keeps selected argv, stream-json
  result subtypes, permission flow, approval mode, and the SSH workspace
  guard. The experimental unified agent loop defaults off but ambient settings
  or environment can enable it. The reachable `autofix_pr` tool permits status
  and attended; acting commands ask and headless asks are denied. It stays
  unmapped and the exclusion set stays unchanged. Baseline `0.19.11`, the deprecated segments, exact
  `0.21.15`, plan through `0.22.3`, and reasoning and budget selections
  stay put. `0.26.3` is `UnverifiedNewer`. See Research 465.
- retain Codex exec, app-server and lifecycle qualification through `0.164.0`.
  Official stable `0.165.0` remains `UnverifiedNewer` pending the Linux shipped
  bwrap provenance gate. Research 463 retains the identity and the gate;
  Research 467 qualifies the selected attached-child delete and paginated
  resume behaviour without moving a ceiling.
- qualify the selected Codex attached-child lifecycle and paginated resume
  against the frozen `0.165.0` tag sources (Research 467). The new guard refuses
  `thread/delete` before effect when any candidate root or descendant has an
  attached child — including externally forked, imported, restored, or archived
  ones — and repeats the check under writer ownership. The guard belongs to the
  provider's local thread store, which is the default and the only store that can
  create attached children; the adapter selects no store and sets no Codex
  configuration. The adapter keeps
  reporting `failed_before_effect`, sends no deletion notification, and confirms
  no deletion strength; the applied path still deletes exactly the computed
  strict descendant subtree. Ordinary listing hides attached children and the
  adapter never widens it, so a hidden child makes deletion terminally refuse
  through this route; removing that needs a separately ruled consumer-visible
  change. Paginated `thread/resume` reuse is admitted only for an unchanged
  rollout revision rechecked at the config recheck and again under writer
  ownership, so the selected request restores the same model context as the
  `0.164.0` reload. Those reuse, stale-fallback, and concurrent-history effects
  are frozen from source only and carry no runtime claim. No capability,
  diagnostic, behavior revision, or range claim changes.
- qualify `codex.exec` and `codex.app-server` through official stable
  `0.164.0` on the existing JSONL and protected-aws behavior revisions.
  The published hops `0.162.0`, `0.162.1`, `0.163.0`, and `0.164.0` keep
  the selected argv, JSONL events, sandbox policy, initialize, catalogue,
  and archive/delete shapes. Native `darwin-arm64` and `linux-x64` tarballs
  were hashed and inventoried; archive/unarchive/delete handlers were traced
  in `thread_processor.rs`. Per-tag source digests bind `message_processor.rs`,
  `v2/model.rs`, and `linux-sandbox` bwrap/`linux_run_main`. Dispatch adds
  only unmapped methods; selected arms remain. The `0.164.0` Linux
  `ProtectedCreateMonitor` removal is unused-path cleanup: missing `.aws`
  and sibling metadata stay synthetic empty RO mounts, and selected exec
  read-only never armed the monitor. Optional turn and thread fields stay
  unmapped. Unpublished gaps, including `0.155.2`, stay incompatible.
  `0.165.0-alpha.1` is ignored. See Research 452.
- qualify `qwen.headless` through official stable `@qwen-code/qwen-code`
  `0.26.1` on the existing `qwen-code.headless.package-window-2` claim and
  `qwen-code.headless.v0.21.15-reasoning-control` behavior. The maintained
  segment is `0.22.0..=0.26.1`, excluding unpublished `0.22.4`, `0.23.5`,
  and `0.25.4`. Baseline `0.19.11`, the deprecated segments, exact
  `0.21.15`, plan through `0.22.3`, and reasoning and budget selections
  stay put. See Research 454.
- raise the `ollama.attached` maintained ceiling from `0.40.1` to official
  GitHub stable `0.40.11` on the existing
  `ollama.native-text-v1.manifest-list-runner` revision. The ten published
  patch hops stay on the same claim, baseline, exclusions, and
  `AllowUnverified` posture. From `0.40.2`, `/api/tags` lists only the
  preferred manifest-list child; from `0.40.3`, the compatibility-migration
  call is commented out. Synthetic `0.40.12` is the first `UnverifiedNewer`
  point. See Research 448.
- freeze `antigravity.catalogue` identity through official stable `1.4.7`
  without extending qualification. The claim stays one maintained segment
  `1.1.9..=1.3.1` on `antigravity.catalogue.cli-1.1.8-artifact-1.1.9-v1`,
  claim `antigravity.catalogue.release-window-1`, and `AllowUnverified`.
  Unpublished `1.2.18` stays excluded. Published hops `1.3.2` through
  `1.4.7` and unpublished `1.3.7`/`1.3.8`/`1.3.9` stay `UnverifiedNewer`
  (Q-005; Contract 029 Artifact Authority). Owning adaptation
  `antigravity.catalogue.artifact-authority-through-current-official` on
  the `version-currentness` lane owns qualifying the then-current official
  stable. `antigravity.headless` stays at exact `1.2.11`. See Research 449.
- qualify `claude-code.headless` and, separately, `claude-code.response-only`
  through official stable `2.1.312`. Headless keeps deprecated
  `stream-json.v1` on `2.1.220..=2.1.286` and maintained `stream-json.v2` on
  `2.1.287..=2.1.312`. Response-only keeps its three segments and extends
  maintained `stream-json.v3` through `2.1.312`. Both stay `AllowUnverified`,
  keep their baselines and claim ids, and exclude unpublished `2.1.244`,
  `2.1.249`, `2.1.253` through `2.1.256`, `2.1.262`, `2.1.264`, `2.1.279`,
  `2.1.297`, and `2.1.298`. `2.1.311` and `2.1.312` qualify on the existing
  behavior revisions. `2.1.313` is `UnverifiedNewer`. The optional
  maximum-turn gate stays on the Research 226 set. Research 459 extends
  Research 445. `cc-plugin-claude-platform`, registered from `2.1.311`, stays
  unselected: print mode fails its interactive availability gate. Claude Agent ACP and the
  Claude Agent SDK stay on their own claims.
- qualify `claude-agent.acp` through official stable `0.98.0` as a compatible
  extension of `claude-agent.acp.initialize-meta-extensions-v7` (Research 460).
  The maintained segment is `0.66.0..=0.98.0`. Baseline `0.53.0`, claim id
  `claude-agent.acp.window-2`, the seven milestones, exclusions `0.52.0` and
  `0.58.0`, and `AllowUnverified` stay. `0.99.0` is `UnverifiedNewer`. A
  protocolVersion 1 client still gets the v1 agent. HTTP MCP live honouring
  stays exact `0.79.0` and `0.81.2`. The repo-local pin stays `0.81.2`.
  Claude Code and `claude-agent.sdk` claims stay on their existing bounds.
- qualify only `cursor-agent.catalogue` through official ACP registry stable
  `2026.10.22-27dcf5f`, after every published registry hop following
  `2026.10.01-14929f9`. Research 451 freezes the Darwin ARM64 and Linux x64
  archives, complete package trees, and the selected `models` modules.
  Keep the baseline, claim, behavior revision, prior points, and gaps. Add
  `2026.10.14-941492e`, `2026.10.16-e3cb207`, `2026.10.18-ea085cb`,
  `2026.10.19-6bbf2c4`, and `2026.10.22-27dcf5f`. The superseded same-date
  build `2026.10.14-0f9edde` stays rejected. The `models` command, account
  options, row mapping, failure boundary, and process lifecycle are unchanged.
  No archive execution, authenticated catalogue, provider prompt, credential
  use, installation, or host update occurred.
- retain `cursor-agent.acp` and `cursor-agent.headless` through
  `2026.10.01-14929f9`. Research 450 retains newer artifact identity evidence,
  but help/options, wire summaries, and SDK versions do not close the selected
  handler, permission, cancellation, validation, and runtime impact gates.
  Qualification through `2026.10.22-27dcf5f` needs the route-specific proof
  described there. Baselines, claim ids, behavior revisions, historical gaps,
  and `AllowUnverified` stay. Catalogue remains independently qualified through
  `2026.10.22-27dcf5f` (Research 451); its exact-build gate still rejects
  superseded `2026.10.14-0f9edde`.
- qualify `opencode.http` and `opencode.acp` through official stable `1.19.4`
  (Research 453). Both claims stay `AllowUnverified` and unflattened.
  `opencode.http-sse.surface-19` keeps `1.18.11..=1.18.35` and adds
  `1.19.0..=1.19.4`. `opencode.acp-v1.client-mcp-servers-v2` keeps
  `1.18.31..=1.18.35` and adds `1.19.0..=1.19.4`. Deprecated ACP
  `1.18.18..=1.18.30` stays. Unpublished `1.18.36` is incompatible.
  `1.19.5` is `UnverifiedNewer`. HTTP MCP live honouring stays exact
  `1.18.18`.
- qualify only `cline.acp` from its `3.0.70` ceiling through official npm
  `latest` `3.0.74`, keeping the `3.0.55` baseline and unpublished `3.0.59`
  exclusion. Research 457 freezes hops `3.0.71` through `3.0.74`, wrapper and
  Darwin ARM64 trees, six-platform SLSA identities, and the selected ACP source
  deltas. Mode stays `plan`/`act`, the model option stays `id=model`, and
  reasoning stays off without `--thinking`. At `3.0.74` platform packages embed
  hub and plugin assets into `bin/cline`. Preserve `cline.acp.stdio-v1` and the
  Q-006 `load_session` gate. `cline.headless` stays `QualifiedOnly` through
  `3.0.70`. No artifact was executed and no provider prompt, live session,
  credential, installation, or host update occurred.
- stop `mistral-vibe.headless` at the `2.26.0` ceiling. Official PyPI and
  GitHub stable are `3.0.2`. Research 458 freezes hops `2.26.1`, `3.0.0`,
  `3.0.1`, and `3.0.2`. `2.26.1` removes the mapped turn-limit stderr and
  exits 3. `3.0.0` removes `--legacy-harness`, the builtin `plan` agent,
  and the Python streaming serializer, and `vibe` always execs the Rust
  CLI. `~/.vibe` / `VIBE_HOME` does not move. The claim, behavior revision,
  and `AllowUnverified` posture stay. No artifact was executed.
- qualify `oh-my-pi.rpc` through official stable `18.12.6` on the existing
  `oh-my-pi.rpc-v2-v18.0.0` revision (Research 447). npm `latest` and GitHub
  latest stable agree. Maintained `18.0.0..=18.12.6` keeps claim id
  `oh-my-pi.rpc.package-window-2` and `AllowUnverified`. The retained
  `17.2.9..=17.4.2` segment, unpublished gaps `18.0.2`, `18.1.7`, `18.4.7`,
  and `18.6.2`, incompatible `17.4.3`/`17.4.4`, and the frozen `17.2.9`
  decoder corpus stay. `18.12.7` is `UnverifiedNewer`. Selected commands,
  tool schemas, frame caps, and startup fields are unchanged. `mr://` is an
  added read-tier resource inside the existing ambient `read` tool: ambient
  `glab` process principal, host GitLab tokens plus `glab` config, GitLab
  network egress (host-trust gate constrains env-token forwarding only),
  exec tool-effect. Prompt-text `/mcp reauth` is reachable under
  `--no-extensions` and stays unmapped.
- qualify `grok-build.catalogue` across the official stable window
  `1.0.30..=1.0.70`. The preserved exact `1.0.30` point keeps
  `grok-build.catalogue.models-text-v1` as a deprecated segment; the new
  `1.0.46..=1.0.70` segment uses `grok-build.catalogue.models-text-v2`, which
  decodes the shipped `Default model: <id> (not in the list below)` header the
  old mapping rejected. Entries stay the listed rows in provider order; a
  default the source reports outside the list, or no reported default at all,
  leaves every row non-default, and no unlisted id is promoted. The claim id
  moves to `grok-build.catalogue.executable-window-1`; the route, operation,
  argv, configuration posture and `QualifiedOnly` policy are unchanged, and
  every older or newer point still fails closed. See Research 443. At that
  catalogue qualification the ACP ceiling was still `1.0.46`.
- freeze official `grok-build.acp` identity for every published hop
  `1.0.47` through `1.0.70` on Linux x64 and Darwin arm64 (Research 444).
  Interned stdio, client, and permission dispatch tables and selected serde
  layouts match `1.0.46`. Selected handler xref function bodies match
  `1.0.46` on none of those 48 platform-hops, including Darwin `1.0.70`
  merging `session/prompt`, `session/cancel`, and `session/set_model` into
  one function. The ACP ceiling stays `1.0.46`; official `1.0.47` through
  `1.0.70` remain `UnverifiedNewer`. Claim id, `AllowUnverified` posture,
  baseline `0.2.114`, deprecated `0.2` segments, and maintained floor
  `1.0.4` stay. Unpublished `1.0.71` stays `UnverifiedNewer`. The catalogue
  claim, the registered-tool capsules, and the HTTP MCP pin stay on their
  existing bounds.
- qualify `goose.acp` from its `1.53.0` ceiling through official GitHub stable
  `1.56.0`. Research 456 freezes the three published successor hops, complete
  tag trees, and Darwin ARM64 asset identities. The claim keeps baseline
  `1.50.1`, claim id `goose.acp.release-window-1`, behavior revision
  `goose.acp.stdio-v2.auth-required`, and `AllowUnverified`. Exact points are
  `1.50.1`, `1.51.0`, `1.52.0`, `1.53.0`, `1.54.0`, `1.55.0`, and `1.56.0`.
  Unpublished interstitial points stay incompatible. `1.56.1` is the first
  `UnverifiedNewer` fixture.
- qualify `pi.rpc` through official npm `latest` and GitHub latest stable
  `1.4.0` on the existing `pi.rpc.strict-lf-v1.1.0-aborted-settled` revision.
  Research 455 freezes published hops `1.2.0` and `1.3.0` after the `1.1.0`
  ceiling. `dist/modes/rpc` is byte-identical, including the 33-command table,
  dispositions, and `agent_settled.aborted`. Exact `1.1.0`, `1.2.0`, `1.3.0`,
  and `1.4.0` stay Maintained on that newest revision. Unpublished `1.1.1+`,
  `1.2.1+`, and `1.3.1+` stay incompatible. `pi.sdk-sidecar` and
  `oh-my-pi.rpc` are unchanged.

### Security
- move the locked `tokio` from `1.53.1` to `1.53.3` for RUSTSEC-2026-0386,
  where the safe `AsyncFd::new`, `AsyncFd::with_interest`, `AsyncFd::try_new`
  and `AsyncFd::try_with_interest` constructors break I/O safety and can leave
  the I/O driver with a freed registration. `1.53.3` is the minimum fix inside
  the current minor; the advisory also patches `1.51.6`. The lock entry is the
  only change: the published crates.io checksum matches the downloaded crate,
  the dependency set of `1.53.3` is identical to `1.53.1`, and no manifest,
  feature, MSRV, provider, SDK, native, Node or wire pin moves. Tokio reaches
  `swallowtail-transport-acp-remote`, `swallowtail-adapter-claude-agent` and
  `swallowtail-adapter-bedrock` directly and the rest of the graph through
  `async-tungstenite`, `tokio-rustls`, `hyper`, `reqwest` and the AWS smithy
  packages. No Swallowtail source uses `AsyncFd`, so the deprecation of those
  four constructors changes no call site and no public API. No advisory is
  ignored.

### Development changes

Claude Code response-only now qualifies through 2.1.319 on stream-json.v3. Headless stays at 2.1.317 because 2.1.319 changes its selected permission flow; Research 477 records the decision needed.

#### 223: Qualify corrected Bedrock SDK graph and remove pin-utils

##### Compatibility

- qualify `bedrock.runtime` through official crates.io stable
  `aws-sdk-bedrockruntime 1.153.0` and `bedrock.catalogue` through
  `aws-sdk-bedrock 1.166.0` as compatible extensions, walking the five
  published stable hops `1.149.0`–`1.153.0` and `1.162.0`–`1.166.0` after the
  Research 381/386 ceilings. Both SDK crates ride one
  awslabs/aws-sdk-rust release train; the coordinated move crosses the Smithy
  compatibility line (`aws-smithy-schema` `0.2.x` → `1.x`,
  `aws-smithy-json` `0.63.x` → `0.65.x`) that removes `pin-utils 0.1.0`
  (RUSTSEC-2026-0441) from the resolved workspace lock, and moves the
  `aws-smithy-http-client` test fake exact pin to `1.5.2`. The maintained
  segments extend to `1.139.0..=1.153.0` (Runtime) and `1.157.0..=1.166.0`
  (catalogue) on the existing claim ids and behavior revisions; exact
  `1.136.0` and `1.148.0`, the `1.137.0`/`1.138.0`/`1.149.0` holes, and
  yanked `1.144.0`/`1.156.0` stay excluded, and later stables remain
  `UnverifiedNewer`. Selected ConverseStream and ListFoundationModels
  surfaces stay byte-identical with frozen complete tree inventories,
  per-hop classifications, and real-SDK fake-transport wire proofs; exact
  service revisions, access profiles, endpoint audiences, one-attempt retry,
  and credential custody are unchanged. `deny.toml` advisory ignores stay
  empty and `effigy security:dependencies` passes. No operation,
  capability, authority, or lifecycle change. Research 381, 386, 476.

Preserve the Claude Code response-only ceiling at `2.1.319`: changed native binaries at `2.1.321` and `2.1.322` leave selected behavior unresolved. Keep `2.1.320` as an excluded gap.

Goose ACP now qualifies official stable releases through `1.59.0` on the
existing `goose.acp.stdio-v2.auth-required` claim. Research 479 records exact
release and source identities, complete hop inventories, and the compatible
interrupted-tool and permission behavior. The baseline, existing points,
interstitial gaps, and emission-only HTTP MCP boundary remain unchanged.

- Freeze Claude Agent ACP0.101.0–0.106.0 identities, module graphs and permission
  changes. Retain the0.100.0 qualified ceiling and all earlier points.
- Add a separately guarded launch with captured module bytes, host-owned
  runtime/native custody, checked arguments, revocation through bootstrap
  admission and fail-closed startup controls.
  Veto unsolicited idle work while preserving inherited permission settings.
- Declare the distinct guarded permission behavior and prove the prepared
  driver and confined component harness with first-party fakes. Support installed
  compatible Node through explicit host user/group and dependency custody.
- Record the separately authorized eight-hop Darwin original idle-class
  checks: each control armed6 timers/fired5 compactions and each guard0/0,
  with unchanged settings and joined cleanup. Full-route/native permission
  behavior and execution authority remain separate qualification gates.
- Exercise actual guarded prepared new/load/resume/prompt, permission ordering,
  denial/continued activity and cancellation/cleanup through owned ACP, SDK,
  child, endpoint and settings fakes. Keep shared native supervision and
  administrator-fixture admission separate from this software proof.
- Prepare the ACP-private binding to task234's reviewed software entry and
  caller-bound launch facade, preserving the actual Rust sibling process graph.
  Keep original execution, kernel settlement and administrator admission closed.
- Bound the private shared-test fixture lifetime and retain process/helper
  ownership through stop/wait on failure, timeout and abandoned startup.
  Prove actual sibling actors with owned fakes and separate descriptor EOF
  counterexamples; retain the original/kernel/native qualification gates.
- Record exact selected launch-edge requirements and a bounded Python/framework
  input inventory. Add mutation-sensitive proposal checks while keeping opaque
  native, actual shared-host and separate original-execution gates closed.

Claude Agent SDK currentness evidence now freezes official `0.3.322` (native
`2.1.322`) and the hops `0.3.318`, `0.3.319`, and `0.3.321`. Every hop changes
the bundled native binary without selected native behavior proof, so the
package and native claims stay qualified through `0.3.317`/`2.1.317`.

The SDK sidecar identity proof now checks that its reported Node version matches
the executable it launched, while production Node admission remains bounded to
the qualified runtime window.

Affected-package proof allocates its temporary workspace beneath the configured
scratch root, including on BSD `mktemp`, and keeps cleanup bounded to that
workspace.

#### 231: Copilot prepared-open cleanup proof

- Settle fake preparation under its own finite budget before starting the
  measured session-open clock, so real-child discovery latency under
  parallel QA scheduling can no longer starve the intended
  `session-open-failed` / `session-open-timeout` oracle.
- Add a deterministic slow-discovery regression (`2s` fixed fixture sleep)
  proving the intended failure and joined cleanup are still reached.
- Surface the allowlisted failure stage/class/diagnostic and elapsed time
  when the run reports an unexpected status.

Add bounded Claude Agent SDK wrapper-flow evidence and a fake-backed native
proof harness. The comparison preserves minified token boundaries, rejects
empty windows and tests complete-window mutations through extraction. The
harness covers the real prepared-driver/sidecar path, callback allow and deny,
managed denial without a fabricated callback, interrupt and observed cleanup.
A detached checksum record binds the final runner, admission and plan without
circular hashes. Identity substitution fails before import, and the
normal-completion join-timeout regression verifies the kill and no surviving
child.

Record Tom’s settled `d5a14f90` v2 ruling: preserve managed denial under a
distinct SDK revision. A denied tool does not itself end the turn. Earlier
claims and pair maps stay unchanged; newer tuples have fake-only probe
admission. The harness has no OS egress, filesystem or process confinement,
so original mode is refused unconditionally. Exact native proof, a confined
launcher and execution authority remain open.

Qualify `qwen.headless` through official npm `latest` `0.27.2`, walking the
six published stable hops `0.26.7` through `0.27.2` after Research 475's
`0.26.6` ceiling on the existing `qwen-code.headless.package-window-2` claim
and `qwen-code.headless.v0.21.15-reasoning-control` behavior. The maintained
segment becomes `0.22.0..=0.27.2`; there are no interior gaps in the window,
and unpublished `0.20.2`, `0.21.16`, `0.22.4`, `0.23.5`, and `0.25.4` stay
excluded. Every hop keeps selected argv, the stream-json schema, approval
mode, permission flow, Plan policy, reasoning, and the SSH workspace store
byte-identical, and npm SLSA provenance binds each tarball to its release
checkout. The `0.26.9` build was cut from a later `main` than its tag; that
divergence is recorded file by file and its shipped hooks-watcher and
`.title.json` migration changes remain behind the route's `--safe-mode`
accessor gates. New Mods, project-hooks approval, LSP opt-in, and
post-result memory-drain changes are sized against the safe-mode, opt-in,
and joined-cleanup bounds, with mutation-checked evidence; a fake child that
writes its result and then keeps running proves cancellation still
force-stops, waits and cleans up. Baseline
`0.19.11`, the deprecated segments, exact `0.21.15`, plan through `0.22.3`,
and the reasoning and budget selections stay put, and Node `>=22.0.0`
remains unchanged. See Research 481.

The shared nextest shards no longer guess where a nested Cargo put the
`grok-acp-echo-mcp` probe example: the test helper asks Cargo for the built
artifact path, so the probe resolves in any target directory.

Register the exact approved SDK234 administrator fixture-only workflow on the
default branch so GitHub recognizes it. The workflow file is byte-identical to
donor `bfd9341` and to the approved proposal-patch reconstruction
(`16a02b1e`); the routing guard admits exactly this non-Cargo workflow and
keeps every other workflow on the plain-Cargo boundary. Manual dispatch only,
read-only contents permission, six OS/state jobs with five-minute limits,
pinned Node checks and `originalActivation: false` throughout, with
identity-checked always-cleanup. No activation, no dispatch, no canonical
fixture provisioning and no qualification ceiling change; privileged execution
still needs authority naming the resulting workflow/source SHA.

Register the exact approved SDK234 namespace-only manual workflow on the
default branch so GitHub recognizes it. The workflow file is byte-identical to
the approved proposal (SHA256 `07a24539`, from donor `36fc153a`, patch SHA256
`5b804c06`). The routing guard admits exactly this file by digest; every other
workflow stays on the plain-Cargo boundary. Manual dispatch only, `contents:
read`, one fresh Ubuntu job with a five-minute limit and pinned Node 22.23.2
checks. Its privileged helper calls stay dormant source. No activation, no
dispatch, no namespace or kernel setup and no qualification ceiling change;
privileged execution still needs authority naming the resulting workflow/source
SHA.

Register the exact approved SDK234 combined owned-fake manual workflow on the
default branch so GitHub recognizes it. The workflow file is byte-identical to
the approved packet (SHA256 `6dfe800d`, from donor `f9025d21`, patch SHA256
`f1c34613`); the routing guard admits exactly this file by digest and keeps
every other workflow on the plain-Cargo boundary. Manual dispatch only,
`contents: read`, three fresh Linux absent/disabled/managed-deny jobs with
five-minute limits, 35s setup plus 2s kill grace, 30s inner wall and
independent 5s checked cleanup, with pinned Node 22.23.2 checks and fixed
source/record inputs. No activation, no dispatch, no kernel/cgroup/PID/netns
setup and no qualification ceiling change; privileged execution still needs
authority naming the resulting workflow/source SHA.

Register the exact reviewed SDK234 read-only preflight diagnostic workflow so
GitHub recognizes it. The manual-only workflow preserves the approved input
envelope, read-only permission, bounded job and diagnostic limits; its routing
guard admits only the pinned workflow digest. Registration does not activate,
dispatch or admit the diagnostic, execute candidate code, or change SDK/native
qualification. A separate exact-source authority is required for any attempt.

- Qualify guarded Claude Agent ACP through 0.106.0 on Linux x64/Darwin arm64.
  Preserve earlier segments/exclusions and distinguish inherited user/managed
  no-prompt denial from 0.101.1 under v8;0.101.0 retains callback semantics.
- Add bounded frozen-original ACP tests through the real prepared Rust route on
  trusted disposable Linux/macOS runners, using owned loopback peers and no live
  provider. Preserve the T3-to-Paseo handoff and consumed historical evidence.
- Preserve inherited permission settings and require checked guarded launches for
  the eight frozen ACP hops. Keep startup fallback narrowly absence-only.
- Repair informational auth notifications, the v1 registry ps policy, joined
  native-child shutdown, cancelled turns without usage, and queued cancellation/error tails. Normal
  idle updates still refuse and finished turns grant no callback authority.
- Archive the abandoned provenance/admission project and duplicate catalogues;
  retain exact artifact identities, production guards and focused regressions.
- Keep native suggestion/background model traffic separate from the owned Read
  test turn; advertised tools alone do not select a fixture tool call.

Reuse the reviewed shared dependency repair: libz-sys 1.1.33 and the exact,
version-bound chrono maintenance disposition expiring 2026-12-17. Preserve the
112-case ACP original qualification proof; no original tests are replayed.

Keep a timed-out SDK turn as the connection event recipient until its exact
native abort terminal is drained and the owned correlated interrupt command has settled.
Refuse new queries while either is pending; serialize expiry, event dispatch
and replacement under the existing connection lock. Preserve one public
TimedOut outcome and bounded close/wait when a terminal never arrives.

Cover held, missing, duplicate and racing terminals plus normal reuse with
controlled owned peers. Refresh only affected original prepared lifecycle cases
on disposable Linux/Mac runners; retain accepted component evidence, frozen
identities, security fixes and the trimmed source scope.

Reject a terminal before the replacement turn has actually started, so a stale
record cannot supply its public outcome. Duplicate starts and terminals refuse.

After GitHub failed to acquire a macos-latest arm64 runner before any command,
select the standard macos-15 arm64 image in the existing qualification job.
Keep frozen artifacts, observed OS metadata, isolated peers and all bounds.

Make the owned deadline tests synchronize native-start and terminal dispatch
before virtual expiry and close, retaining the same strict cleanup assertions.

Passed 30 original lifecycle cases across Linux x64 and Darwin arm64, covering60
turns with actual native/driver waits and genuine reuse after deadline/cancel.
Keep earlier full-matrix evidence at its accepted heads and all exclusions.

Fix SDK session recovery when deadline-task reservation or worker creation
fails before query submission. Roll back the exact unsubmitted recipient under
the connection lock; retain all timeout drain protections. Cover both transient
refusals and genuine subsequent completion with owned regression tests.
Query commitment precedes enqueue/write and cannot be undone on send errors.
Preserve both SDK and landed ACP claims during normal main integration.
Report actual driver wait and bounded output if a prepared observer receipt is malformed; retain strict refusal.
Passed 30 refreshed original lifecycle cases across Linux and Darwin after the fix/main integration; earlier proof keeps its own scope.
Use standard macos-15 for unchanged process CI after repeated latest-runner acquisition failures.

Close the original-proof gaps through the real Rust prepared route, separate
selected user-tier semantics and typed caller deadlines, with strict per-case
permission/activity/result/cleanup assertions. Prior140 observations remain
component evidence; qualification requires new exact-head Linux/Darwin proof.
Map an explicitly requested native aborted_streaming result to Cancelled while
preserving real API errors as ProviderFailed; keep caller deadlines TimedOut.
Use the standard Trixie Python container so the runner-built Rust consumer can
start against its glibc ABI; preserve network-none and all case/resource bounds.
Retain a timed-out turn through cooperative close to drain exactly one native
abort terminal and obtain its actual wait; duplicates and other late events
still fail closed without projecting new activity or granting permission.

Passed 200 original cases across Linux x64 and Darwin arm64, including 70 actual
Rust prepared-route cases and distinct typed cancellation/deadline outcomes.
Record exact artifacts and retained failures; preserve root-only cleanup limits,
Node/live/platform exclusions and the independent review/merge hold.

Update libz-sys to patched1.1.33. Bound the transitive chrono maintenance-only
exception to its single advisory and2026-12-17 expiry, with an explicit upstream
migration/risk disposition; keep all vulnerability and source/license gates.

Qualify frozen standalone Claude Agent SDK/native pairs318,319,321 and322 on
trusted disposable Linux x64 and Darwin arm64 runners using originals and owned
model peers. Preserve v1 through318 and adopt managed-denial v2 from319; retain
older/default pairs, missing320, independent Node range and live-proof limits.

Refresh the current fake-harness source binding, next-unqualified-pair refusal
and additive working API snapshot after the qualified ceiling changed. Consumed
host packets keep their historical bindings and are not reactivated.

Remove the abandoned host/custody/namespace/administrator prototype chains,
packets, selectors and manual entrypoints under brief18. Retain frozen identity,
focused permission/lifecycle regressions and historical commit/proof provenance.

Register the exact reviewed SDK240 manual host preparation job on Paseo's
GitHub host. This adds the approved workflow for manual dispatch only; it does
not activate or dispatch the job, qualify SDK240, or authorize a host attempt.
The Oxide routing guard admits only the exact reviewed workflow bytes by
SHA-256; other workflows retain the plain-Cargo check. A separate ruling is
required before the same-source job runs.

Register the reviewed SDK240 host workflow correction and update its exact-byte
Oxide routing guard. This prepares source only; it does not dispatch or activate
the workflow, qualify SDK240, or authorize a host attempt.

Register the reviewed SDK240 bounded configuration evidence workflow for manual
use. The job captures inert OpenSSL configuration evidence and refuses before
candidate opening or runtime entry. Registration does not activate or dispatch
the workflow, qualify SDK240, or authorize a host attempt.

#### 245: Claude Agent adapter Drop, lease, scope, and NDJSON framing

- The Claude Code pump awaits watcher completion and cleanup. Dropping an
  unclosed binding hands cleanup off without waiting for a pending completion
  gate. A panicking gate leaves its lease available for cleanup, and a refused
  reap task falls back to detached cleanup.
- A refused task spawn releases the response-only launch-directory lease
  instead of leaving the operation-scoped resource held.
- The ACP turn, run, and run-cleanup scopes are derived and bounded before the
  first provider side effect, so an overlong turn id can neither leave an
  active turn bound to the connection nor leave a prompt on the wire.
- `ClaudeCodeRunHandle::close` cancels a run that is still active and reports
  the pump's `CleanupOutcome::Failed(..)` instead of always returning clean.
- The three NDJSON framers check their length bound before copying, scan each
  chunk once, and reject an oversized trailing partial line.

OpenCode and Pi adapters now fail closed instead of hanging or leaking. OpenCode HTTP bounds connect and whole-response time so an oversized body aborts with the response-limit failure, a dropped SSE subscription stops its blocking worker, and an early session-resource failure releases the credential lease it already holds. OpenCode ACP rechecks closure under the pending lock, validates the turn task service and scope before claiming the active-turn slot, cleans up the child process and pump when a runtime session id is rejected, and redacts stdio MCP environment values from `Debug`. Pi RPC rechecks closure under the pending lock, joins every callback task after a failure, aborts the sidecar when session binding fails, releases materialization and joins the deadline task when a turn cannot be established, and derives runtime session ids without panicking. The Pi sidecar keeps its record-write chain usable after a failed write.

Close verified correctness, safety, and lifecycle defects in core, idioms, and
runtime.

Core: reject non-canonical integer (`+123`, `0123`) and calendar (`2026-+1-+2`)
version text, and compare exclusions at the scheme's version point so a
build-metadata spelling cannot bypass one. Preflight now validates remote ACP
requirements (interactive harness role, task/blocking-work/time/network
services, unauthenticated first proof) under a new
`PreflightDimension::RemoteAcp`; session-access and provider-state checks read
every matching capability declaration instead of only the first;
`ModelManifestDigest` normalizes hex to lowercase.

Idioms: a registry merge keeps fresh incoming `as_of` and provenance on an
unchanged confidence outcome; `BoundedTextError`, `ConfidenceErrorKind`, and
`LintIssue` are re-exported and implement `Display` and `Error`.

Runtime: `SecretLease` zeroizes through `Zeroize`; the registered-tool kernel
releases its call slot through an RAII guard so a dropped `issue` future cannot
jam it, while a dispatch the host had already started stays counted as an
abandoned, unjoined call so teardown still reports `TeardownFailed` instead of
a clean close; duration bounds convert through the one documented monotonic-
tick boundary (`MonotonicInstant::saturating_add_duration`); event-channel,
terminal-outcome, and cancellation notifications wake outside their locks,
single-consumer waits hold one waker, and drop paths recover poisoned locks;
late-event quarantine evidence is bounded; installed-executable discovery
bounds its process-exit wait with the request deadline and cancellation; the
idioms fold never exceeds its byte bound and adds no leading newline on a
first-line overflow, with new `resolve_idiom_instructions` and discovery
coverage.

Public API: additive `PreflightDimension::RemoteAcp`,
`MonotonicInstant::saturating_add_duration`, `MAX_QUARANTINED_LATE_EVENTS`, and
the two re-exported error enums; no existing item changed shape.

Fix concurrency, timer, deadlock, leak, and decoder bugs across
`swallowtail-host-local`, `swallowtail-protocol-acp`, and
`swallowtail-transport-acp-remote`:

- `swallowtail-host-local`: replace thread-per-wait deadlines with
  `async_io::Timer`, prune finished reaper handles and settle reservations via a
  `Drop` guard, retry `EINTR` in `process_reader`, and close on HTTP `401`,
  reject duplicate sensitive headers with `400`, and preserve pipelined bytes in
  the operation bridge listener.
- `swallowtail-transport-acp-remote`: use non-blocking worker failure reporting
  and close `events` during `close()`, join `connection_task` on `deadline_task`
  spawn failure and signal close on connect timeout, honor configured
  `maximum_frame_bytes` with `CapacityExceeded`, and deliver valid JSON-RPC
  `Err` responses to `session/new`.
- `swallowtail-protocol-acp`: classify invalid `AcpSessionListRequest::new`
  cursors as `RequestInvalid`, treat `"line": null` in `tool_locations` as
  `None`, measure encoded JSON byte lengths with a zero-allocation `Write` sink,
  and add `encode_message_with_limits` and `decode_message_with_limits`.

#### 249: Harden the Codex adapter's panic, bound, and teardown paths

##### Fixes

- Plan-mode sessions without a preflight-bound model now return
  `swallowtail.codex.app_server.model_missing` instead of panicking.
- Stdout lines and streamed turn output are bounded (16 MiB each). Exceeding
  a bound fails the stream with `swallowtail.codex.exec.line_too_large`,
  `swallowtail.codex.app_server.line_too_large`, or
  `swallowtail.codex.app_server.turn_output_too_large`.
- App-server shutdown escalates from stdin EOF to graceful stop to forced
  stop before joining the pump. When a caller supplies a deadline, escalation
  starts at the midpoint and three-quarter point of the remaining budget.
  Without a deadline, EOF and graceful stop each get 250 ms to work.
- A Codex CLI version lookup now selects the Codex CLI axis rather than the
  first interface-version binding, which could be another axis.
- Registered-tool leases are returned when a turn fails before `turn/start`,
  when a dispatch never spawns, and at close, where every dispatch is joined
  before the lease is taken.
- Turn deadlines freeze registered-tool admission before the interrupt.
- A failed session open after `thread/start` aborts the started session.
- Cancellation claims are made inside the async body and released when the
  stop or interrupt fails, so a retry can run.
- RPC requests cannot register after the connection closes: the closed flag
  is set under the pending-response lock.
- Public protocol diagnostics no longer carry the raw inbound wire excerpt or
  the stderr tail. The public message keeps the bounded method name; the raw
  excerpt and stderr tail go only to the opt-in `DiagnosticObserver`.

##### Compatibility

- Consumer-facing diagnostic message change: `swallowtail.codex.app_server.malformed_notification` and `malformed_message` messages no longer include `excerpt` or `; stderr:` text. Consumers that matched those fragments must read the observer.
- Behavior of Bovine Desktop (`AppServer`, `prepare_codex`, registered
  editing) and Soundcheck (`CodexExecProfileInput`, `CodexPreparedDriver`,
  `CODEX_CLI_AXIS`) is unchanged on the success path. No public shape changes.
- `merge_cleanup` and `wait_controlled` are single crate-internal helpers.

Fixed static gate soundness and CI coverage. The literal-version `.expect()` scanner no longer skips to end of file on raw strings, judges a constant by its whole argument, and gained a `--self-test` that CI runs. The docs-link gate checks every `docs/releases/*.md` note, not only those through 0.3.3. The research-number gate covers `.json` records; five pre-existing JSON evidence families are pinned by exact slug set, and any other collision still fails. The archive audit detects inline-table and target-specific `path`/`git` dependencies, rejects host paths under `/home/` and `/Users/`, except on the exact pre-existing lines listed in `scripts/validation/host-path-debt.tsv`, and prints the lines it rejects. The MSRV check passes `--all-features` as CI does. Process-spawning tests run on Linux pull requests as well as macOS, and the process job builds its test archive in the cached workspace target. Public API baseline extraction runs its per-package invocations concurrently with unchanged output. The per-package format pass no longer repeats `cargo fmt --check`; the workspace check is `effigy format:check`. The `sdk-usage`, `current-codex-app-server`, `current-pi-sdk-sidecar` and `pi-replay-cleanup` nextest profiles now inherit one shared profile. Package metadata failures name the assertion that failed.

Moved the Desktop Grok ACP client-MCP probe out of provider-neutral
`swallowtail-testkit` and into `swallowtail-adapter-grok`, behind that crate's
`live-probes` feature: the probe module, its fixture test target and both
harness examples. `swallowtail-testkit` no longer depends on
`swallowtail-protocol-acp` and carries `serde_json` only as a dev-dependency,
so non-ACP adapter test builds stop compiling the probe, `serde_json` and the
ACP protocol crate. The probe's offline fixture tests keep running through
`validate:grok-mcp-probe-helper-path`, which now selects the Grok package with
that feature. The `0.6.0` public-API baseline records the removal from
`swallowtail-testkit` and the additive probe module in
`swallowtail-adapter-grok`.

`run_all_synthetic_profiles()` proves the shared conformance contract once and
records it on every profile report, instead of repeating the same fourteen
assertions in each of the thirteen profile runs. Every individual
`run_*_profile()` entry point still proves and reports it.

`scripts/check-public-api.sh` now applies its zero-removal rule only on patch
bumps, where the previous tag's items are immutable. A pre-1.0 minor bump may
remove public items under Contract 036, and the gate's exact working-baseline
snapshot diff is what reviews each removal.

#### 252: Fix runtime sign-in async poll_now panic, DiscoveryCancellation deadlock, and waker leaks

##### Fixes

- `swallowtail-runtime`: remove `poll_now()` panics from `connection_lifecycle/sign_in.rs`, add async sign-in entry points (`start_sign_in_async`, `poll_sign_in_async`, `complete_sign_in_async`, `cancel_sign_in_async`), preserve pending poll futures without panicking in synchronous `poll_sign_in`, and release `session.loopback` plus stop and reap `session.process` on timeout, `start_interactive` URL-open failure, `complete_sign_in` error paths, and `cancel_sign_in`.
- `swallowtail-runtime`: deduplicate `DiscoveryCancellation` over `ImmediateCancellation` so waiter notifications wake outside the lock and recover from poisoned locks.
- `swallowtail-runtime`: track `ImmediateCancellation::wait_requested()` registrations by waiter id and remove them on drop so abandoned wait futures do not accumulate wakers.
- `swallowtail-runtime`: signal `active.cancelled` on revocation in `RegisteredToolOperationKernel::require_current` and on `abandon_dispatched_call`.
- `swallowtail-runtime`: recover poisoned `WatcherRegistry` locks in `ModelWatcherRole` and `OperatorWatcherRole`, use a counting waker in `dropped_sender_wakes_a_pending_stream_consumer`, and implement `Display` and `std::error::Error` for `TerminalAlreadySet`.

#### 253: Fix Codex close blocking, secret redaction, and cleanup precedence

##### Fixes

- App-server shutdown without a caller deadline no longer blocks a scoped
  task-service worker. The 250 ms EOF and graceful-stop grace now runs on the
  host's blocking pool, and an EOF exit ends the wait at once. A host with
  neither a time nor a blocking service escalates straight to stop and kill,
  with no grace.
- Active `CodexExecRunHandle::close` requests cancellation before joining, so
  closing an exec run that is still running no longer waits for the child to
  exit on its own. A run that already finished is not cancelled.
- Stderr excerpts redact the value that follows a secret label. Discovery
  failure messages carry these excerpts publicly, so `Authorization: Bearer
  <secret>`, `token: <value>`, `api-key: <value>` and `password: <value>` no
  longer leak the value into a `SafeDiagnostic` message.
- Exec cleanup merges materialization cleanup with `merge_cleanup`, so a
  failed materialization release after a degraded process cleanup is reported
  as `Failed`, not `Degraded`.
- Thread history and reconciliation share the catalogue and import teardown
  and precedence: a cleanup failure or degradation replaces a projected result,
  including a projected error. Their RPC, lease and teardown boilerplate is
  consolidated in the thread-catalogue execution module.
- Stdout line buffers check the line bound before copying a chunk, so an
  oversized chunk cannot grow the pending line past the cap. Dynamic-tool and
  user-input callbacks check capacity before reserving a provider call id, so a
  capacity refusal no longer leaves a reserved id behind.
- Unsupported-input messages no longer call the app-server driver a proof
  driver.

OpenCode and Pi image attachments now read at most one MiB plus one byte, so an oversized materialized file is rejected from a bounded buffer instead of exhausting memory first; a missing blocking-work service fails before any file lease is taken, and every post-acquire failure releases the lease it held. OpenCode HTTP session open, load, resume and structured run release their credential and working-resource leases on identity and replay errors, and a failed `Started` event closes its SSE subscription instead of detaching the worker. OpenCode ACP `session/close` and Pi SDK-sidecar `close` no longer hold shutdown behind a silent harness: stdin closes and the stop request always runs, a Pi sidecar record that cannot be encoded no longer consumes a pending slot, and both pumps close command admission and drain pending waiters before force-stop or process wait. A timed-out OpenCode HTTP lifecycle request now returns its bound instead of re-polling an abandoned request.

Fixed remaining shell-gate, CI, and `swallowtail-testkit` hygiene issues.

- `scripts/check-release-floor.sh` captures `rustup toolchain list`, escapes dots in `SWALLOWTAIL_MSRV`, and matches with `grep -Eq` (matching `scripts/check-msrv.sh`, avoiding `pipefail`/SIGPIPE races and `rg`).
- `scripts/validation/archive.sh` distinguishes `rg` exit codes `0`, `1`, and `>= 2` in `validation_archive_member_list_is_safe` and escapes regex metacharacters in `$validation_repo_root`.
- `scripts/check-public-api.sh` treats only `grep` exit code `1` as empty removals and fails on `>= 2`.
- `scripts/check-provider-route-matrix.sh` permits `immutable_routes <= current_routes` when routes do not grow on patch/same-route states while still requiring strict extension when candidate routes add entries.
- `scripts/tests/validation-selectors.sh` uses `${TMPDIR:-/tmp}`, cleans up temporary directories with an `EXIT` trap, resolves `mktemp` and `tar` via `PATH` rather than `/usr/bin/*`, and covers the `rg` failure and regex-escaping paths.
- `scripts/tests/oxide-selector-routing.py` uses stdlib `tomllib` when available (with a Python `< 3.11` parser fallback for hosts on Python 3.9) and removes the dead `sdk240-host-setup.yml` workflow check.
- `scripts/verify-source-consumer.sh` updates its stale workspace crate count comment.
- `.github/workflows/ci.yml` adds explicit `timeout-minutes` to every job and uses `dtolnay/rust-toolchain@stable` consistently instead of `@master`.
- `crates/swallowtail-testkit` runs `BoundSelection` preflight checks per profile while keeping profile-independent shared-contract assertions single-pass, records process I/O calls internally and honors `RecordingOutcome::Fail` in `RecordingProcessHandle::{write_stdin,close_stdin,read_output}` without altering the `RecordedHostCall` public API, aligns `assert_extension_policies` docstring and common-event rejection coverage with `swallowtail_core::ExtensionPolicy` (`Preserve` and `Reject`), and shares `run_all_synthetic_profiles()` via `OnceLock` in `tests/conformance_profiles.rs`.

Migrated the Effigy bootstrap manifest to v0.15 syntax with
`[bootstrap].setup = ["hooks:install"]`.

Remove `swallowtail-adapter-openhands`. It contributed no production route:
`start_run` failed closed and live HTTP/WebSocket conversation never arrived, so
the package added release, metadata, API and QA weight for a route the matrix
does not carry. The workspace drops to 39 packages and 89 internal dependency
edges; all 51 production routes stay intact, and every tag that released the
package keeps its inventory.

Centralize the shared external crate requirements (`base64`, `curl`,
`futures-channel`, `futures-core`, `futures-executor`, `futures-util`,
`semver`, `serde_json`, `sha2`, `tokio`, `tungstenite`, `url`, `zeroize`) in
root `[workspace.dependencies]` and inherit them with `workspace = true`, so
`sha2 = "0.10.9"` versus `"0.10"` and `url = "2.5"` versus `"2"` drift cannot
recur. Crate-local feature selections stay local. The shared `tokio` entry
keeps Tokio's default feature set, which is empty in every 1.x release, so
Bedrock keeps the defaults its own declaration inherited while `claude-agent`
and `transport-acp-remote`, which spelled `default-features = false`, resolve
to the same features. No locked version moves.

#### 258: Retire spent card proof scripts and trim architecture history

- Remove the spent one-off proof scripts and their exclusive fixtures:
  `copilot-acp-offline-proof.py`, `copilot-acp-host-permission-proof.py`,
  `copilot-acp-no-child-diagnostic.py`,
  `copilot-acp-no-child-original-diagnostic.py`,
  `kiro-acp-owner-state-offline-proof.py`,
  `stage-copilot-acp-offline-artifacts.py`, the compiled fake and launcher
  sources, the Kiro Dockerfile, and `scripts/release/backports/sdk-v0.5.2/`.
  About 17k lines leave `scripts/`.
- Remove their 33 dead card, ticket, hop, and backport selectors from
  `effigy.toml`, plus the removed `sdk-v0.5.2` script class and frozen route
  digests in the Oxide routing guard. Active QA, CI, release, docs, route,
  routing, `validate:focused`, and `package:*` selectors stay unchanged.
- Trim `docs/knowledge/architecture/system-architecture.md` from 2373 to 233
  lines: keep the crate families, dependency direction, cross-cutting role
  ownership, and durable session-role separations, and delegate routes,
  version windows, capability cells, and the package roster to the provider
  route matrix and release topology.
- Record the retirement in `docs/guides/validation-tiers.md`,
  `docs/releases/sdk-v0.5.2-backport.md`, `docs/knowledge/questions.md`
  (Q-008), `scripts/README.md`, and the two retained Copilot fixture READMEs.
  No `docs/research/` record changed; every retained record keeps its bytes,
  including the frozen plans, authority, fake-pass, original, and consumed
  guard records.

Every package now builds one `tests/integration` binary instead of one binary
per test file, and each package carries only the version-identity fixtures its
current claim still needs. The workspace declares 42 test targets, down from 263:
35 `integration` binaries plus the seven process-spawning binaries that
`.config/nextest.toml` already isolates. Superseded per-hop identity suites were
retired, removing about 32,900 lines of static JSON and digest assertions whose
current boundary, exclusion set and latest hop stay covered by the retained
table-driven suites. `effigy.toml` selectors now name `--test integration` with
module-path filters, and the frozen selector digests were refreshed for the five
routes whose package, profile and filter scope did not change.

The twelve `curl` HTTP/SSE adapters now share one bounded `swallowtail-transport-http`
crate. Its single exchange owns SSE framing, backpressure that blocks instead of
abandoning a live stream, connect and finite-transfer timeouts, `Ok(0)` response-bound
aborts, cancellation on close and drop, and zeroized secret headers; the adapters keep
their provider protocols and public surfaces unchanged.

#### 261: Shared runtime cleanup, line framing, and attachment reads

- `swallowtail-runtime` now owns the three helpers the adapters copied:
  `CleanupOutcome::merge` composes sequential releases, `scan_lines` frames
  bounded LF-delimited streams in one linear pass, and
  `read_bounded_attachment` reads one host-materialized file without exceeding
  its byte bound. Each refusal keeps the calling adapter's own code and
  message.
- `claude-agent`, `codex`, `opencode`, and `pi` adopt them: eleven private
  `merge_cleanup` copies, four hand-rolled line framers, and three
  `read_bounded_image` copies are gone. `pi`'s two wire decoders now share one
  framer.
- Inside `claude-agent`, the headless and response-only routes share pump
  mechanics, plan checks, the stream-JSON invocation prefix, and the
  `claude --version` shape check through `claude_code_pump_common`,
  `claude_code_plan_checks`, `claude_code_invocation`, and
  `claude_code_discovery`. Route labels, stage names, and failure codes stay
  distinct, so every existing diagnostic is unchanged.
- Breaking public API change:
  `ClaudeAgentSdkPackageNativePair` is now an opaque struct over one static
  maintained row, replacing the 35-variant enum. `DEFAULT`, `MAINTAINED`,
  `package_version`, `native_version`, and `with_package_native_pair` keep
  their names and meanings; a caller that named a variant moves to
  `from_package_version` or `from_versions`. The `0.6.0` public API baseline is
  updated with the reviewed removal.

- Added `swallowtail-acp-client`, a shared ACP v1 client engine, activity projection, and bounded HTTP MCP placement crate abstracted over both stdio `ProcessHandle` and `RemoteAcpConnection` (via additive `RemoteAcpConnection::sender()` / `RemoteAcpSender` in `swallowtail-transport-acp-remote`).
- Replaced hand-rolled oneshot waker channels with `futures-channel::oneshot` and fixed the TOCTOU shutdown race, `start_turn` session-wedging on preflight failure, and `start_session` process cleanup leak in the shared engine.
- Migrated all 11 ACP adapters (`kiro`, `goose`, `deepagents`, `copilot-cli`, `cline`, `grok`, `cursor`, `kimi`, `gemini`, `claude-agent`, `opencode`) onto `swallowtail-acp-client` while preserving all 51 production routes, provider-specific capabilities/diagnostics, and Bovine Desktop (`grok`, `claude-agent`) compatibility.

#### 263: Close claude-agent and grok host-local boundary leaks

- `swallowtail-adapter-claude-agent` and `swallowtail-adapter-grok` no longer
  depend on `swallowtail-host-local` in `[dependencies]`; it stays a
  dev-dependency for tests that compose a real local host. `futures-executor`
  also moves from `swallowtail-adapter-claude-agent`'s `[dependencies]` to
  `[dev-dependencies]`. No adapter now has a normal internal edge into host
  support.
- `swallowtail-runtime` gains the provider-neutral ports both routes needed:
  `RegisteredToolCourierService` and `RegisteredToolCourierLaunch` for the
  mediated-stdio courier, and `ExpectedSource` plus `FrozenGuardedNodeCapture`
  for a frozen guarded capture. `REGISTERED_TOOL_PROXY_SERVER_NAME` and
  `REGISTERED_TOOL_PROXY_MCP_PROTOCOL_VERSION` move beside the existing wire
  tag; `swallowtail-host-local::wire` re-exports both unchanged.
- `GrokRegisteredToolBinding::with_host`,
  `ClaudeAgentSdkRegisteredToolBinding::with_host`,
  `ClaudeAgentSdkRegisteredOnlyBinding::with_host`,
  `ClaudeAgentSdkSessionPreparation::with_registered_tools` and
  `::with_registered_only` accept any `RegisteredToolCourierService`
  implementation, so an existing `LocalHostServices` argument still compiles.
  Their `host()` accessors return the port instead of a local-host type.
- `claude_agent_acp_guarded_v1_frozen` replaces
  `capture_claude_agent_acp_guarded_v1`: the adapter returns the frozen
  manifest, loader and digests it owns, and
  `swallowtail_host_local::capture_frozen_guarded_recipe` performs the capture
  under host custody. `claude_agent_acp_guard_v1_source_manifest` returns
  runtime `ExpectedSource` values.
- `LocalExpectedSource` is now a re-export of `ExpectedSource`, and
  `LocalHostServices` implements the courier port, so host-local call sites keep
  working.

#### 264: Pin the development toolchain to Rust 1.100.0

- The root `rust-toolchain.toml` pins Rust `1.100.0` with rustfmt and clippy,
  so bare `cargo` commands in the checkout use that compiler. The unified MSRV
  stays `1.95`, and `rust-version`, the MSRV check and the public API baseline
  are unchanged.
- The CI jobs that run Cargo in the repository no longer install a stable
  toolchain that the pin would bypass. The docs and public API job now names
  `nightly-2026-08-05` explicitly for `cargo doc`, and `external-source` keeps
  its stable install because its consumer build runs outside the repository.
- Rust 1.100.0 clippy and rustfmt report no warnings across the workspace, and
  clippy with `-D warnings` still passes on the `1.95.0` floor.

#### 265: Raise unified workspace MSRV to Rust 1.97.1

- Breaking: the unified workspace Rust floor rises from `1.95` to `1.97.1`
  (`[workspace.package].rust-version`). Consumers that build the workspace need
  Rust `1.97.1` or newer. Because this is a breaking MSRV raise, it belongs to
  the next pre-1.0 minor (`0.7.0`); the package version stays `0.6.0` until
  that release task.
- The MSRV gates, the CI pinned-floor jobs, the sdk240 trusted-native workflow
  and the effigy pins now target `1.97.1` through the new active baseline
  `release-baselines/rust-toolchains-0.7.0.env`, which also records
  `SWALLOWTAIL_CURRENT_STABLE=1.100.0`. The `0.1.0` and `0.2.0` toolchain
  baselines stay immutable, and `v0.2.0` through `v0.6.0` keep their `1.95.0`
  floor.

#### 266: Round 3 sweep 1A: shared HTTP/ACP engine fixes and 41-crate docs

- `swallowtail-transport-http` now fuses `Subscription::poll_next`: after a
  terminal outcome every later poll returns `None` instead of repeating
  `TransportError::Transport`.
- `Method::Put` and `Method::Patch` requests attach their body, so non-POST
  write verbs no longer silently send an empty payload.
- `SseFramer::push` checks each complete frame and any partial frame against
  the per-event byte limit. A chunk can carry several events that each fit.
- `SseFramer` and `SseFrame` zeroize retained and decoded bytes with
  `zeroize::Zeroize` instead of a dead-store-eliminable `Vec::fill(0)`.
- `swallowtail-adapter-openai` migrates its Responses SSE decoder onto the
  shared `swallowtail_transport_http::SseDecoder`, inheriting one delimiter
  authority (mixed `\r\n\r\n` and `\n\n` boundaries) and redacted, zeroized
  frames while keeping its own `sse_limit`, `sse_disconnected`, and malformed
  failure codes.
- `swallowtail-acp-client` reaps the spawned stdio process or remote
  connection on early open-session validation failures instead of only closing
  the write side.
- `swallowtail-acp-client` gates `swallowtail-transport-acp-remote` behind an
  off-by-default `remote` feature, so stdio-only ACP adapters no longer
  compile Tokio, `reqwest`, and `tungstenite`.
- `docs/knowledge/architecture/system-architecture.md` and
  `release-and-package-topology.md` describe the exact 41-package workspace,
  including `swallowtail-acp-client`, `swallowtail-transport-http`, and the
  current `swallowtail-runtime` and `swallowtail-protocol-acp` dependencies.

#### 267: Round 3 sweep 1B: runtime, Codex, OpenCode, and Pi cleanup and lifecycle fixes

- `swallowtail-runtime` delegated CLI sign-in keeps its pending process wait
  across polls instead of re-polling once with a no-op waker and dropping the
  future.
- Breaking (pre-1.0): `swallowtail-runtime` `complete_sign_in` and
  `cancel_sign_in` return `(SignInFailure, SignInSession)` on failure, through
  the `SignInFinishFailure` alias. When host cleanup returns `Poll::Pending` the
  session comes back with its in-flight loopback release and process stop, so
  `complete_sign_in_async` or `cancel_sign_in_async` finishes them instead of
  the cleanup being abandoned. Map the error with
  `.map_err(|(failure, _)| failure)` to keep the old shape.
- `swallowtail-runtime` admission gate deregisters a cancelled waiter's waker
  when its future is dropped, and wakes one waiter on release instead of every
  queued waiter. A waiter dropped after being woken passes the wake-up on.
- `swallowtail-runtime` installed-executable discovery starts its deadline and
  cancellation watchers before spawning the probe, races stdin close against
  them, and bounds child teardown so a stopped child that never settles reports
  `cleanup_failed` instead of stalling discovery.
- `swallowtail-adapter-codex` bounds the `initialize` handshake of model
  discovery and thread-catalogue, import, history, and reconciliation
  operations by the caller deadline, and by cancellation where the caller has
  it. Cancelled or timed-out handshakes report
  `swallowtail.codex.app_server.initialize_cancelled` or
  `initialize_timed_out`. Session open, load, and resume keep their existing
  handshake.
- `swallowtail-adapter-codex` bounds `model/list` pagination to 64 pages and
  rejects a repeated `nextCursor` with
  `swallowtail.codex.app_server.catalog_cursor_repeated` or
  `catalog_page_limit`.
- `swallowtail-adapter-codex` turn close finishes the turn when the provider
  refuses `turn/interrupt`, so the deadline watcher exits instead of waiting for
  the full turn deadline, and reports the refusal as a cleanup failure.
- `swallowtail-adapter-opencode` closes the SSE subscription before returning
  when the turn task spawn is refused, instead of leaving the worker detached.
- `swallowtail-adapter-opencode` and `swallowtail-adapter-pi` merge task,
  attachment, and cancellation failures into the `CleanupOutcome` returned by
  `close()` instead of discarding them. Pi session and sidecar close report a
  deadline task that fails to join.
- `swallowtail-adapter-opencode` session-history cancellation and timeout report
  `swallowtail.opencode.session_history.{cancelled,timed_out}` instead of the
  `session_reconciliation.*` codes.
- `swallowtail-adapter-opencode` SSE event boundaries split at the earliest of
  an LF or CRLF boundary, so a CRLF frame followed by an LF frame in one buffer
  no longer merges into one event.
- `swallowtail-adapter-pi` structured-run close escalates to a forced stop when
  a native abort is refused, so the run can join. A refused abort is no longer
  acknowledged, and a retry uses a fresh command id.

Closed CI/local QA parity gaps, pinned CI action tools, verified nextest `ci`/`ci-process` complement symmetry, and tightened public API gate scripts.

- `.github/workflows/ci.yml`: pinned `cargo-nextest@0.9.145`, `cargo-deny@0.19.4`, and `ripgrep@15.2.0` on `taiki-e/install-action@v2`, removed the unused `actions/setup-node` step from `stable-nextest`, wrapped `rust-floor-test` with `scripts/run-with-owned-cargo-target.sh`, and added pinned `effigy` plus `scripts/check-docs-links.py` and the five routing/selector gate test scripts to `stable-contracts`.
- `.config/nextest.toml`, `effigy.toml`, `scripts/tests/oxide-selector-routing.py`, `scripts/tests/oxide-rust-routing.sh`, and `scripts/tests/validation-selectors.sh`: removed the four no-op alias profiles (`sdk-usage`, `current-codex-app-server`, `current-pi-sdk-sidecar`, `pi-replay-cleanup`) in favor of `process-unfiltered`, updated the frozen `validate:current-claude-agent-sdk-node` digest, kept `oxide-selector-routing.py` allowing the two CI routing-proof test invocations while rejecting other Oxide references in `ci.yml`, isolated `GITHUB_ACTIONS`/`EFFIGY_OXIDE_ESCAPE` inside hermetic local-branch test fixtures, and added a deterministic `profile.ci` / `profile.ci-process` complement and `stable-process-nextest` archive `-p` ownership check with mutation fixtures.
- `scripts/check-public-api.sh` and `scripts/generate-public-api-baseline.sh`: unioned current and immutable `packages.txt` during patch-release removal checks so removing an entire crate fails closed, and derived the expected package count from `packages.txt` rather than hardcoding `41`.

#### 269: Bound runtime and transport state, and share Codex description handling

##### Fixes

- Activity lifecycle tracking is bounded at 1024 activities. Completed
  activities are evicted to admit new ones; when every tracked activity is
  still in flight, a new activity fails with the existing semantic-overflow
  failure instead of growing the tracker.
- Installed-executable discovery and the local host now share one
  `EXECUTABLE_NOT_FOUND_CODE` constant rather than repeating the diagnostic
  string.
- Route resolution rejects a relative route that climbs above the endpoint
  base path, for example `../../other`.
- ACP remote error responses are sent as a constructed response instead of a
  re-encode and decode round trip.
- HTTP MCP header values containing a carriage return or line feed are
  rejected, as the HTTP transport's secret headers already are.
- Codex callback call ids are released when their callback is answered or
  abandoned, so the set is bounded by pending callbacks rather than the
  session length.
- Codex lifecycle notification retention keeps the most recent 256 entries.
- Codex lifecycle cancellation and timeout paths return the cleanup outcome
  from closing the connection instead of discarding it.
- OpenCode SSE framing finds the first blank line whether the framing is LF,
  CRLF, or mixed, so a CRLF line before an LF blank line no longer leaves a
  carriage return in event data.
- OpenCode attachment input and Pi attachment input share one runtime
  materialization path (`materialize_bounded_attachment`), so the lease,
  bounded read, and release-on-refusal rules exist once. Each driver still
  reports its own diagnostic namespace.
- OpenCode's cancellation and deadline waits share one race helper. A
  deadline-only wait abandons the work, and a drained wait keeps the result
  while reporting the interrupt.
- OpenCode session history returns the runtime's provider-neutral
  `swallowtail.provider_session_history.cleanup_incomplete` code, instead of an
  adapter-namespaced copy of it.
- Pi's SDK-sidecar and RPC drivers both fail a non-zero process exit at
  cleanup. The RPC driver previously reported it clean.
- Pi close reports a failed native abort as a cleanup failure, instead of
  discarding it.
- Codex thread catalogue, history, import, and reconciliation share one
  controlled-RPC lifecycle. Each keeps its own diagnostic codes; a pre-dispatch
  cancellation or timeout in import, history, or reconciliation now reports
  that operation's codes rather than the catalogue's.

##### Compatibility

- Additive public API: `swallowtail_runtime::EXECUTABLE_NOT_FOUND_CODE`,
  `swallowtail_runtime::{AttachmentMaterializationFailure,
  SharedAttachmentMaterialization, materialize_bounded_attachment}`, and
  `swallowtail_protocol_acp::RpcError::new`. No public item is removed or
  changed.
- An event buffer whose activity tracker is full of in-flight activities now
  reports the `SemanticOverflow` failure kind where the tracker previously grew
  without bound.

##### Fixed

- `swallowtail-runtime`:
  - `poll_delegated_async` now reuses a retained `PendingSignInPoll::Delegated` future matching `poll_interactive_async` and `poll_device_async`.
  - Bounded `cleanup_session_async` teardown, preserved `LoopbackCallbackLease` when `services.loopback_callback()` is absent, and retained pending process stop futures in `cleanup_session_now`.
  - `installed_discovery` now races `services.process().start(...)` against the probe deadline and cancellation signals.
- `swallowtail-host-local`:
  - `LocalProcessHandle::write_stdin` no longer holds the `stdin` mutex across blocking writes, preventing executor stalls and deadlocks with concurrent `close_stdin()` / `force_stop()`.
- `swallowtail-transport-acp-remote`:
  - Preserved terminal `WorkerEvent::Failed` errors when the bounded events channel is full so `next_event()` observes `Err(error)` instead of clean EOF.
  - Configured tungstenite `WebSocketConfig` (`max_message_size`, `max_frame_size`) from `maximum_frame_bytes` and forwarded `validate_connection_id` / cookie storage failures on the `ready` channel.
  - Added a bounded close grace period on `WorkerCommand::Deadline` in HTTP and WebSocket transports and validated `maximum_frame_bytes` at config time.
- `swallowtail-transport-http`:
  - Removed `line.clear()` in `append_secret_header` so `Zeroizing::drop` zeroizes the formatted secret header bytes.
  - Validated non-secret HTTP header names (RFC 7230 tokens) and values (no `\r`/`\n`) before passing them to libcurl.
  - Cleared captured response headers on each `HTTP/` status line (for `100 Continue`) and emitted `StreamItem::Headers` for empty-body `2xx` streaming responses.
  - Checked `SseFramer` `event_limit` before growing `pending` when no frame boundary is present and stripped at most one leading space in `data:` fields.
- `swallowtail-acp-client`:
  - Stored `AcpRemoteMcpPlacement` URL in `Zeroizing<String>` and zeroized secret URL and header values on `Drop`.

Harden the four flagship adapters (`swallowtail-adapter-claude-agent`, `swallowtail-adapter-codex`, `swallowtail-adapter-opencode`, and `swallowtail-adapter-pi`) by bounding per-session ID/activity/ignored-response tracking structures, clearing Claude ACP attach phase on early error, preventing turn-close deadline-watcher stalls in Codex and Pi, eliminating Codex lifecycle double-stop and discovery cleanup false positives, enforcing OpenCode `session_id` path safety, `session_history.*` replay diagnostics, and `prompt_async` deadlines, and enforcing Pi startup deadlines and `event_content_invalid` diagnostics.

Pinned CI GitHub Actions to commit SHAs, closed remaining CI/local QA parity gaps, fixed the canonical research-collision `.json` regex, centralized remaining shared workspace dependencies, and updated the topology boundary sentence.

- `scripts/canonical_main_authority.py` and `scripts/tests/research-number-collision.sh`: included `.json` in `NUMBERED_RESEARCH` to match `scripts/check-research-number-collision.py` and added a canonical-authority `.json` collision regression test.
- `.github/workflows/ci.yml` and `scripts/verify-source-consumer.sh`: pinned `actions/checkout`, `Swatinem/rust-cache`, `taiki-e/install-action`, `actions/setup-node`, and `dtolnay/rust-toolchain` to full commit SHAs with version comments, added `persist-credentials: false` to every checkout, added the six remaining `effigy qa:docs:*` checks to `stable-contracts`, and pinned `RUSTUP_TOOLCHAIN="$SWALLOWTAIL_CURRENT_STABLE"` in `scripts/verify-source-consumer.sh`.
- `effigy.toml`, `scripts/check-release-floor.sh`, `scripts/tests/oxide-selector-routing.py`, and `docs/guides/validation-tiers.md`: aligned `lint:rust`, `test:rust`, `qa:code:version-expects`, and `scripts/check-release-floor.sh` with CI (`--all-features --locked` / `--no-default-features --locked`, `run-with-owned-cargo-target.sh`, and `--self-test`), refreshed the frozen `test:rust` selector digest, and updated the validation guide's private-target custody section for `test:rust` and the floor test step.
- `scripts/verify-source-consumer.sh`, `scripts/tests/research-number-collision.sh`, `scripts/check-package-metadata.sh`, and `scripts/tests/release-version-identity.sh`: switched options-only `mktemp` calls to explicit `TMPDIR`-rooted templates so macOS runs keep fixture creation and cleanup inside run scratch.
- `Cargo.toml`, `crates/*/Cargo.toml`, and `docs/knowledge/architecture/release-and-package-topology.md`: centralized `serde`, `nix`, and `async-tungstenite` into `[workspace.dependencies]` with `workspace = true` inheritance across affected crates, and updated the stale 40-package boundary sentence to match the 41-package current source roster.

#### 273: Runtime and shared HTTP/ACP engine defect fixes

- `swallowtail-runtime` (`sign_in.rs`): Await cleanup futures directly when no
  `TimeService` is registered instead of failing on the first `Poll::Pending`,
  avoid re-polling a completed teardown budget timer when it resolves before
  the deadline instant, and surface `RuntimeFailure` errors returned by
  `request_stop`, `force_stop`, and `wait` during sync and async sign-in
  teardown.
- `swallowtail-runtime` (`installed_discovery.rs`): Do not misclassify bounded
  child teardown as `DiscoveryStatus::CleanupFailed` when `request_stop` and
  `wait` succeed but `force_stop` errors on an already-exited process.
- `swallowtail-transport-http` (`stream.rs`, `request.rs`): Release the channel
  state mutex before calling `Waker::wake` in `ChannelSender::send` and
  `ChannelSender::drop`, use poison-safe recovery in channel `Drop` impls,
  align `SecretHeader` name validation with RFC 9110 `is_header_name_token`,
  and reject `#` fragments in embedded query strings as well as routes.
- `swallowtail-acp-client` (`connection.rs`): Check
  `pending.requests.contains_key(&id)` before inserting into `pending.requests`
  so a duplicate correlation ID never clobbers a live waiter's oneshot sender.

#### 274: Fix remaining Codex, OpenCode, and Pi adapter defects

##### Fixes

- **Codex (`swallowtail-adapter-codex`):**
  - Accept all workspace-roots behavior revisions (`CodexAppServerBehavior::supports_workspace_roots()`, covering `0.156.0`–`0.164.0` and newer) when preparing bounded-workspace sessions and provider-session imports.
  - Populate `extension_namespaces` from `access_policy.provider_requests()` during provider-session import preparation.
  - Route the remaining four app-server cancellation/abort teardown sites (`thread_catalogue`, `session_open`, `app_server::continuity`, and `session_management` init error) through the shared abort-safe `cancel_connection` path so a refused `force_stop()` with open stdout cannot hang `task.join()`.
  - Bound `ExecActivityProjection` tracked item state with fixed-size SHA-256 keys, FIFO completed-item eviction, minted-ID fallback for oversized provider item IDs, and optional `ProviderActivityRef` attachment when the provider ID exceeds 512 bytes.
- **OpenCode (`swallowtail-adapter-opencode`):**
  - Advance the pagination cursor in `project_opencode_page` whenever a full page (`raw_len == limit`) is returned and scan past fully directory-filtered pages in `execute_provider_session_catalogue` under an explicit page-scan bound so `ProviderSessionCatalogueOutcome` never receives an empty page with a continuation cursor.
  - Track receiver-stream abandonment locally so final `Activity` or `Usage` send failures preserve the authentic `TerminalStatus` (`Completed`, `Cancelled`, `TimedOut`, `ProviderFailed`) when the consumer dropped the event stream, while continuing to surface real buffer overflow failures on a still-attached stream.
- **Pi (`swallowtail-adapter-pi`):**
  - Track in-flight turn `abort` separately from acknowledged cancellation so a failed, rejected, or EOF-interrupted `abort` on both the RPC and SDK sidecar routes resolves with the `cancel_rejected` `RuntimeFailed` diagnostic instead of `TerminalStatus::Cancelled`.
  - Close open activities in `fail_connection` before `events.mark_terminal()` on both the RPC and SDK sidecar routes so mid-tool or mid-reasoning disconnects do not leave open activities unclosed.
  - Keep `start_turn` as the sole deadline owner during `prompt` dispatch (retiring dropped pending commands, closing and force-stopping on prompt timeout) and bound `spawn_deadline` abort acknowledgement before escalating via `close_on_rejected_abort` and `force_stop` on both the RPC and SDK sidecar routes.

#### 275: Close final Codex, OpenCode, and Pi asymmetries

##### Fixes

- **Codex (`swallowtail-adapter-codex`):**
  - Hash provider IDs into fixed 32-byte SHA-256 keys (`ItemKey`) across `AppServerActivityProjection` (`TrackedItemTable` and `BoundedMap`) and omit `provider_activity_ref` when `ProviderActivityRef::new` rejects IDs over 512 bytes instead of failing with `malformed_notification()`.
  - Guard late non-tool server requests (`item/tool/requestUserInput`, approvals) on stopping turns in `rpc/pump.rs` so a late request racing `turn/interrupt` is rejected on the wire without tearing down the session.
  - Bound `CodexExecRunHandle::close` and `exec_pump::force_cleanup` with a shared teardown budget and pump abort signal across stop and reap so pending, refused, or accepted-but-open-stdout stops cannot hang `close()`.
- **OpenCode (`swallowtail-adapter-opencode`):**
  - Use abandon semantics on deadline/cancellation (`ProbeInterrupt::Abandon`) for `network.authorize(...)` and `credential_service.acquire(...)` during `prepare_opencode_attached` so stalled host calls do not hang past the probe deadline or cancellation.
  - Use `cancellation.request_bounded()` in `OpenCodeTurnHandle::close` and `close_active` so a stalled `/abort` cannot hang cleanup.
- **Pi (`swallowtail-adapter-pi`):**
  - Align `PiRunCancellation` with `TurnCancellation` (`mark_abort_in_flight()`, `connection.abort_command(...)`, `mark_abort_acknowledged()`, and `reconcile_abort_response(false)`) so rejected or failed aborts do not misreport `TerminalStatus::Cancelled`, while an acknowledged abort retry supersedes an earlier refusal on subsequent EOF (preserving deadline precedence).
  - Escalate `PiRunHandle::close` to `connection.force_stop()` on any abort error (including transport/write errors) as well as `abort_rejected`.

- Fixed `swallowtail-transport-http` `perform_stream` to return `Err(StreamError::Transport(TransportError::Cancelled))` on external cancellation instead of reporting a clean EOF, and updated `swallowtail-adapter-alibaba-model-studio` turn pumping to classify cancelled/timed-out stream errors symmetrically.
- Pruned dropped `PendingResponse` correlation slots in `swallowtail-acp-client` `AcpConnection::begin_request_with_id` so cancelled callers cannot exhaust `MAXIMUM_PENDING_REQUESTS`.
- Deduplicated `ActiveTurn` boilerplate across `swallowtail-adapter-gemini`, `swallowtail-adapter-copilot-cli`, and `swallowtail-adapter-grok` via composition over `swallowtail-acp-client::ActiveTurn` (adding `ActiveTurn::finish_with_status` and `ActiveTurn::emit_event`), removing dead duplicate `"cancelled"` match arms.
- Removed unused `futures-channel` and `futures-core` dependencies from `swallowtail-adapter-kiro` and `swallowtail-adapter-goose`.

- Fix `swallowtail-adapter-pi` `usage_missing` ordering on both `pi.rpc` and
  `pi.sdk-sidecar` so missing token usage does not increment `completed_prompts`
  or close open activities as `Completed` (closing them as `Failed` instead).
- Poll the worker future in `swallowtail-transport-http`
  `Subscription::poll_next` so lazy `BlockingWorkService` futures cannot
  deadlock and completed worker futures are driven cleanly.
- Serialize `swallowtail-acp-client` `ActiveTurn` update projection, output
  accumulation, sequence allocation, and terminal publication without holding
  the turn lock across user closures or channel wakes, add
  `AcpTurnSink::observe_permission_with_tool_call`, and remove the duplicated
  permission rejection hook and shadow turn slot from
  `swallowtail-adapter-copilot-cli`.

- Give OpenCode HTTP and Pi RPC structured runs a fresh cleanup grace so timeout
  can still be followed by session or process cleanup and lease release.
- Close open OpenCode activities as failed when an idle turn lacks usage, and
  cancel in-flight callback replies with their turn.
- Preserve Pi SDK sidecar cancellation on disconnect and bound OpenCode and Pi
  close waits for native acknowledgements.

Fixed long-tail adapter correctness, cleanup, and manifest issues across Bedrock, ACP adapters, Alibaba Model Studio, and Anthropic:

- `swallowtail-adapter-copilot-cli`, `swallowtail-adapter-gemini`, `swallowtail-adapter-grok`, `swallowtail-adapter-kimi`: validate `HostServices::task()` and turn `ScopeId` before registering an active turn or sending `session/prompt` so pre-flight errors cannot wedge the session; close the Gemini ACP connection and join its pump task if `RuntimeSessionId::new` fails during session open.
- `swallowtail-adapter-bedrock`: distinguish internal abort signals from external cancellation and check `stream_failure` before `cancellation.is_requested()` so internal failures report `TerminalStatus::ProviderFailed`; poll the host blocking-work future alongside the update receiver so lazy `BlockingWorkService` hosts cannot deadlock; drop the update receiver before awaiting blocking SDK work and race `updates.send(...)` against `cancelled.changed()` to prevent channel-full deadlocks; validate `maximum_output_tokens` and `RuntimeRunId` before acquiring `AccessLease` and release the lease on any early error path in `start_run`; bound accumulated output to 4 MiB, handle `OperationContent::new` fallibly, and call `events_sender.mark_terminal()` before `terminal_sender.complete(outcome)`.
- `swallowtail-adapter-alibaba-model-studio`: delegate SSE framing and decoding to `swallowtail_transport_http::SseDecoder` (enforcing per-event limits and zeroizing on drop), preserve HTTP status classification (401/403/404) in `stream_failure`, and restrict captured response headers to `x-request-id`.
- Manifest hygiene: removed duplicate `serde_json` dev-dependency from `swallowtail-adapter-anthropic`, removed unused `futures-channel` and `futures-core` dependencies from `swallowtail-adapter-copilot-cli`, and inherited `libc` from `[workspace.dependencies]`.

- OpenCode HTTP now signals stalled structured-run session deletes to stop and releases both session leases after the deletion deadline. Session cancellation during prompt setup aborts and joins the turn before returning an error.
- Pi RPC and Pi SDK sidecar now escalate stalled session shutdown to force-stop, reap the child, and release session leases. Both routes report terminal event buffer overflow to attached consumers and count completed prompts only after activity completion succeeds.

- Pi RPC and SDK sidecar model discovery now enforce the request deadline during launch and bound graceful shutdown. Failed session startups use the same force-stop escalation and reap the child before releasing leases.
- Pi SDK sidecar load and resume now enforce the request deadline during bootstrap and state verification.
- Pi SDK sidecar provider errors fail open activities, and both Pi routes reject duplicate message and reasoning starts.

Fixed five `swallowtail-adapter-pi` issues: `PiSdkSidecarSessionPreparation::with_image_attachments()` now adds `HostServiceKind::Attachment` and `HostServiceKind::BlockingWork` to the prepared plan; `PiRunHandle::close()` surfaces `session.close_run()` cleanup failures instead of masking them as `Clean`; `ActiveTurn` and `SidecarActiveTurn` synchronize `abort_in_flight` and `pending_settled` under one mutex; `reap_finished` always releases attachment leases even when `deadline_task.join()` fails; and outbound sidecar wire command IDs are allocated in a bounded connection-owned namespace within `MAXIMUM_COMMAND_ID_BYTES` with independent caller-level duplicate tracking.

Added Contract 029 flagship version-currentness checkpoint Research 484 for Codex, Claude (Code, Agent SDK, Agent ACP), OpenCode (HTTP, ACP, 2.x), Pi (RPC, SDK sidecar), and Grok (ACP, catalogue); no compatibility claims, fixtures, or matrices changed.

Recorded exact Pi RPC release evidence through 1.6.0 in Research 485. The qualified ceiling stays at 1.4.0 pending adaptation for idle cache warming and cancelled tool-batch activity.

Recorded the OpenCode HTTP release evidence through 1.19.6. The qualified ceiling stays at 1.19.4 pending GitLab selected-path proof and adaptation for overflow recovery.

- Qualified `codex.exec` through official stable `0.171.0` (`0.156.0..=0.171.0` on `codex.exec.jsonl-v1`), closing the Research 463/467 Linux `bwrap` provenance gate via trusted Sigstore TUF verification (Fulcio CA chain at Rekor `integratedTime`, trusted Rekor SET key, OIDC extensions) and embedded `CODEX_BWRAP_SHA256`, and classifying the `0.166.0` administrator-enrolled `[config_server]` managed-configuration path across all ten published hops (`0.165.0`–`0.171.0`), while keeping `codex.app-server` untouched at `0.164.0` (Research 487).

- Qualify `codex.app-server` (`codex.cli`) through official stable `0.171.0` on `codex.app-server.v2.protected-aws-workspace-roots` and extend `codex.app-server` lifecycle through `0.171.0` with the `0.166.0..=0.171.0` `codex.app-server.lifecycle.v1.best-effort-descendant-restore` private milestone (Research 488), preserving all existing qualified segments and excluded gaps.

Recorded OpenCode ACP release evidence through 1.19.6. The qualified ceiling stays at 1.19.4 pending GitLab and overflow-recovery proof on the ACP path.

- Record Claude Agent ACP artifact identities through 0.109.1 and the trusted-runner proof needed to extend guarded qualification beyond 0.106.0.

- Extend the Grok Build catalogue's `QualifiedOnly` window through `1.0.92` on `models-text-v2` (Research 491).

Set `slow-timeout = { period = "60s", terminate-after = 3 }` on
`[profile.default]` in `.config/nextest.toml` so a deadlocked local unit test
inside `effigy validate:focused` or `oxide nextest run` fails fast with the
exact test name instead of hanging indefinitely and holding the Effigy lock.
`[profile.ci]` and `[profile.ci-process]` keep their existing two-period
termination bounds.

The checked-revocation test in `acp_guard_prepared_child.rs` now counts only the
Node process and group owner that its own fixture started, instead of every
child of the test process. Sibling tests in the same libtest binary spawn
children too, so the old count failed under default parallel threads. The
observation no longer depends on test scheduling, and the revocation and
child-joining assertions are unchanged.

- Prepare the coordinated `0.7.0` source candidate with 41 packages and all
  51 routes from `v0.6.0`. Restore the `0.6.0` baselines to the exact
  tagged bytes and freeze the candidate's own inventories.
- Record the approved release-prepare replacement and retain the Effigy
  diagnostics with the candidate's gate evidence.

Removed `docs/knowledge/retired.toml` and the Northstar retired-concepts check; agents reimplementing retired ideas proved rare enough not to justify the check.

Retired the Northstar language-quality package: removed the Rust quality profile, deviations and activation files and the `northstar:rust-quality` AGENTS.md block. Workspace lints and normal validation are unchanged.

## [0.6.0] - 2026-10-23

### Compatibility
- coordinated pre-1.0 minor over immutable `v0.5.4`. No public item is
  removed: the semantic API is additive, and the `swallowtail-runtime` public
  API is identical to `v0.5.4` once the seven released registered-tool lease
  methods are restored to ordinary public API with their released test
  assertions. The minor is required by consumer-visible guarantee
  changes: Opaque construction refuses more than 32 raw exclusion yields and
  text over 256 UTF-8 bytes, an Antigravity child with identity and no child
  status projects `SubagentStatus::Unknown`, the Claude Agent SDK implicit
  default pair moves from `0.3.259`/`2.1.259` to `0.3.293`/`2.1.293`, Command
  Code applies model-selection precedence from `1.73.0`, Gemini ACP exact
  `0.63.0` narrows permission and read boundaries, and Codex app-server
  `0.159.0..=0.161.0` protects an existing top-level `.aws` directory. Adds
  the `opencode.acp` production route. See the
  [0.6.0 release notes](docs/releases/0.6.0.md) for upgrade and rollback.

### Security
- patch the locked TLS stack for RUSTSEC-2026-0346, -0347, -0381, -0382 and
  -0383. The lock moves `rustls` `0.23.45` to `0.23.46`, `rustls-webpki`
  `0.103.15` to `0.103.16`, and `webpki-root-certs` and `webpki-roots` `1.0.9`
  to `1.0.10`. No manifest, provider, SDK, native, Node or wire pin, public API
  or MSRV changed.
- intentional trust tightening, approved under Contract 023 (Rust TLS emSign
  distrust): `emSign ECC Root CA - G3` is removed from the bundled
  `webpki-roots` set, and `rustls-webpki` rejects chains containing the listed
  distrusted emSign intermediate public keys. Affected chains now fail
  verification with a generic certificate error. Consumers whose endpoints
  chain through emSign G3 or these intermediates lose that trust. No endpoint
  or live compatibility is claimed. Unrelated roots, hostname and certificate
  verification, and host authority are unchanged.
- exposure: the bundled-root set applies to `async-tungstenite` WebSocket
  connections in `swallowtail-transport-acp-remote`. The distrust check applies to every
  `rustls-webpki` verifier path (`aws-smithy-http-client`, the
  `tungstenite` native-roots adapters, `reqwest` on non-Apple, non-Windows
  unix). `reqwest` on Apple and Windows verifies through the OS platform
  verifier, so this lock does not change that path. `webpki-root-certs` is
  compiled only for `wasm32`.
- no `rustls` advisory path is established in Swallowtail: no direct `rustls`
  use, and no reverse path enables ECH. Released tags are not repaired by this
  entry.
- move the locked transitive `ctutils` from `0.4.2` to `0.4.5` for
  RUSTSEC-2026-0385 (non-constant-time mask generation and `u128`
  comparisons on 32-bit targets). The path reaches the adapter through
  `digest`/`hmac`/`aws-sigv4` and the Bedrock SDK packages. The bump stays
  inside the existing compatible requirement, keeps the Rust `1.95` floor,
  and changes no manifest, provider, SDK, native, Node or wire pin. No
  advisory is ignored.

### Notes
- close the bounded `antigravity.headless` evidence task without claiming a
  newer point. The exact `1.2.11` ceiling, baseline `1.1.9`, deprecated
  `1.1.9..=1.1.17`, `1.1.18..=1.2.10` hole, and
  `AGY_CLI_MODEL_API_MAX_RETRIES=0` pin remain unchanged. Research 424 reuses
  Research 401's exact Mac ARM64 selected-path mappings and records the
  remaining resource/RPC/permission, retry-budget, and approved-environment
  auth edges for follow-up `eca55612-015c-46ed-a38b-52a85b30f15e`. The child
  `Unknown` projection is a Contract 036 breaking lifecycle correction and
  requires a pre-1.0 minor release if shipped. Windows remains deferred with
  no support change; official stable `1.3.2`, published after the frozen
  identity, stays `UnverifiedNewer`. No release or tag is authorized here.
- qualify `llama-cpp.attached` with the exact opaque runtime points
  `b9910-f5525f7e7` and `b11429-d81235049` on its existing
  `llama.cpp.attached-runtime` claim. Research 421 links official stable
  `v0.6.0` and the nightly build tag to the same exact source commit; the
  semantic tag remains source evidence, not a runtime version. Research 421
  compares every published stable hop after `b9910`; `v0.2.0` through
  `v0.5.0` remain unqualified exact gaps. Preserve the existing binding,
  behavior revision, attached lifecycle, local-unauthenticated boundary and
  exclusions. Other exact values stay incompatible. No server or model was
  installed or executed, and no live request or credential was used.
- qualify `claude-agent.sdk` through npm `latest`/`next` `0.3.295` and its
  exact embedded native `2.1.295`, extending the retained `0.3.284`/`2.1.284`
  baselines and current claims after every published hop through `.295`.
  Research 420 pins the `.294` and `.295` wrapper and native identities and
  classifies each adjacent selected-surface change. SDK `.295` changes named
  CLI option serialization to `--flag=value`; the selected option names,
  values, sidecar configuration, permission mediation, message projection,
  usage bounds and lifecycle remain within the existing route contract. Keep
  the independent Node, wire and sidecar axes, the `.293` default pair, and
  Research 301 registered-tool live evidence at `.259`/`2.1.259`. No provider
  session, credential, artifact execution, host update, release or tag.
- qualify only `ollama.attached` from preserved `0.35.1` through official
  GitHub stable `0.40.1`. Add maintained `0.40.0..=0.40.1` on adapter-private
  milestone `ollama.native-text-v1.manifest-list-runner`. Retain prior
  `ollama.native-text-v1` segments as Deprecated, plus the existing exclusions
  and unpublished gaps. From `0.40.0`, chat may start provider-owned
  background local compatibility migration; the adapter binds the selected
  tag and digest, pins `ggml` or `llamacpp` from the matching row, observes
  sibling manifest-list rows, and fails closed on identity drift. Unrelated
  empty-family GGUF rows are skipped; empty family fails only for the selected
  tag and digest. Public
  operation shape is unchanged. Preparation still issues no mutation.
  Research 418 records the qualification; Research 379 remains the historical
  `0.40.0` stop. No local runtime, provider prompt, model download, or host
  mutation occurred.
- qualify only `gemini-cli.acp` through official stable `0.63.0`. Preserve
  `0.51.0..=0.61.0` on its existing behavior revision and the published
  exclusions; qualify exact `0.62.0` on the pending/failed tool-update
  milestone and exact `0.63.0` on the restricted-file milestone. Document
  `.gemini` and shell-redirection permission stops, real-path reads, protected
  `.env.*` exceptions, and the 64 KiB stored-tool-output cap in Research 415.
  The headless claim remains through `0.61.0`, and HTTP MCP live honouring
  remains exact `0.61.0`. No public API or lifecycle changed, and no provider
  was run.
- qualify only `kimi-code.headless` through official npm and GitHub stable
  `2.1.1` after every published hop from the qualified `0.43.0` ceiling.
  Research 413 freezes the exact package/source identities, complete trees,
  per-hop classifications, and selected bundle oracles. Preserve the legacy
  v1 segment; qualify v2 `0.33.0..=0.43.1` and `2.0.0..=2.1.1`, while keeping
  unpublished `0.43.2`, `1.x`, and `2.0.3` outside the claim and exact `2.1.0`
  excluded for its effective filesystem-authority change. The operator ruling
  qualifies `2.1.1` with `2.1.0` unsupported. No public API or behavior revision
  changes; ACP and local-server claims remain separate. No provider prompt,
  credentials, live session, artifact execution, host update, release, or tag.
- qualify only `codex.exec` through official stable `0.161.0` as a compatible
  extension on `codex.exec.jsonl-v1`. Research 410 reuses the reviewed
  `0.155.1`→`0.161.0` source and artifact chain from Research 370 with
  independent digest checks. Projectless startup does not restore persisted
  trust; system/macOS MDM managed-network allowlists and refresh remain
  authoritative, and provider denial remains a bounded failure. Keep the
  unpublished `0.155.2` gap, prior exclusions, and independent app-server
  claim. No provider prompt, live session, credential, installation, or host
  update was used.
- keep `gemini-cli.headless` at its `0.61.0` ceiling after the
  authority-preserving adaptation to official stable `0.63.0` stops on the
  noninteractive Plan Mode exit path. Research 417 pins the source behavior:
  noninteractive policy allows `exit_plan_mode`, whose allowed transition
  selects YOLO; the selected adapter has no guard. This cannot preserve the
  no-automatic-implementation-transition contract within the approved scope.
  Keep `0.62.0` and `0.63.0` `UnverifiedNewer`, preserve the unpublished
  `0.56.1` and `0.59.1` exclusions, and leave ACP independent. Any new
  enforcement design or authority/lifecycle change needs a separate ruling.
- Keep `kimi-code.acp` at its `0.38.0` ceiling while the official npm and
  GitHub stable `2.1.1` remains blocked by the same unmediated terminal process
  spawn from both the terminal-disabled branch and non-Bash fallback. Research
  403 freezes all thirteen published hops after `0.38.0`, the complete npm
  trees from `0.43.0` through `2.1.1`, and the selected ACP bundle changes
  across the `2.0.0` reset. No shipped per-session control covers both local
  spawn branches; a host-terminal API design is proposed for separate review.
  No claim, exclusion, public operation, or capability changes.
- qualify shared stable ACP schema from `schema-v1.20.0` through current
  official `schema-v1.24.1`, covering all five published hops. Research 406
  freezes each tag, all four release assets, the complete per-hop file ledger,
  and the selected wire subset. Wire `protocolVersion` remains `1`. The
  selected Claude Agent form-elicitation subset was already mapped; optional
  tool names remain unmapped; lifecycle, permission, usage, and other selected
  configuration, activity, lifecycle, permission, and usage fields are
  unchanged. Unstable schema assets stay outside the axis,
  and historical schema corpora, provider version ranges, and feature cells
  remain unchanged. No provider session, credential, installation, or host
  update was used.
- qualify `deepseek-harness.web` at published RC points `0.1.0-rc.6`,
  `0.1.0-rc.7`, `0.1.0-rc.8`, `0.1.1-rc.1`, and `0.1.1-rc.2` under the
  existing `deepseek-harness.apiproxy-v1` facade. The adapter suppresses the
  default browser handoff from `0.1.0-rc.8` with the published `--no-open`
  flag. Research 411 freezes these artifacts and stops at `0.1.2-rc.1`, where
  `/api` requires persistent DSH browser authentication. Current npm
  `latest`/`next` `0.2.0-rc.2` remains unqualified pending a ruling and tested
  authentication/stream adaptation. No host DSH, browser, credentials, server,
  catalogue, or session was accessed.
- qualify only `cursor-agent.headless` through official ACP registry stable
  `2026.10.01-14929f9`, after every published hop following
  `2026.09.18-9a7762b`. Research 399 freezes both platform archives, complete
  package trees, and the per-hop selected-file ledger. Preserve the headless
  baseline, claim, behavior revision, prior points, and gaps; ACP is separately
  qualified through `2026.10.01` by Research 395, and the catalogue claim is
  unchanged. The selected CLI options, NDJSON event mapping, usage, failure
  boundary, permission selection, and lifecycle remain compatible. No archive
  execution, provider prompt, authenticated catalogue/session, credential use,
  installation, or host update occurred.
- qualify only `command-code.headless` through official npm `latest`
  `1.79.1`, with an exact segment for each of the 33 published stable points,
  including the existing `1.65.0` baseline. Research 402 freezes each package
  tree and every adjacent hop. Keep the existing behavior through `1.72.4`;
  from `1.73.0`, Command Code may select configured
  `featureModels.planning` ahead of `-m` in plan mode. A private opt-in
  observation reports requested and CLI-selected model IDs with a 128-byte
  bound; `model_request_start` remains private and emits no public activity.
  The observation does not assert which remote backend served the request.
  Published holes remain excluded and no unverified-newer execution is allowed.
  Research 347 live proof remains exact `1.65.0`; the guarantee change is
  assessed for a pre-1.0 minor under Contract 036, not the urgent `v0.5.2`
  patch. No provider prompt, credential use, package execution, settings write,
  installation, host update, release, or tag occurred.
- qualify only `pi.sdk-sidecar.package` through agreed official npm/GitHub
  stable `1.1.0`, after every published hop from the exact `0.84.2`
  ceiling. Research 400 freezes all 18 exact package artifacts, complete
  package trees, per-hop file ledgers, selected SDK source classifications,
  and the corresponding `pi-ai` and `pi-agent-core` identities. Preserve
  exact unpublished gaps, claim and behavior revision, source-tag, exact Node
  and wire axes, and all route capabilities. The
  private sidecar disables the SDK 0.86 cache warmer; added model registry,
  tool modifier, and event fields do not change the selected facade. No
  package execution, provider prompt, credential use, install, or host update
  occurred.
- keep `kiro.acp` at its existing exact `2.21.4` point; official Kiro CLI
  stable `2.28.0` and all twelve published successor hops remain unqualified
  pending exact ACP V2 owner-sweep reachability and session, path, and failure
  effects. Research 394 freezes the official artifact identity and complete
  hop inventories and names the isolated no-network harness proposed for
  separate approval. The approved `.env` and owner-only boundaries do not
  qualify newer points; HTTP MCP live honouring remains exact `2.21.4`. No
  artifact execution, provider work, credential use, installation, or host
  mutation occurred.
- qualify only `cline.acp` from its existing `3.0.55` baseline through official
  npm `latest` `3.0.70`, excluding unpublished `3.0.59`. Research 397 freezes
  all fourteen published hops, wrapper and six-platform package provenance,
  complete wrapper and Darwin ARM64 runtime trees, and selected ACP source
  changes. Preserve `cline.acp.stdio-v1`, existing route limits, and the
  `load_session` evidence gate in Q-006. The independently qualified headless
  window through `3.0.70` is unchanged. No artifact was executed and no
  provider prompt, live session, credential, installation, or host update
  occurred.
- qualify only `cline.headless` through official npm stable `3.0.70` after
  every published hop from `3.0.55`; preserve `3.0.55`, the existing behavior
  revision, and the unpublished `3.0.59` exclusion. Research 390 freezes all
  wrapper and selected Darwin ARM64 runtime file trees, all six platform
  package identities, twelve tagged source paths, and the per-hop change
  ledger. Headless keeps its JSON envelope and fail-closed media handling;
  Cline may retry or continue provider work internally from `3.0.62`, while
  Swallowtail still launches one bounded process and exposes no attempt or
  usage records. ACP is independently qualified through `3.0.70` under
  Research 397. No artifact ran and no provider
  prompt, credentials, install, or host update occurred.
- extend the Qoder `qoder.headless` claim from `1.1.54` through maintained
  stable `1.1.65`, retaining `QualifiedOnly`, the baseline, claim id and
  `qoder.headless.stdio-stream-json-v2` behavior revision. Research 389 freezes
  all eleven published hops and the `1.1.61` generic failure projection for
  `repeated_tool_call_denied`; Research 328's adapter-owned `--max-turns 8`
  AgentLoop ceiling and the historical `1.1.25` decoder specimens remain.
  Research 256's independent empty skill-visibility disposition is unchanged.
- qualify only the `claude-agent.sdk.node` runtime axis through official
  Node 22.23.3. Research 387 freezes the single published hop after 22.23.2,
  signed Darwin arm64 artifacts, complete distribution inventories, and all
  Node source-path changes. Keep the existing Node claim and behavior revision,
  preserve Node 22.23.2, and leave the SDK, native, wire, sidecar, platform,
  registered-tool live, and HTTP MCP live evidence unchanged. No Node
  installation, host update, provider call, or credential use occurred.
- qualify only `cursor-agent.catalogue` through official ACP registry stable
  `2026.10.01-14929f9`, after every published hop following `2026.09.18-9a7762b`.
  Research 393 freezes exact Darwin ARM64 and Linux x64 artifacts, complete
  package trees, and per-hop selected-file classifications. Keep the baseline,
  claim, behavior revision, prior points, and gaps; Headless is separately
  qualified through `2026.10.01-14929f9` by Research 399; ACP is qualified in Research 395. The
  selected `models` command, account options,
  model identity/display mapping, failure boundary, and process lifecycle are
  unchanged. No archive execution, authenticated catalogue, provider prompt,
  credential use, installation, or host update occurred.
- qualify only `cursor-agent.acp` through official ACP registry stable
  `2026.10.01-14929f9`, after each published selected-channel hop following
  `2026.09.18-9a7762b`. Research 395 freezes the exact Darwin ARM64 and Linux
  x64 archives, complete package inventories, and selected ACP surfaces. Extend
  only the ACP claim through `2026.09.26-dd393fe`, `2026.09.28-64d2043`, and
  `2026.10.01-14929f9`; retain its baseline, claim id, behavior revision, exact
  gaps, and blocked continuation. Catalogue is separately qualified through
  `2026.10.01-14929f9` (Research 393); Headless is separately qualified
  through `2026.10.01-14929f9` by Research 399. The general installer build `2026.10.01-e373342`
  remains a separate channel. No public operation, permission, or lifecycle
  behavior changes. No provider prompt, live session, credential use, artifact
  execution, installation, or host update occurred.
- qualify only `pi.sdk-sidecar.node` from `22.23.2` through official Node 22
  stable `22.23.3`, preserving the prior point and every other Pi SDK axis.
  Research 396 freezes signed Darwin ARM64 artifacts, complete distribution
  delta classifications, the bundled root set, and offline default-TLS failure
  proof. Node `22.23.3` carries the NSS 3.125 trust snapshot with 26 prior root
  identities removed or changed; certificate and hostname verification remain
  enabled. Provider endpoint compatibility and custom or system trust are not
  inferred. No provider request, credential use, installation, or host update
  occurred.
- qualify `mistral-vibe.headless` through official PyPI and GitHub stable
  `2.26.0`. Research 384 freezes all four published hops after `2.25.4`,
  complete wheel trees, runtime/source identities, and per-hop selected-surface
  classifications. Extend the maintained segment to `2.25.4..=2.26.0`, retain
  the claim and behavior revisions, and exclude unpublished `2.25.6` and
  `2.25.9`. The one-prompt streaming command, Plan permission profile, legacy
  Python harness pin, and lifecycle remain unchanged; later stable versions are
  visible as `UnverifiedNewer`. The approved environment must leave `VIBE_CLI`
  unset or set to `python` on Vibe `2.25.7+`; Rust TUI and Unified Harness stay
  unmapped. No artifact execution, provider prompt, credential use,
  installation, or host update occurred.
- qualify `deepagents.acp` from the existing `0.1.30` ceiling through
  official npm `latest` `0.1.34`. Research 391 freezes all four package hops,
  the exact `deepagents` runtime chain through `1.14.2`, complete package
  trees, and selected-source classifications. Keep baseline `0.1.30`, claim
  id `deepagents.acp.package-window-1`, behavior revision
  `deepagents.acp.stdio-v1`, `QualifiedOnly`, and no exclusions. The ACP CLI
  and entrypoints remain byte-identical; runtime changes stay in opaque tool
  result text, inactive defaults, or model-internal handling. The `0.1.35`
  point remains unqualified. No artifact was executed and no provider
  operation, installation, credential use, or host update occurred.
- qualify `pi.rpc` through official npm `latest` and GitHub latest stable
  `1.1.0` after every published hop following `0.86.1`. Research 383 freezes
  exact package and source identity, complete npm trees, runtime chunks, and
  per-hop selected-source classifications. Preserve baseline `0.80.10`, the
  existing claim and behavior revisions, all prior segments and gaps. Add
  private command-disposition mappings from `0.99.0` and the
  `agent_settled.aborted` mapping at maintained `1.1.0`; RPC operations,
  framing, permissions, and lifecycle contract remain unchanged. Later stable
  points remain unverified. No artifact execution, provider prompt, live RPC,
  credential use, installation, or host update occurred.
- qualify `bedrock.runtime`'s Rust SDK through official `aws-sdk-bedrockruntime`
  `1.148.0`, preserving exact `1.136.0`, the `1.137.0` and `1.138.0` gaps,
  and the yanked `1.144.0` exclusion. The Runtime service and Bedrock
  catalogue service axes stay exact; catalogue SDK currentness is qualified
  separately in Research 386. Research 381 freezes every selected-channel hop
  and full package trees, plus the ConverseStream request, EventStream, usage,
  and failure boundaries; no AWS calls or host mutation occurred.
- qualify `bedrock.catalogue`'s control-plane SDK through official
  `aws-sdk-bedrock 1.161.0`; retain exact `1.148.0`, qualify
  `1.150.0..=1.155.0` and `1.157.0..=1.161.0`, and preserve unqualified
  `1.149.0` and yanked `1.156.0` gaps. Research 386 freezes all twelve stable
  artifacts, complete source trees and every changed-file hop, plus the
  selected request, response, error, retry, telemetry, and access boundaries;
  no AWS calls or host mutation occurred.
- qualify `oh-my-pi.rpc` through official npm `latest` and GitHub latest
  stable `18.8.3` on the existing `oh-my-pi.rpc-v2-v18.0.0` revision.
  Research 382 freezes all 32 published hops after `18.2.7`, exact npm
  artifact and runtime identity, complete package trees, and selected
  source classifications. Extend maintained `18.0.0..=18.8.3`; retain
  deprecated `17.2.9..=17.4.2`, claim id, decoder corpus, and exclusions
  `18.0.2`, `18.1.7`, `18.4.7`, and `18.6.2`. The selected commands,
  tools, frame bounds, lifecycle/failure/usage mapping, and permission
  tier stay fixed. Provider-internal URI resources remain within Oh My Pi's
  existing ambient `read` tool; new RPC commands stay unselected. No provider
  work, artifact execution, install, or host update occurred. A final channel
  recheck found official `18.8.4` published after the identity commit; it stays
  `UnverifiedNewer` pending a separate currentness qualification.
- qualify only `antigravity.catalogue` through official Antigravity CLI `1.3.1`
  after published stable hops `1.2.12`–`1.2.17`, `1.3.0`, and `1.3.1`.
  Research 380 freezes source commits, complete release asset manifests, and
  verified Linux x64 and Mac ARM64 artifact trees. The maintained segment keeps
  baseline `1.1.9`, claim and behavior revision, with unpublished `1.2.18`
  excluded and later `1.3.2` visibly unverified. `antigravity.headless` stays
  at exact `1.2.11` with its existing gaps and pin unchanged. No downloaded
  binary was executed, and no provider prompt, live catalogue, credential,
  installation, or host update occurred.
- qualify `qwen.headless` through official stable `@qwen-code/qwen-code`
  `0.25.0` on the existing `qwen-code.headless.v0.21.15-reasoning-control`
  revision. Research 375 freezes all six published hops after `0.24.2`, with
  complete npm tree inventories and per-hop mapped-source review. A private
  read-only working-resource guard rejects the Qwen SSH workspace path before
  run or turn process start while preserving local resource and delegated-auth
  bindings. The `0.22.4` and `0.23.5` exclusions, Plan limit at `0.22.3`, and
  exact `0.21.15` reasoning and budget controls remain unchanged; no provider
  work or artifact execution occurred.
- qualify only `claude-code.response-only` through official npm `latest` and
  GitHub latest stable `2.1.293`; npm `stable` remains the delayed `2.1.285`
  channel. Research 378 freezes every published hop after `2.1.281` across
  the npm wrapper, Darwin arm64, and Linux x64 trees. Preserve the supported
  v1 and v2 segments and existing exclusions; add maintained v3
  `2.1.282..=2.1.293` for the accepted version-specific reduction in
  symlink-linked project-instruction reads. The route remains one text-only
  turn with empty tools/MCP and no session persistence. The `.288` SIGTERM
  note is outside host-local `force_stop`, which uses SIGKILL. No artifact was
  executed, and no provider prompt, install, or host update occurred.
- qualify `opencode.acp` through the official current stable `1.18.35` after
  published hops `1.18.33`, `1.18.34`, and `1.18.35`. Research 377 freezes
  exact npm and GitHub source identities, full package trees, and every source
  hop. The existing ACP v1 v2 behavior, claim, baseline, exclusions, and
  `AllowUnverified` posture stay. HTTP MCP live honouring remains exact to
  `1.18.18`; no newer point inherits it. No provider prompt, live session,
  credential use, package installation, or artifact execution occurred.
- extend `ollama.attached` through the exact official stable points `0.35.0`
  and `0.35.1`, retaining `ollama.native-text-v1`, the prior exclusions, and
  unpublished gaps. Research 379 froze `0.40.0` as `UnverifiedNewer` because
  chat scheduling starts background local compatibility migration that can
  write converted model blobs and manifest-list entries, changing the attached
  store lifecycle and later catalogue shape. That stop remains historical;
  current official stable `0.40.1` is qualified above (Research 418). No local
  runtime, provider prompt, model download, or host mutation occurred.
- qualify `grok-build.acp` through current official npm `@xai-official/grok`
  `1.0.46`. Research 340 freezes published stable hops `1.0.31..=1.0.41`
  after the exact `1.0.30` catalogue ceiling; Research 385 freezes hops
  `1.0.42..=1.0.46`, their wrapper and platform package trees, runtime digests,
  and selected ACP surface inventories. Mapped wire and lifecycle evidence
  stays on `grok-build.acp-v1.cached-token-model-4-6-v3`.
  Published `1.0.47` through `1.0.49` remain `UnverifiedNewer`; alpha-tagged
  `1.0.50` is excluded. The `1.0.30` catalogue, exact `1.0.4`/`1.0.5`
  registered-tool courier, and HTTP MCP evidence remain independently bounded.
- keep `grok-build.catalogue` at exact `1.0.30` under `QualifiedOnly`. Research
  405 freezes all selected stable hops through official `1.0.46` and records a
  new default-not-in-list header that the current parser rejects. A same-
  contract mapping or operator ruling is needed before the catalogue claim can
  move. No live catalogue, prompt, credential, installation, or host mutation
  occurred.
- qualify the current `claude-agent.acp` stable point through official npm
  `@agentclientprotocol/claude-agent-acp` `0.87.0`, after exact published
  stable hops `0.82.0`, `0.83.0`, `0.84.0`, `0.85.0`, `0.85.1`, `0.86.0`,
  and `0.87.0`. Research 373 freezes every tarball digest, matching GitHub tag,
  complete package tree, and per file classification. Compatible extension of
  `initialize-meta-extensions-v7`; baseline, exclusions, ACP v1 operation
  surface, and `AllowUnverified` stay. Partial tool updates remain within the
  existing decoder. HTTP MCP live honouring remains exact to `0.79.0` and
  `0.81.2`; the repo local `0.81.2` development pin is unchanged. No package
  install, artifact execution, provider prompt, live initialize, or host
  mutation occurred.
- raise the qualified OpenCode HTTP ceiling from `1.18.31` to official npm
  `opencode-ai` and GitHub stable `1.18.35`. Four published hops qualify as a
  compatible extension of `opencode.http-sse.surface-19`; route declarations
  and OpenAPI remain unchanged, while provider-specific value and request
  changes are classified in Research 376. Keep baseline `1.14.48`, claim id,
  supported segments, historical gaps, and `AllowUnverified`; `1.18.36` stays
  unverified. ACP and client MCP claims are unchanged.
- keep the `gemini-cli.acp` qualified ceiling at `0.61.0`. The current
  official stable `0.63.0` is not qualified: `0.62.0` adds existing ACP v1
  pending/failed tool-call updates, and `0.63.0` adds confirmation and real
  path checks that can stop bounded-write operations under the route's
  reject-and-cancel permission policy. Research 372 records the exact
  adaptation or ruling needed. HTTP MCP live honouring remains exact
  `0.61.0`; the headless claim is untouched.
- qualify `claude-code.headless` through official stable `2.1.294` using a
  private stream-JSON behavior segment for `2.1.287..=2.1.294`, with the
  retained `2.1.220..=2.1.286` v1 segment labeled Deprecated. The adapter
  accepts forked assistant frames with a nullable stop reason, retains bounded
  usage from the terminal result, and keeps plan mode, the read-only tool set,
  and user, project, and local hooks enabled. Exact published-binary review
  covers the `2.1.294` instruction-form hook and Stop/SubagentStop decisions;
  v2 is Maintained and `2.1.295` remains `UnverifiedNewer`. Research 423
  records the adaptation.
- close the Claude Agent SDK command-admission race when its pump rejects an
  unsolicited event or reaches EOF. The pump now closes admission and resolves
  pending commands before escalation and process wait; command registration
  rechecks under the pending lock, so close cannot wait for a response from a
  stopped reader.
- keep the `codex.exec` qualified ceiling at `0.155.1` after the currentness
  sweep to official `0.161.0`. `0.156.0` changes projectless thread-start
  trust behavior; `0.157.0` binds host-managed application network policy to
  ordinary exec. Both need provider-free adaptation and an operator ruling
  before qualification can move. The intervening and later stable points
  remain visible `UnverifiedNewer`; the claim, behavior revisions, segments,
  exclusions, and independent app-server claim are unchanged. Research 370
  freezes npm/GitHub identities, every wrapper/platform file digest, and
  source-hop classifications. No downloaded artifact was executed.
- record official Gemini CLI headless currentness through `0.63.0` without
  advancing the existing `0.61.0` ceiling: Research 371 freezes published
  hops `0.62.0` and `0.63.0` plus complete npm/source trees. The selected
  `0.63.0` Plan Mode authority, noninteractive permission, and
  tool-output/context changes were assessed under the bounded adaptation
  approved in decision de317828. Research 417 records the source-level stop
  and remaining enforcement gate. Both later points remain `UnverifiedNewer`,
  and the unpublished `0.56.1` and `0.59.1` exclusions remain in force.
- qualify only `codex.app-server` through official npm/GitHub stable `0.161.0`;
  Research 388 freezes package and runtime identities, complete source trees,
  all twelve selected stable hops, and the exact selected-route policy proof.
  The claim keeps its baseline, ID, prior segments, behavior revisions, and
  exclusions, with private revisions for accepted managed policies and the
  existing top-level `.aws` read-only protection. `codex.exec` remains
  independently qualified through `0.155.1`. The `.aws` workspace-write
  narrowing still needs Contract 036 patch-compatibility classification before
  v0.5.2.
- project one validated `claude-agent.sdk` main-loop usage snapshot per
  completed SDK result through `ProviderObservation::Usage`, including
  input/output and cache-read/cache-write token dimensions. Required counts
  are checked numeric safe integers; omitted cache dimensions stay absent;
  cumulative `modelUsage`, cost and context fields are not projected.
  Research 368 records the exact `0.3.284` declarations and the separate
  `Query.getContextUsage` access path. The prepared sidecar does not expose
  current context occupancy, which cannot be derived from token usage alone.
- separate registered-tool opening and lease deadlines. Claude Agent SDK
  registered tools now live until their session closes after ready, while
  per-call bounds and an optional explicit lease deadline remain enforced.
  Existing operation-scoped callers keep their previous deadline behavior.
  A virtual-clock fake-SDK regression covers a delayed call after open expiry
  and a later call on the same connected courier.
- qualify `claude-agent.sdk` through the Oct 7 official npm latest observation
  `@anthropic-ai/claude-agent-sdk` `0.3.293` carrying embedded native
  `2.1.293`. Research 416 freezes every published hop from the retained
  `0.3.284`/`2.1.284` baseline, exact npm integrity and native manifest
  identities, complete package trees, and per-hop classifications. The
  package and native claims keep their baselines, claim ids, behavior
  revision, `QualifiedOnly` posture, and point-for-point coupling. Selected
  query, session, permission, model, tool-admission, MCP-stdio, usage, and
  close mappings stay compatible; the `0.3.285` server `alwaysLoad` metadata
  remains a server-controlled discovery choice, with required servers still
  requested and mediated. The Node segment remains separately qualified
  through `22.23.3` (Research 387); wire and sidecar source stay exact.
  Prepared callers may now choose one of the ten typed package/native pairs;
  existing callers keep the `.293` default. The prepared plan carries that
  pair to the shipped sidecar, which verifies both identities before SDK
  construction. Fake package/native fixtures exercise all ten pairs without
  extending the separate live registered-tool gate.
  Research 301 live registered-tool acceptance remains bound to
  `0.3.259`/`2.1.259` and does not transfer. No provider operation,
  downloaded-artifact execution, or host mutation occurred.
  The Oct 8 npm re-probe found current `latest`/`next` at `0.3.294` with
  embedded native `2.1.294`; that newly published hop remains unqualified
  pending selected-surface classification (Research 416).
- raise the Claude Agent ACP qualified ceiling from `0.79.0` to official npm
  `@agentclientprotocol/claude-agent-acp` `0.81.2`. Compatible extension of
  `claude-agent.acp.initialize-meta-extensions-v7`: selected mapped ACP
  routes stay, `session/close` → `teardownSession` → `closeQueryStream` and
  the `mcpServers` HTTP mapping are byte-identical across every hop, and
  `query.interrupt()` remains unbounded. The ACP SDK pin moves `1.4.0` →
  `1.5.0` with schema `PROTOCOL_VERSION` still `1`. `0.80.0` adds an optional
  compaction `cancel()` interrupt that is a no-op without advertised
  `session.compaction`; `0.81.0` adds capability-gated session notices;
  `0.81.1` extracts managed-policy env apply; `0.81.2` adds unmapped native
  subagent and exit-plan surfaces. HTTP MCP honouring is accepted on exact
  `0.79.0` and `0.81.2` (Research 361, 364). Unpublished gaps stay
  incompatible. At the Research 363 checkpoint, synthetic `0.82.0` was the
  next visible `UnverifiedNewer`; Research 373 later qualified published
  `0.82.0` through `0.87.0`. The repo-local sidecar pin follows `0.81.2`.
  Claude Code stream-JSON and the Claude Agent SDK sidecar stay separate
  families. Research 363.
- accept `gemini-cli.acp` HTTP MCP honouring on host exact `0.61.0`.
  Research 362: frozen `0.61.0` Plan mode excludes unannotated MCP tools
  (Research 360 `tool_not_called`); `--approval-mode default` plus
  gate-owned `proceed_once` is the narrowest path that can complete the
  call. Harness proof first (honouring tuple, Plan `tool_not_called`,
  default-without-allow-once `permission_observed`). One live attempt
  accepted: connect, list, one tool call, `Completed`, `Clean`. Model
  recorded `auto`. `client_mcp_servers` is Yes on that exact ACP point
  only; later window points stay unqualified. Headless MCP-disabled path
  unchanged. No second attempt. The live binary stays behind `live-probes`
  and `SWALLOWTAIL_LIVE_GEMINI_ACP_HTTP_MCP`.
- accept `claude-agent.acp` consumer HTTP MCP live honouring on exact
  `claude-agent-acp` `0.79.0`: Research 361 records the one authorized
  second attempt (Tom, 2026-09-26), which connected, listed the tool,
  completed one tool call, ended the turn `Completed`, and closed `Clean`
  (cleanup class `clean`, no code, no stage; model `claude-sonnet-4-6` as
  provenance). The harness proof passed first; the pin, host install,
  login, auth, gate deadline, and production cleanup path are unchanged.
  Research 361 retains the exact `0.79.0` acceptance as prior evidence;
  Research 364 extends `client_mcp_servers` to exact `0.81.2` after one
  additional authorized attempt. The earlier Research 352 spent stop stays
  unreconstructed. No raw provider stream, bearer, account, session id, or
  private path is retained.
- spend the one authorized `gemini-cli.acp` HTTP MCP live attempt on host
  exact `0.61.0`. Research 360: harness proof passed first on the read-only
  Plan profile; frozen `0.61.0` evidence explains Research 356's
  `mode_rejected` as the untrusted-folder clamp to `default`; the live record
  is typed stop `tool_not_called` (MCP `initialize` and `tools/list`
  reached the disposable server; the one turn did not call the tool).
  Honouring is not accepted. `client_mcp_servers` stays No. No second
  attempt. The live binary stays behind `live-probes` and
  `SWALLOWTAIL_LIVE_GEMINI_ACP_HTTP_MCP`.
- qualify exact Antigravity `1.2.11` headless on a retry-disabled behaviour
  revision: Research 359 proves `AGY_CLI_MODEL_API_MAX_RETRIES` in the
  frozen `1.2.11` artifact parses with `ParseUint(_, 10, 32)` into
  `ModelAPIRetryConfig.max_retries`, so `0` disables provider-managed
  model-request retry to exactly one attempt, finite `N` allows exactly
  `N+1` attempts on every listed retryable class (502, 503, 504, 429,
  mid-stream interruption), and invalid values warn and keep the default.
  The new `1.2.11..=1.2.11` headless segment on
  `antigravity.stream-json.cli-1.1.8-artifact-1.2.11-retry-disabled-v1`
  requires `AGY_CLI_MODEL_API_MAX_RETRIES=0` in its approved environment
  and takes no Contract 023 exception. The claim bumps to
  `antigravity.headless.release-window-2` with `1.1.9..=1.1.17` relabeled
  `Deprecated` per Contract 029, and dispatch enforces the `1.2.11`
  `--effort` mapping (a planned low, medium, or high effort is required
  for runs and continuation turns; omission is rejected, never defaulted).
  `1.1.18..=1.2.10` stay unqualified until per-point pin evidence lands.
  Loopback evidence only: no provider call, login, or host change. The
  `1.2.11` `--effort` mapping (explicit `--model` requires `low`,
  `medium`, or `high`) is recorded in the milestone.
- raise the Gemini CLI ACP and headless ceilings through official `0.61.0`:
  Research 358 freezes `0.60.0` and `0.61.0` from npm and GitHub, reproduces
  Research 324's `0.59.0` digests, and inventories every tagged-source hop.
  Every selected ACP, headless, option and retention source is
  byte-identical; the host bundle equals the official npm bin entry. Both
  claims advance to maintained `0.51.0..=0.61.0`, excluding unpublished
  `0.56.1` and `0.59.1`, on `gemini-cli.acp.v0.51.0` and
  `gemini-cli.headless.stream-json.v1`. The ACP `mcpServers` HTTP mapping is
  unchanged. Flash rollout model routing, build-file protection and stdio MCP
  env filtering stay unmapped. Unpublished `0.61.1` stays `UnverifiedNewer`.
  No provider operation or host mutation occurred.
- qualify `kimi-code.local-server` through official `@moonshot-ai/kimi-code`
  `2.1.1` under Contract 023 `AmbientHost` (Q-004 B, Research 357). From
  `0.40.0` Bash `cwd` is not checked against workspace roots; that check
  was never a Swallowtail isolation claim. Selected REST/WebSocket v2,
  including the `2.0.0` same-package major-line reset, stays on
  `kimi.local-server.rest-ws-v2-heartbeat-ping`. Claim id becomes
  `kimi.local-server.executable-window-6`, posture returns to
  `AllowUnverified`, and unpublished `0.39.2`, `0.40.2`, `0.41.1`,
  `0.42.1`, `0.43.2`, `1.x`, and `2.0.3` stay incompatible. Synthetic
  `2.1.2` is unverified newer. `disabled_tools` stays a consumer opt-out
  with exact name `Bash` and is not pinned. ACP and headless stay
  untouched. Research 282 and 326's fail-closed reading is withdrawn.

- raise the Antigravity catalogue ceiling through official `1.2.11` and put
  the `antigravity.headless` stop to the operator: Research 353 freezes
  `1.2.8` through `1.2.11` with both platform digests, reproduces Research
  346's `1.2.7` boundary, and classifies every published hop under the
  2026-09-15 release-notes authority. No hop names a selected `agy models`
  change, so the catalogue claim advances to maintained `1.1.9..=1.2.11` on
  `antigravity.catalogue.cli-1.1.8-artifact-1.1.9-v1`. Headless stays at
  maintained `1.1.9..=1.1.17` because no later release publishes a finite
  model-retry attempt bound or disable control; its unqualified gap becomes
  `1.1.18..=1.2.11`, and Research 353 raises the Contract 023 acceptance,
  retry-pin, and keep-ceiling options to Tom. The `1.2.11` `--effort` mapping
  is a selected change for any future headless milestone. No provider
  operation or host mutation occurred.
- keep the typed cleanup diagnostic on the `claude-agent.acp` HTTP MCP live
  gate. Research 355 diagnoses the Research 352 stop without a provider: the
  spent record kept only the gate's own `cleanup_failed` stop name and no
  diagnostic code, so the record now keeps the cleanup class, the exact
  diagnostic code, and the adapter's stage tag, and the gate prints them; the
  turn-start failure path keeps the close outcome instead of the turn error;
  and the disposable loopback listener no longer drops a silent GET SSE
  stream or a persistent HTTP/1.1 connection. The harness proves an idle SSE
  stream survives, fails if the record drops the diagnostic, and keeps the
  provider message body out of the record. The frozen `0.79.0` close path is
  traced with the provider/Swallowtail split, and the leading cause is named
  as a hypothesis. No live attempt, no claim change, and the matrix cell
  stays No.
- raise the Ollama attached-runtime qualified ceiling through official
  `0.34.4`: Research 350 freezes both published hops after `0.34.2` with
  tag/commit/tree/tarball and selected-file hashes, and reproduces Research
  342's `0.34.2` hashes. `ShowResponse.thinking` is additive and ignored by
  the catalog decoder; remaining ChatHandler and leftover routes.go deltas
  stay bounded unmapped. Qualify `0.34.3` and `0.34.4` as a compatible
  extension of `ollama.native-text-v1`. Keep the baseline, claim identity,
  behavior revision, historical exclusions, decoder specimen, and
  `AllowUnverified`. Synthetic later-stable `0.34.5` stays visibly
  unverified. No provider operation or host mutation occurred.
- raise Claude Code headless through official `2.1.281` as a compatible
  extension of `claude-code.headless.stream-json.v1`, and split response-only
  into v1 `2.1.227..=2.1.278` plus v2 `2.1.280..=2.1.281` under the Contract
  039 narrowed built-in-hook guarantee. Unpublished `2.1.279` is an explicit
  exclusion. v2 without a project location launches in an adapter-owned empty
  directory. The nine `@builtin` plugins that `--safe-mode` keeps from
  `2.1.280` are disclosed in the Claude prepared guide. Watcher stays exact
  `2.1.251`. Research 348.
- freeze Claude Code `2.1.280` and `2.1.281` official artifacts and built-in
  hooks in Research 341. The `2.1.281` default-enabled `agents-md` hook can
  add project instructions despite `--safe-mode`; no selected writable
  setting disables all built-ins. g06.018 takes the narrowed-claim escalation
  branch, leaving both qualified ceilings at `2.1.278` pending a ruling.
- rebind the Goose `goose.acp` claim to exact `1.50.1` under the new
  `goose.acp.stdio-v2.auth-required` behavior revision. Research 328
  re-probed official GitHub `v1.50.1`, classified the `1.50.0..1.50.1` MCP
  protocol-version default change as unmapped on the selected route, and
  carried the typed provider-authentication binding on both `session/new` and
  `session/prompt` into the adapter diagnostic
  `swallowtail.goose.acp.auth_required`. Research 319's historical stop and
  the independently gated builtin, mode, lifecycle, and effort surfaces stand.
- qualify `goose.acp` from its `1.50.1` ceiling through official GitHub stable
  `1.53.0`. Research 392 freezes all three published successor hops, complete
  source tag trees, Darwin ARM64 asset digests, and per-hop selected-source
  classifications. Preserve baseline `1.50.1`, claim id
  `goose.acp.release-window-1`, and behavior revision
  `goose.acp.stdio-v2.auth-required`; maintain the four exact published
  points while interstitial versions stay incompatible and later stables may
  be `UnverifiedNewer`. Usage remains unmapped and HTTP MCP live honouring
  remains unqualified. No provider prompt, live session, artifact execution,
  credential use, installation, or host update occurred.
- advance the Qoder `qoder.headless` claim to one exact `1.1.54`
  `QualifiedOnly` point on the new adapter-private
  `qoder.headless.stdio-stream-json-v2` behavior revision. Research 328 froze
  official npm `1.1.54` after the `1.1.52` stop and recorded the deliberate
  adapter-owned `--max-turns 8` AgentLoop ceiling plus its
  `error_max_turns` provider-failure shape. The historical `1.1.25` decoder
  specimens and Research 256's independent empty skill-visibility disposition
  remain unchanged.

### Added
- prove the `gemini-cli.acp` consumer HTTP MCP live harness against a fake
  ACP agent and a disposable loopback HTTP MCP server, and land the isolated
  exact `0.59.0` opt-in gate behind `live-probes` and
  `SWALLOWTAIL_LIVE_GEMINI_ACP_HTTP_MCP`. Typed diagnostics stay on every
  stop, including prepare-error, no-usage, auth pre-check, and cleanup. Two
  cargo live runs already happened before Tom 2026-09-26 ruled no Gemini
  usage: first `host_version` before ACP, then `mcp_not_connected` with
  `swallowtail.gemini.acp.mode_rejected`. Honouring is not accepted. The
  first isolated-`0.59.0` open remains that `mode_rejected` failure.
  `client_mcp_servers` stays No. No third isolated-`0.59.0` run. Research
  356. The later host-`0.61.0` attempt is Research 360.
- prove the `claude-agent.acp` consumer HTTP MCP live harness against a fake
  ACP agent and a disposable loopback HTTP MCP server, pin the repo-local
  `@agentclientprotocol/claude-agent-acp` sidecar to exact `0.79.0`, and run
  the one authorized live attempt. Honouring was not accepted: typed stop
  `cleanup_failed`. `client_mcp_servers` stays No. The live binary stays
  behind `live-probes` and
  `SWALLOWTAIL_LIVE_CLAUDE_AGENT_ACP_HTTP_MCP`. No second attempt. Research
  352.
- wire Contract 063's consumer-supplied streamable-HTTP MCP placement into
  `claude-agent.acp` production `session/new`. A session declares at most one
  HTTP entry under `swallowtail-claude-agent-acp`. Encoding emits ACP
  `type: "http"` with the consumer URL and headers verbatim; `sse` stays
  modelled and unemitted. The public encoder returns
  `ClaudeAgentAcpEncodedMcpServers`, whose `Debug` form redacts URL and header
  values; the wire JSON stays crate-private. URL and header values stay out of
  failures, diagnostics, activity, receipts, `Debug`, and plan fingerprints.
  The Contract 061 placement projection names `consumer-supplied-http`.
  Feature matrix MCP cells stay No as a producer gap naming g06.033:
  emission is proven, live honouring of a remote tool call is not.
  Research 351, g06.033.
- wire Contract 063's consumer-supplied streamable-HTTP MCP placement into
  `goose.acp` production `session/new`. A session declares at most one HTTP
  entry under `swallowtail-goose-acp`. Encoding emits ACP `McpServer::Http`
  with the consumer URL and headers verbatim; SSE is not offered because the
  provider rejects it. The public encoder returns `GooseAcpEncodedMcpServers`,
  whose `Debug` form redacts URL and header values; the wire JSON stays
  crate-private. URL and header values stay out of failures, diagnostics,
  activity, receipts, `Debug`, and plan fingerprints. The Contract 061
  placement projection names `consumer-supplied-http`. Feature matrix MCP
  cells stay No: emission is proven, live honouring of a remote tool call is
  not. Research 351, g06.036.
- wire Contract 063's consumer-supplied streamable-HTTP MCP placement into
  `copilot-cli.acp` production `session/new`. A session declares at most one
  consumer HTTP entry under `swallowtail-copilot-cli-acp`. HTTP encoding
  emits ACP `type: "http"` with the consumer URL and headers verbatim; `sse`
  stays modelled and unemitted. Stdio client entries are not offered: the
  provider rejects them, and a colliding name is a typed refusal against the
  route-owned reserved name. The public encoder returns
  `CopilotCliAcpEncodedMcpServers`, whose `Debug` form redacts URL and header
  values; the wire JSON stays crate-private. URL and header values stay out
  of failures, diagnostics, activity, receipts, `Debug`, and plan
  fingerprints. The Contract 061 placement projection names
  `consumer-supplied-http`. Feature matrix MCP cells stay No: emission is
  proven, live honouring of a remote tool call is not. Research 351, g06.034.
- prove `opencode.acp` honours a consumer-supplied streamable-HTTP MCP entry
  on installed exact `1.18.18`. One live attempt accepted: connect,
  `tools/list`, one `tools/call`, completed turn, clean cleanup.
  `client_mcp_servers` is Yes on that exact point only; later window points
  stay unqualified for honouring. The host default agent model is unverified;
  the claim does not depend on it. The live gate records the selected default
  agent's model override, else the root `model`, only after that definition
  and existing host auth are present, and stops with `no_usable_model` when
  those are missing. Harness proof is a default-feature test; the live binary
  stays behind `live-probes` and an env gate. The disposable loopback MCP
  server is test-only. Research 349, g06.028.
- add the OpenCode ACP production route `opencode.acp` in
  `swallowtail-adapter-opencode`, unflattened from `opencode.http`. Axis
  `opencode.executable`, claim `opencode.acp.executable-window-1`, compiled
  behavior `opencode.acp-v1.client-mcp-servers-v2` for `1.18.31..=1.18.32`,
  with accepted-but-older `opencode.acp-v1.client-mcp-servers-v1` covering
  deprecated `1.18.18..=1.18.30`. The driver pins `opencode acp --pure`,
  records provider-fixed `protocolVersion` `1` without inferring acceptance,
  admits one stdio MCP entry named `swallowtail-opencode-acp`, carries that
  declaration onto working-state restoration, and models the URL-plus-header
  `http`/`sse` placement behind the contract gate. Feature matrix MCP cells
  stay No: Research 337 proved representability, not live honouring. No live
  ACP session, login, install, or host update. Research 337, g06.016.
- wire Contract 063's consumer-supplied streamable-HTTP MCP placement into
  `opencode.acp` production `session/new`. A session declares at most one
  consumer entry, stdio or HTTP, under `swallowtail-opencode-acp`. HTTP
  encoding emits ACP `type: "http"` with the consumer URL and headers
  verbatim; `sse` stays modelled and unemitted. The public encoder returns
  `OpenCodeAcpEncodedMcpServers`, whose `Debug` form redacts URL and header
  values; the wire JSON stays crate-private. URL and header values stay
  out of failures, diagnostics, activity, receipts, `Debug`, and plan
  fingerprints. The Contract 061 placement projection names
  `consumer-supplied-http`. Feature matrix MCP cells stay No: emission is
  proven, live honouring of a remote tool call is not. Research 337, g06.019.
- wire Contract 063's consumer-supplied streamable-HTTP MCP placement into
  `kiro.acp` production `session/new`. One `KiroAcpRemoteMcpPlacement` under
  the route-owned name `swallowtail-kiro-acp` emits ACP `type: "http"` with
  the consumer URL and headers verbatim; the provider's `stdio`, `sse`, and
  `acp` forms stay out. `KiroAcpEncodedMcpServers` redacts URL and header
  values in `Debug`, keeps the wire JSON crate-private, and is never an
  acceptance claim: `is_honoured()` is always `false` and `gates()` names the
  initialize-advertisement-unproven, governance-drop, and
  agent-config-override gates Research 351 leaves open.
  `KiroAcpHttpAdvertisement::from_initialize` classifies the advertisement
  without blocking emission. The
  Contract 061 placement projection names `consumer-supplied-http`. Feature
  matrix MCP cells stay No: emission is proven, live honouring of a remote
  tool call is not. Research 351, g06.037.
- wire Contract 063's consumer-supplied streamable-HTTP MCP placement into
  `gemini-cli.acp` production `session/new` at the route's current point
  `0.59.0`. A session declares at most one consumer entry under the
  route-owned name `swallowtail-gemini-acp`; encoding emits ACP
  `type: "http"`, which the provider maps onto its `httpUrl` transport with
  the declared headers on `requestInit.headers` (Research 351). The public
  encoder returns `GeminiAcpEncodedMcpServers`, whose `Debug` form redacts
  URL and header values; the wire JSON stays crate-private. Values pass
  verbatim and stay out of failures, diagnostics, activity, receipts,
  `Debug`, and plan fingerprints; omission keeps `mcpServers`
  byte-identically empty. The prepared facade admits the placement through
  `GeminiSessionProfileInput::with_http_mcp_placement`, carries it onto
  working-state restoration, and publishes it through Contract 061's
  projection as one namespaced `mcp.placement` row naming
  `consumer-supplied-http` and `swallowtail-gemini-acp`; omission stays
  silent and no URL or header value is carried. The provider honours the
  entry only after its authentication completes, so an unauthenticated open
  fails typed as `swallowtail.gemini.acp.auth_required` — bound to Gemini
  `0.59.0`'s actual `session/new` error strings (`Authentication required.`,
  `Gemini API key is missing or not configured.`, and the bundled SDK's
  `Authentication required` default) — and never drops the entry. The
  `gemini-cli.headless` MCP-disabled path is unchanged, and the composite
  `client_mcp_servers` cell stays a producer gap naming the live gate:
  emission is not honouring. No live session, login, install, or host
  update. Research 351, g06.035.

### Changed
- accept the exact `command-code.headless` `1.65.0` live surface on
  `deepseek/deepseek-v4-flash`. Research 347 records one authorized gate:
  structured one-turn completion and the Contract 043 two-turn private
  exact-id continuation both `Completed` with `Clean` cleanup. Research 330
  stays the exact-`1.54.0` paid-model record; Research 116/118 stay bound to
  `1.15.1`. g06.029.
- rebind the exact `command-code.npm` `QualifiedOnly` point from `1.54.0` to
  official npm `command-code` `1.65.0` with claim
  `command-code.headless-window-1` and behavior
  `command-code.agent-event-ndjson-v1` unchanged. Research 339 froze all 19
  published stables after `1.54.0`; selected invocation, AgentEvent, result,
  usage, plan mode, retention, and local lifecycle stay compatible. Research
  330 live acceptance stays bound to exact `1.54.0` and is gated at `1.65.0`;
  Research 116/118 stay bound to `1.15.1`. Unpublished `1.66.0` stays
  incompatible. No prompt, login, install, host update, or downloaded-artifact
  execution. g06.021.
- raise the qualified OpenCode HTTP ceiling from `1.18.30` to official npm
  `opencode-ai` `1.18.31` on the `opencode.server` axis. Compatible extension
  of `opencode.http-sse.surface-19`: selected HTTP/SSE route files and OpenAPI
  stay byte-identical, and the published GitHub tags diverge, so the hop is
  proven from complete source-tree inventories rather than a commit range.
  Unmapped remote-config auth defect-to-400 mapping, unmapped OpenCode ACP
  restore/config-option work, the unmapped TUI exit-status change, and
  unmapped GitHub Copilot summarized-thinking request shaping are the only
  shipped server source changes; provider SDK bumps stay provider-facing.
  Baseline `1.14.48`, claim id, historical gaps, and `AllowUnverified` stay;
  unpublished `1.18.32` remains visible `UnverifiedNewer`. Research 332, g06.010.
- raise both qualified Claude Code ceilings from `2.1.270` to official npm
  `@anthropic-ai/claude-code` `2.1.278`: headless `2.1.220..=2.1.278` and
  response-only `2.1.227..=2.1.278`. Compatible extension of
  `claude-code.headless.stream-json.v1` and
  `claude-code.response-only.stream-json.v1`. All eight published hops after
  the ceiling were retrieved and classified on both platform builds; every
  selected flag keeps an identical constructor-site fingerprint intersection,
  the format, effort, and permission enumerations are unchanged, and the
  required `init` keys plus `stream_event`, `hook_started`, `result`, and
  `thinking_tokens` presence hold. Wrapper files except `package.json` and
  `sdk-tools.d.ts` are byte-identical across all nine compared versions, and
  every `sdk-tools.d.ts` delta is SDK tool declaration content the routes do
  not consume. Host `claude` was not installed. Unpublished `2.1.244`,
  `2.1.249`, `2.1.253` through `2.1.256`, `2.1.262`, and `2.1.264` stay
  incompatible; unpublished `2.1.279` remains visible `UnverifiedNewer`.
  Baselines, claim ids, `AllowUnverified`, watcher exact `2.1.251`, and every
  feature-specific exact-version set stay. Research 331, g06.009.
- raise the shared `codex.cli` ceiling for Codex exec and app-server from
  qualified `0.154.0` through official npm `@openai/codex` `0.155.1`.
  Research 333 freezes both published stables `0.155.0` then `0.155.1` as a
  compatible extension of `codex.exec.jsonl-v1`,
  `codex.app-server.v2.workspace-roots`, and
  `codex.app-server.lifecycle.v1.strict-descendant-hard-delete`. Keep
  baseline `0.80.0`, both claim ids, and `AllowUnverified`. Pin newly
  interior unpublished `0.154.1` incompatible alongside `0.149.2`,
  `0.150.2`, `0.151.1`, and `0.152.2`. After qualification, unpublished
  `0.155.2` is the first visible `UnverifiedNewer` point. Feature-specific
  exact pins stay on the `0.147.0..=0.149.1` probed points. Voice,
  code-mode-host, attachments, managed-daemon, and TUI stay unmapped.
  Research 333.
- raise the Qwen Code headless qualified ceiling through official npm
  `@qwen-code/qwen-code` `0.24.2`: Research 334 freezes every published hop
  after `0.23.3` (`0.23.4`, `0.24.0`, `0.24.1`, `0.24.2`) and classifies the
  selected stream, controls, help, session, and Plan surfaces as a compatible
  extension. Extend the maintained `0.22.0..=0.24.2` segment with unpublished
  interior `0.22.4` and `0.23.5` kept incompatible, keep the exact
  Plan set bounded at `0.22.3`, keep exact `0.21.15` reasoning and budgets,
  preserve historical gaps and `AllowUnverified`, and leave board/sandbox,
  goal workflow, Web Shell, daemon, ACP, Model Studio, and other adjacent
  deltas unmapped. No provider operation or host mutation occurred.
- raise the Claude Agent ACP qualified ceiling from `0.76.0` to official npm
  `@agentclientprotocol/claude-agent-acp` `0.79.0`. Compatible extension of
  `claude-agent.acp.initialize-meta-extensions-v7`: selected mapped ACP routes
  stay, the ACP SDK pin stays `1.4.0`, and `dist/index.js`, `dist/settings.js`,
  `dist/utils.js`, and `dist/lib.js` are byte-identical across every hop, so
  mode ids/categories, `plan`/`acceptEdits`, permission option kinds, and the
  effort config id stay. `0.77.0` removes the unmapped `agent` config option
  and changes the multi-select Other description; `0.78.0` adds
  capability-gated `compaction_update` that Swallowtail does not advertise and
  changes the single-select Other description; `0.79.0` bumps the unmapped
  Agent SDK pin to `0.3.274` and keeps command text in shell permission
  titles. Already-mapped form elicitation accepts the two new Other
  description strings. Unpublished `0.58.0`, `0.73.1`, `0.74.1`, `0.75.2`,
  `0.76.1`, `0.77.1`, and `0.78.1` stay incompatible; synthetic unpublished
  `0.80.0` remains visible `UnverifiedNewer`. Claude Code stream-JSON and the
  Claude Agent SDK sidecar stay separate families. Research 335.
- extend the qualified Oh My Pi RPC `18.x` package segment from
  `18.0.0..=18.1.22` to `18.0.0..=18.2.7` on the unchanged
  `oh-my-pi.rpc-v2-v18.0.0` behavior revision. Official npm and GitHub
  latest is `18.2.7`. Research 345 froze the previous ceiling `18.1.22`
  and every published hop `18.2.0` through `18.2.7`: selected JSONL wire
  files `rpc-frame.ts`, `rpc-input.ts`, `rpc-messages.ts`, and
  `host-uris.ts` are byte-identical; remaining mapped hops are unmapped
  skill, login-secret, backpressure-spool, LSP/DAP framing, import-path,
  or append-only argv changes. Claim id `oh-my-pi.rpc.package-window-2`,
  retained deprecated `17.2.9..=17.4.2`, exclusions `18.0.2`/`18.1.7`,
  `AllowUnverified`, and the `oh-my-pi-rpc-17.2.9` decoder corpus stay.
  Unpublished `18.2.8` stays permitted `UnverifiedNewer`. `pi.package`
  stays a separate axis. Not a major-line reset, new public operation,
  or new driver/facade.
- raise the Cursor Agent catalogue, ACP, and headless qualified ceiling
  through official `2026.09.18-9a7762b`: Research 343 freezes both
  published hops after `2026.09.10-fd3934a` with a complete tree inventory
  and classifies the selected CLI definitions, ACP initialize subset, and
  stream-json event keys as unchanged on Swallowtail's selected client.
  Add exact milestones `2026.09.15-d2fe57e` and `2026.09.18-9a7762b` with
  no inferred gap, keep the three distinct route claims, historical
  milestones, exact feature-specific sets, and `AllowUnverified`, and leave
  negotiated `sessionCapabilities.subagents`, worker/persist flags,
  SEA/native packaging, ACP load/replay, and continuation recovery
  unmapped or blocked. Older published `2026.08.25-3e8eec8` and
  `2026.09.08-6caf4ff` stay independently unqualified gaps. No provider
  operation, downloaded-artifact execution, or host mutation occurred.
- raise the Pi RPC qualified ceiling from `0.85.1` to official npm
  `@earendil-works/pi-coding-agent` `0.86.1`. Compatible extension of
  `pi.rpc.strict-lf-v0.84.0-message-update-delta`: selected mapped commands
  and argv stay; published `0.86.0` is also qualified. `0.86.0`
  `{ source: "rpc" }` on already-mapped `steer` / `follow_up` covers
  unmapped extension input handlers and is a no-op under selected
  `--no-extensions`. `0.86.1` `META_API_KEY` help, Meta Muse, compile
  cache, cache warming, `/bug`, Radius, compaction budgets, custom-provider
  `TranscriptContext`, and `user_bash` fail-closed stay unmapped.
  Unpublished `0.83.1`, `0.84.5`, and `0.85.2` stay incompatible;
  unpublished `0.86.2` remains visible `UnverifiedNewer`. `pi.sdk-sidecar`
  stays exact `0.84.2`. Research 344.
- extend the Antigravity catalogue claim from maintained `1.1.9..=1.2.2`
  to maintained `1.1.9..=1.2.7` on `antigravity-cli.release` with the
  unchanged `antigravity.catalogue.cli-1.1.8-artifact-1.1.9-v1` behavior
  revision, baseline `1.1.9`, and `AllowUnverified` posture. Research 346
  froze official GitHub `1.2.3` through `1.2.7` with both platform
  digests; every public hop changes only `CHANGELOG.md`, and the release
  notes name no selected-path change to `agy models`. Headless stays
  maintained `1.1.9..=1.1.17` at the Research 283 `1.1.22` provider-managed
  retry stop; `1.2.6` and `1.2.7` deepen that gap, so `1.1.18..=1.2.7`
  stay unqualified. Unpublished `1.2.8` remains visible
  `UnverifiedNewer`. Gemini CLI and `antigravity-acp` were not touched.
  Research 346.
- raise the Ollama attached-runtime qualified ceiling through official
  `0.34.2`: Research 342 freezes all four published hops after `0.33.2`
  with tag/commit/tree/tarball and selected-file hashes. The native decoder
  now accepts and ignores the additive `0.33.3` `prompt_eval_cached_count`
  metrics key named by Research 313, then qualifies `0.33.3`, `0.34.0`,
  `0.34.1`, and `0.34.2` as a compatible extension of
  `ollama.native-text-v1`. Keep the baseline, claim identity, behavior
  revision, historical exclusions, decoder specimen, and `AllowUnverified`.
  Synthetic later-stable `0.34.3` stays visibly unverified. No provider
  operation or host mutation occurred.
- extend the qualified Oh My Pi RPC package window from
  `17.2.9..=17.4.0` to two segments on `oh-my-pi.package`: retained
  `17.2.9..=17.4.2` on the unchanged `oh-my-pi.rpc-v2-v17.2.9` behavior
  revision, and a distinct adapter-private `18.0.0..=18.1.22` segment on the
  new `oh-my-pi.rpc-v2-v18.0.0` revision. Contract 029 gives a claim its own
  revision, so the claim id moves from `oh-my-pi.rpc.package-window-1` to
  `oh-my-pi.rpc.package-window-2`; because the `18.x` segment carries the
  newest behavior revision, the retained `17.x` segment reports `Deprecated`
  while staying executable. Research 327 froze all 36 published npm stables
  from `17.4.0` through official `18.1.22` with reproduced registry
  integrity, shasum, tarball, `dist/cli.js`, shipped file-count, and GitHub
  tag-commit identity plus one deterministic per-hop shipped-tree inventory
  before any claim changed: `rpc-messages.ts`, `rpc-input.ts`, `host-uris.ts`,
  and `message-framing.ts` are byte-identical across all 36 versions,
  `rpc-types.ts` from `17.4.2`, and `docs/rpc.md` is blob `310b4470` from
  `v17.4.2` through `v18.1.22`. The later `17.x` hops are additive or
  advisory (an unmapped background-command callback, an accurate
  `agentInvoked` field, optional select `optionDetails`), and every mapped
  `18.x` hop is byte-identical, unmapped, additive, client-library, or a
  resolved session-scoped persistence change with the adapter's asserted
  `get_state` values unchanged. `18.0.2` and `18.1.7` are explicit
  exclusions; the npm-unpublished GitHub tags `17.4.3` and `17.4.4` stay
  incompatible between the segments; `18.1.23` stays permitted
  `UnverifiedNewer` on the `18.x` revision. Baseline `17.2.9`,
  `AllowUnverified`, the frozen `oh-my-pi-rpc-17.2.9` decoder corpus, and
  every historical specimen stay, `pi.package` is untouched, and no new
  public operation, shared type, or shared behavior revision is required.
  Research 327, g05.079.
- extend the Kimi Code local-server ceiling from maintained
  `0.35.0..=0.38.0` to maintained `0.35.0..=0.39.1` with the
  `kimi.local-server.rest-ws-v2-heartbeat-ping` behavior revision and
  baseline `0.28.1`, and change the newer-version posture from
  `AllowUnverified` to `QualifiedOnly` so every point above `0.39.1` fails
  closed. Contract 029 gives the claim its own revision, so the posture
  change revises the claim id from `kimi.local-server.executable-window-2`
  to `kimi.local-server.executable-window-5` (mirroring the ACP A2 revision
  and skipping the frozen `window-3`/`window-4` reservations). Research 326
  froze official npm and GitHub `0.38.0..=0.43.0` and a mutation-sensitive
  thirteen-file
  local-server blob ledger before any claim changed: `0.39.0` and `0.39.1`
  preserve the Bash workspace assertion (`RuntimeWorkspaceView.resolve`
  still maps then calls `assertAllowed`, and `bashTool` still computes
  `effectiveCwd` through `view.resolve`), while `0.40.0` removes it and the
  uncontained pure-mapping `resolve` persists byte-identical through
  `0.43.0` with no restored containment. The two newly classified hops add
  none: the `0.41.0→0.42.0` wire deltas (model-catalog import-source move,
  `watch_fs` removal, delete-response reshape, terminal compat-schema
  removal, Remote Control de-experimentalization) are all unmapped or inert
  on the selected route, and `0.42.0→0.43.0` is one added field in the
  unmapped Remote Control QR output. The published `0.40.0..=0.43.0` gap is
  posture-rejected; no new exclusion is added, and no new behavior revision,
  public operation, or shared type is required. `kimi-code.acp` and
  `kimi-code.headless` are untouched. Research 326, g05.078.
- raise the Kimi Code installed headless ceiling from maintained
  `0.33.0..=0.39.1` to maintained `0.33.0..=0.43.0` on
  `kimi.headless.executable-window-2` with the `kimi.headless.stream-json.v2`
  behavior revision, baseline `0.33.0`, and `AllowUnverified` unchanged.
  Research 325 froze official npm and GitHub `0.39.1`, `0.40.0`, `0.40.1`,
  `0.41.0`, `0.42.0`, and `0.43.0` and one deterministic tagged-source
  inventory per point before any claim changed: the `dispatchNativeEvent`
  switch is byte-identical across all six points, `prompt-render.ts` and
  `options.ts` are byte-identical git blobs, and the JSONL roles, meta types,
  `system.version` preamble, `session.resume_hint`, retry record, tool record,
  terminal shape, retention, cancellation, and cleanup do not move. Only
  internal dependency-injection, telemetry, shutdown-quiescence,
  prompt-submission, and cancellation mechanics change, plus the `0.42.0`
  deletion of the v1 legacy body and the `KIMI_CODE_LEGACY_FLAG` gate. The
  `0.41.0` auto-permission-mode dangerous-command guard drop and the `0.42.0`
  trust-gated MCP stderr warning stay unmapped. `kimi-code.acp` keeps its
  `QualifiedOnly` `0.38.0` cap: Research 325 proved `acpTerminalRunner.ts` and
  the bundled `AcpProcessService` byte-identical at every point through
  `0.43.0`, so the A2 `terminal: false` local host-process spawn is unchanged,
  the exact `0.39.0`/`0.39.1` exclusions do not grow, and
  `0.40.0..=0.43.0` is the posture-rejected published gap. Unpublished
  `0.43.1` stays the visible `UnverifiedNewer` point, and the separate
  `kimi-code.local-server` family did not move. Research 325, g05.077.
- raise the qualified Gemini CLI ACP and headless ceilings from maintained
  `0.51.0..=0.56.0` to maintained `0.51.0..=0.59.0` on the separate
  `gemini-cli.acp-agent` and `gemini-cli.headless-stream-json` axes with the
  `gemini-cli.acp.v0.51.0` and `gemini-cli.headless.stream-json.v1` behavior
  revisions, baseline `0.51.0`, and `AllowUnverified` unchanged. Research 324
  froze official npm and GitHub `0.56.0`, `0.57.0`, `0.58.0`, and `0.59.0`
  and one deterministic tagged-source inventory per point: no changed path
  lies under `packages/cli/src/acp/**`, every selected ACP source is
  byte-identical with the `@agentclientprotocol/sdk@0.16.1` pin, and every
  selected stream-json event, terminal shape, native exit code, option, and
  retention source is unchanged. Only `geminiChat.ts` provider-request retry,
  empty-part, and abort-rollback internals and the `resolveWorktreeBaseSha`
  git helper move. Workspace-trust fail-closing, the policy safety-checker
  declaration, macOS Seatbelt sandboxing, and the MCP OAuth SSRF repair stay
  unmapped; unpublished `0.59.1` remains visible `UnverifiedNewer`. Research
  324, g05.076.
- split the Antigravity claims under official GitHub
  `google-antigravity/antigravity-cli` `1.2.2`: the catalogue claim advances
  from maintained `1.1.9..=1.1.17` to maintained `1.1.9..=1.2.2` on the
  `antigravity-cli.release` axis with the
  `antigravity.catalogue.cli-1.1.8-artifact-1.1.9-v1` behavior revision,
  baseline `1.1.9`, and `AllowUnverified` unchanged, because Research 323
  classified every published hop `1.1.27..=1.2.2` from the official release
  notes under Tom's 2026-09-15 authority ruling and found no selected-path
  change to `agy models`; the headless claim keeps maintained
  `1.1.9..=1.1.17` because the Research 283 `1.1.22` provider-managed HTTP
  502 retry stands and `1.1.28` plus `1.2.1` broaden provider-managed retry
  with no published finite bound or disable control, so `1.1.18..=1.2.2`
  stay the named unqualified gap with `1.1.28`'s partial-output
  `--print-timeout` expiry and `1.2.0`'s content-filter stop reason inside
  it. Official identity for both platform assets and the reproduced
  `1.1.26` boundary are frozen in
  `crates/swallowtail-adapter-antigravity/tests/fixtures/antigravity-cli-1.2.2/`;
  collected pre-ruling hashes are retained, exhaustive binary scanning
  stopped at the ruling, downloaded binaries were never executed, and no
  provider, prompt, login, credential, installation, or host-mutation
  operation occurred. Research 323, g05.075.
- Research 322 records the original Deep Agents ACP exact-point qualification
  from `0.1.25` to official npm `0.1.30`. It froze all five published stable
  successors and
  the exact-pinned `deepagents` runtime dependency chain `1.12.4..=1.13.4`
  as registry-verified tarballs (both baselines reproduce earlier
  research), keeps the ACP registry's discovery-only `0.1.7` entry and the
  CLI constructor-default `agentInfo.version` `0.0.1` outside the claim,
  and found the selected no-extra-argv stdio wire byte-stable across the
  whole window: initialize shape, `session/new` cwd authority, the `prompt`
  field, stop reasons, cancel, permission options with the unchanged
  catch-returns-allow fallback, slash-command interception, and joined
  cleanup. The sole CLI body change (`0.1.27..0.1.28`) rewrites
  `ACPFilesystemBackend.read` pagination and is unreachable on the selected
  route because the CLI passes an explicit `FilesystemBackend` config
  backend before any client-capability branch and the selected initialize
  advertises host `fs` false. The selected `deepagents` deltas are additive
  and decoder-invisible: a builtin `delete` tool through unchanged generic
  tool/permission paths with kind `other` (the child's already-unbounded
  local-file authority now also covers recursive deletion, still outside
  the Swallowtail bounded-write disposition), `write_file` `content`
  becoming required, and `read_file` pagination footer text inside opaque
  tool-result content; the subagent fork/isolated machinery stays
  unselected. At that point, it kept the
  `deepagents.acp.package-window-1` claim, `deepagents.acp.stdio-v1` behavior
  revision, empty selected argv, exact one-point `QualifiedOnly` posture, and
  no unverified-newer execution.
  No provider operation, host mutation, or downloaded-artifact execution
  occurred.
- advance the Mistral Vibe headless exact point from `2.24.2` to official
  GitHub/PyPI `2.25.4`: Research 321 freezes all eight published stable
  successors as exact source tarballs and registry-matched sdist/wheel
  pairs (baseline reproducing Research 150), keeps GitHub-only `2.24.4` a
  named PyPI packaging gap, and finds the selected surface byte-stable
  across every hop: `vibe/cli/programmatic.py` streaming print wire,
  `vibe/core/middleware.py` turn-limit middleware, upstream
  `tests/cli/test_programmatic.py`, public-history union and generation
  status, `LIMIT`-only stop reason, `SessionOptions` shape, the builtin
  `plan` profile, headless callback denial, trust and workdir authority,
  missing-API-key failure, and the console script. The selected argv adds
  adapter-private `--legacy-harness`: upstream `2.25.1` resolves the
  session harness from flags, the ambient GrowthBook rollout cache, and
  native-module availability (the internal Unified Harness module is
  bundled in GitHub release zips from `2.25.1` and absent from every PyPI
  distribution), and the flag has first upstream precedence so the legacy
  Python harness the corpus covers runs deterministically on both
  channels. The Unified Harness backend and `--smart-approve` stay
  unmapped, and Research 199's caller-decreasing `--max-turns` `1..=8`
  binding plus Research 252's Plan-only profile boundary carry over
  unchanged. Keep the `mistral-vibe.headless.release-window-1` claim,
  `mistral-vibe.headless.stdio-streaming-v1` behavior revision, exact
  one-point `QualifiedOnly` posture, and no unverified-newer execution. No
  provider operation, host mutation, or downloaded-artifact execution
  occurred.
- advance the Kiro ACP exact point from `2.18.1` to official stable-manifest
  `2.21.4`: Research 320 freezes all eleven published stable successors as
  exact official archives with byte-identical `install.sh`/`README`/`q`/
  `qchat`, per-hop BUILD-INFO and executable digests, read-only-mounted DMG
  identity, and a byte-stable selected ACP surface: initialize capability
  shape, `session/new` cwd authority, the `prompt` field (the official docs
  `content` example stays stale at `2.21.4`), cancel, session-update kinds,
  permission kinds with `allow_always` unselected, stop reasons, and joined
  cleanup. Keep the `kiro.acp.release-window-1` claim,
  `kiro.acp.stdio-v1` behavior revision, exact one-point `QualifiedOnly`
  posture, and no unverified-newer execution. The `_kiro.dev/*` extension
  set (from `2.19.2`) and the advertised `session/load` (from `2.20.2`)
  stay unmapped additions, and the chat-only `--v2` harness flag at
  `2.21.4` never enters the selected argv. Research 251 and 254 keep their
  empty deliver-now sets with their package/source gates now closed by
  per-hop binary evidence. No provider operation, host mutation, or
  downloaded-artifact execution occurred.
- advance the Command Code exact point from `1.15.1` to official npm
  `1.54.0`: Research 317 freezes all 67 published stable successors with a
  complete package-tree inventory, no removals, eight additive bundled
  references, a byte-identical `dist/index.mjs`, and all selected invocation,
  AgentEvent, result, usage, failure, stdin, and local lifecycle inputs
  classified without executing downloaded artifacts. Keep the
  `command-code.headless-window-1` claim, `command-code.agent-event-ndjson-v1`
  behavior revision, exact one-point `QualifiedOnly` posture, private exact
  `--resume` boundary, and no public catalogue/export/Provider API or write
  authority. Research 116 and 118 remain bound to `1.15.1`: authenticated
  completion/tool/usage/credit and two-turn private continuation do not migrate
  and require a separately authorized live `1.54.0` requalification. No
  provider operation, host mutation, or downloaded-artifact execution occurred.
- advance the Grok Build catalogue exact point from `1.0.25` to official and
  installed `1.0.30`: Research 316 reproduces the Research 314 platform
  tarball, brotli, and decompressed executable digests for `1.0.25` and every
  later published stable through `1.0.30` without executing a downloaded
  artifact, and proves the exact root flag `--no-auto-update`, the `models`
  subcommand grammar with no `PROMPT` argument, the authentication preamble,
  the shipped `*`/`-` bullet format literals with byte-identical counts, the
  `xai-grok-pager/src/models.rs` module path, and the embedded
  `default_models.json` document identical at every hop. Re-identify the exact
  one-point claim as `grok-build.catalogue.executable-1-0-30`, keep the
  `QualifiedOnly` posture and the `grok-build.catalogue.models-text-v1`
  behavior revision, and reject every older and newer point. One prompt-free
  authenticated `--no-auto-update models` observation of the installed exact
  `1.0.30` executable returned the ordered `grok-4.6` default then `grok-4.5`
  with zero stderr, no prompt, no model session, no inference, no tool
  dispatch, and joined cleanup; the redacted capsule is frozen. The Grok ACP
  window and the `1.0.4`/`1.0.5` registered-tool courier stay independent.
- rebind the Claude Agent SDK exact one-point package/native tuple to official
  npm `@anthropic-ai/claude-agent-sdk` `0.3.270` carrying native `2.1.270`:
  Research 315 freezes all nine published hops `0.3.260..=0.3.270` after the
  `0.3.259` ceiling (gaps `0.3.262`, `0.3.264`) with wrapper/native coupling,
  tarball digests, native commits, platform payloads, and a complete 15-file
  tree inventory; 42 declaration surfaces are classified unmapped with the
  mapped query/session/permission/model/tool-admission subset, the
  sidecar/native lifecycle, and the credential non-custody posture unchanged.
  Keep the behavior revision, wire, Node `22.23.2`, sidecar source-tag axes,
  claim ids, and `QualifiedOnly` posture with no unverified-newer. Research
  301 live registered-tool acceptance stays bound to `0.3.259`/`2.1.259` and
  does not transfer: the compiled tuple projects `registered_tools` and
  `consumer_tool_exchange` unqualified (`live_tuple_not_compiled`) until a
  separately authorized live requalification runs on the new tuple. No
  provider operation, downloaded-artifact execution, or host mutation
  occurred.
- raise the Grok Build ACP executable window through official npm
  `@xai-official/grok` `1.0.30`: Research 314 freezes all 25 published
  stables `1.0.6..=1.0.30` after the `1.0.5` ceiling with verified
  wrapper/platform integrity, tarball and decompressed executable digests,
  and a complete shipped-file inventory; the mapped ACP method, callback,
  key, permission, auth, and model literal presence map is byte-identical at
  every hop, the embedded model document changes once only by dropping the
  unread `show_model_fingerprint` key, and the 62 mapped-core ACP modules
  persist while added modules and internal renames stay unmapped. Extend the
  maintained window `1.0.4..=1.0.30` on
  `grok-build.acp-v1.cached-token-model-4-6-v3`, keep the baseline, claim
  identity, deprecated `0.2.114..=0.2.117` segments, `0.2.118..=0.2.121` and
  `1.0.0..=1.0.3` gaps, `grok-4.6` binding, and `AllowUnverified`, and leave
  published alpha `1.0.31` and the next unpublished stable `1.0.32` visible
  unverified. The exact `1.0.25` `QualifiedOnly` catalogue claim and the
  registered-tool courier on the accepted live versions `1.0.4` and `1.0.5`
  stay independently bounded and do not move. No provider operation,
  downloaded-artifact execution, or host mutation occurred.
- raise the Ollama attached-runtime qualified ceiling through official
  `0.33.2`: Research 313 freezes all five published hops after `0.32.15`
  with tag/commit/tree and selected-file hashes and classifies the eight
  selected structs as byte-identical through `0.34.0` with routes identical
  through `0.33.2`. Qualify `0.33.0`, `0.33.1`, and `0.33.2` with no
  inferred gap, keep the baseline, claim identity, behavior revision,
  historical exclusions, decoder specimen, and `AllowUnverified`, and leave
  `0.33.3` and `0.34.0` visibly unverified: the strict native decoder
  fail-closes on the additive `0.33.3` `prompt_eval_cached_count` metrics
  key, with a decoder-tolerance follow-up named. No provider operation or
  host mutation occurred.
- raise the Cursor Agent catalogue, ACP, and headless qualified ceiling
  through official `2026.09.10-fd3934a`: Research 312 freezes all three
  published hops after `2026.08.11-e8db854` with a complete tree inventory
  and classifies the selected CLI definitions, ACP initialize construction,
  and stream-json event keys as text-identical modulo minifier renames. Add
  exact milestones `2026.08.31-4057e58`, `2026.09.02-c22c1a3`, and
  `2026.09.10-fd3934a` with no inferred gap, keep the three distinct route
  claims, historical milestones, exact feature-specific sets, and
  `AllowUnverified`, and leave worker/controller flags, SEA/native
  packaging, ACP load/replay, and continuation recovery unmapped or blocked.
  No provider operation or host mutation occurred.
- raise the Codex exec and app-server qualified ceiling through official npm
  `@openai/codex` `0.154.0`: Research 311 freezes all six published stable
  hops after `0.152.1` with complete wrapper/platform/source-tree
  inventories and classifies the selected exec JSONL, app-server RPC/schema,
  catalogue, session, lifecycle, and process surfaces as a compatible
  extension. Extend the maintained `codex.cli` window through `0.154.0`, pin
  newly interior unpublished `0.152.2` incompatible alongside `0.149.2`,
  `0.150.2`, and `0.151.1`, keep feature-specific exact pins on the
  `0.147.0..=0.149.1` probed points, and preserve historical windows and
  `AllowUnverified`. The default-off `exec --worktree` opt-in, plugin
  reconcile, user verification, and other adjacent deltas stay unmapped. No
  provider operation or host mutation occurred.
- raise the Qwen Code headless qualified ceiling through official npm
  `@qwen-code/qwen-code` `0.23.3`: Research 310 freezes every published
  `0.23.x` hop and classifies the selected stream, controls, help, session,
  and Plan surfaces as a compatible extension. Extend the maintained
  `0.22.0..=0.23.3` segment, keep the exact Plan set bounded at `0.22.3`, and keep exact `0.21.15`
  reasoning and budgets, preserve historical gaps and `AllowUnverified`, and
  leave Web Shell, daemon, ACP, Model Studio, and other adjacent deltas
  unmapped. No provider operation or host mutation occurred.
- raise the Claude Agent ACP qualified ceiling from `0.73.0` to official npm
  `@agentclientprotocol/claude-agent-acp` `0.76.0`. Compatible extension of
  `claude-agent.acp.initialize-meta-extensions-v7`: the selected mapped ACP
  routes stay, and the mode module, config-id module, elicitation, tools,
  settings, utils, and complete `dist/permissions/**` tree are byte-identical
  across every hop, so mode ids/categories, `plan`/`acceptEdits`, permission
  option kinds, and the effort config id are unchanged. The ACP SDK pin stays
  `1.4.0` and the Agent SDK pin stays `0.3.257`. `0.74.0` adds the
  `--hide-claude-auth` `argv` guard; `0.75.0` adds the `authStatus` push
  extension, context compaction as an ordinary `tool_call` lifecycle with an
  extra `_meta.contextCompaction` key, and usage Markdown; `0.75.1` reads the
  resumed model from the local transcript and tightens AIR fork metadata;
  `0.76.0` adds capability-gated recommended config values, clear-context
  coordination, and a `vitest` dev-dependency bump. Every one of those stays
  unmapped with a reason. Published hops `0.74.0`, `0.75.0`, `0.75.1`, and
  `0.76.0` are qualified; unpublished `0.58.0`, `0.73.1`, `0.74.1`, `0.75.2`,
  and `0.76.1` stay incompatible; synthetic unpublished `0.77.0` remains
  visible `UnverifiedNewer`. Host `0.63.0` stays observation-only. Claude Code,
  the Claude Agent SDK sidecar, and the watcher stay untouched. Research 309,
  g05.059.
- raise both qualified Claude Code ceilings from `2.1.257` to official npm
  `@anthropic-ai/claude-code` `2.1.270`: headless `2.1.220..=2.1.270` and
  response-only `2.1.227..=2.1.270`. Compatible extension of
  `claude-code.headless.stream-json.v1` and
  `claude-code.response-only.stream-json.v1`. All eleven published hops after
  the ceiling were retrieved and classified on both platform builds; every
  selected flag keeps an identical normalized option-definition shape, the
  format, effort, and permission enumerations are unchanged, and the
  normalized `init`, `stream_event`, `hook_started`, `result`, and
  `thinking_tokens` constructions hold. Wrapper files except `package.json`
  and `sdk-tools.d.ts` are byte-identical across all twelve compared
  versions, and every `sdk-tools.d.ts` delta is SDK tool declaration content
  the routes do not consume. Host `2.1.258` help equals the frozen `2.1.257`
  digest. Unpublished `2.1.244`, `2.1.249`, `2.1.253` through `2.1.256`,
  `2.1.262`, and `2.1.264` stay incompatible; unpublished `2.1.271` remains
  visible `UnverifiedNewer`. Baselines, claim ids, `AllowUnverified`, watcher
  exact `2.1.251`, and every feature-specific exact-version set stay.
  Research 307, g05.058.
- let ordinary test entrypoints resolve the registered-tool courier without a
  validation run-owned target. The helper keeps the runner contract for its
  `CARGO_TARGET_DIR` and otherwise builds into one marked task-owned target
  under the system temp root that the last courier handle removes; the
  resolved courier is a handle so that target outlives the test using it.
  `validate:sdk-registered-lifetime` runs under the shared run-owned target.
  No timeout, runtime behavior, public API or authority changed; this port
  restores the `v0.5.4` correction that plain `cargo test`, the MSRV floor
  test lane, and hosted CI need.

## [0.5.1] - 2026-09-13

### Added
- add the Grok Build pre-session model catalogue as a separately prepared
  `ModelCatalog` operation on exact installed `1.0.25` only. One bounded
  authenticated non-inference `--no-auto-update models` process with stdin
  closed unwritten reports ordered exact model ids and the source default under
  `HarnessConfigurationPosture::Ambient`. The operation may refresh
  authentication or bounded catalogue metadata, but it sends no prompt, opens
  no model session, dispatches no tool, invokes no inference, updates nothing,
  retries nothing, and retains no provider state beyond the bounded operation;
  no provider-suppression file or enterprise-precedence gate is required.
  The shipped exact-`1.0.25` output carries an authentication preamble and
  `*`/`-` bullet rows, which the parser requires. Display name, description,
  input token limit, and reasoning modes project only from the frozen
  exact-`1.0.25` default-model document by exact id equality, unknown ids pass
  through, malformed, duplicate, empty, over-limit, and ambiguous-default
  catalogues fail closed with joined cleanup, and `list_models_recorded`
  returns only redacted stdout/stderr byte counts and digests captured before
  parsing. The new `QualifiedOnly` claim
  `grok-build.catalogue.executable-1-0-25`
  (`grok-build.catalogue.models-text-v1`) admits no older or newer point, and
  the ACP execution claim, `grok_build_model_for_version`, and released
  `v0.5.0` are unchanged. The disproved suppression attempts are recorded as
  evidence. Research 306, g05.053.

### Changed
- raise the qualified OpenCode HTTP ceiling from `1.18.29` to official npm
  `opencode-ai` `1.18.30` on the `opencode.server` axis. Compatible extension
  of `opencode.http-sse.surface-19`: selected HTTP/SSE route files and OpenAPI
  stay byte-identical, and the published GitHub tags diverge, so the hop is
  proven from complete source-tree inventories rather than a commit range.
  Unmapped Bedrock model-id resolution, unmapped GitLab reasoning-option
  shaping, and the unmapped GPT-6 Astra system prompt are the only shipped
  server source changes; provider SDK bumps and the explicit-service-tier
  patch stay provider-facing. Baseline `1.14.48`, claim id, historical gaps,
  and `AllowUnverified` stay; unpublished `1.18.31` remains visible
  `UnverifiedNewer`. Research 304, g05.051.

## [0.5.0] - 2026-09-10

### Added
- raise the Pi RPC qualified ceiling from `0.84.4` to official npm
  `@earendil-works/pi-coding-agent` `0.85.1`. Compatible extension of
  `pi.rpc.strict-lf-v0.84.0-message-update-delta`: selected mapped commands
  and argv stay; published `0.85.0` is also qualified. `0.85.0` experimental
  server/client packaging, `PI_SERVER_*` help, persistent Claude thinking
  effort, in-memory session restore, and GPT-6 Astra stay unmapped. Abort
  still waits for idle; compaction cancel is a bugfix of already-mapped
  abort covering unmapped `compact`. Unpublished `0.83.1` and `0.84.5` stay
  incompatible; unpublished `0.85.2` remains visible `UnverifiedNewer`.
  `pi.sdk-sidecar` stays exact `0.84.2`. Research 302, g05.044.
- add the Claude SDK registered-only session profile:
  `ClaudeAgentSdkRegisteredOnlyBinding` binds one non-empty qualified
  registered-tool selection, zero admitted native SDK tools, and explicit
  `Read` or `ReadWrite` working-resource access in one structural constructor;
  preparation `with_registered_only` / `with_registered_only_binding` and
  driver `with_registered_only` propagate it. Open `tools[]` carries only the
  selected carrier spellings with `allowedTools` unset, and `Read`, `Glob`,
  `Grep`, `Edit`, `Write`, `MultiEdit`, and `Bash` are structurally
  disallowed. Ordinary native constructors and additive
  `with_registered_tools` stay byte-compatible; empty native admission
  without the binding keeps the typed early failure, and an extracted
  registered-only profile without its binding fails
  `profile.registered_only_unbound` at prepare before any lease, process, or
  provider contact. Provider-free fixtures only. g05.046.

### Changed
- corrected the `claude-agent.sdk` native-mediation guarantee: on the frozen
  qualified tuple one in-workspace native `Read` under `default` mode
  completed without a `canUseTool` callback, so the documentation no longer
  claims every admitted native tool is offered through the permission
  exchange. `permission_exchange=Yes` stays scoped to the callbacks the SDK
  emits, registered MCP keeps the Contract 063 before-dispatch bridge, and
  matrix values are unchanged. Research 303 binds Desktop g02.049's three
  merged capsules provider-free. g05.045.

## [0.4.4] - 2026-09-09

### Added
- add an additive Claude Agent SDK prepared-route open surface,
  `ClaudeAgentSdkPreparedSession::open_route_session_with_receipt`, that
  returns the unchanged stable open failure plus one structured failed-open
  receipt: the underlying route code, the observation-derived open stage, the
  exact bounded sidecar subcode when the sidecar rejected the open command,
  whether provider readiness was reached, and the observed cleanup
  disposition — resource and credential release, the owned-tree survivor
  posture, and, for registered opens, the bridge lease close (admission
  frozen, joined calls, listener and registry release). Provider-free
  fixtures cover construction, initialization, account, and MCP-status
  rejections, readiness validation, deadline, joined cleanup, and unconfirmed
  cleanup, and reproduce the exact Card 132 registered-open request against
  the frozen fake `0.3.259` sidecar; the deterministic route identifies no
  producer defect, so the live rejection cause stays unresolved with the
  narrowed boundary recorded, both Contract 061 registered-tool cells remain
  unqualified, and no live retry was run. Research 296. g05.035 card 144.
- let `claude-code.response-only` bind one optional host-approved `Read`
  working resource as the native child's project location through
  `ClaudeCodeResponseProfileInput::with_working_resource`; the bound resource
  reaches the child process request and the host applies it as the child
  working directory, absence keeps today's inherited-directory behaviour, a
  scratch-directory fixture freezes the child-side view — the child runs in
  the leased directory, tools stay suppressed from its own argv, and
  cwd-relative resolution anchors there — while the native CLI's recorded
  cwd-relative ambient behaviour (project settings, upward `CLAUDE.md`
  discovery, git context) is recorded in the guide as ambient provider
  evidence, and no isolation or boundary claim is added; the route remains
  `AmbientHost`. g05.029 card 108.
- bind one Contract 063 `RegisteredToolPreparation` into `grok-build.acp` open
  through `GrokRegisteredToolBinding::qualify` plus
  `GrokPreparedSession::open_registered_session` and
  `GrokAcpDriver::with_registered_tools`. The Swallowtail-owned mediated-stdio
  courier is declared as one reserved entry in the ACP `session/new`
  `mcpServers` list, with the host-resolved courier path, the fixed wire tag
  and its one-shot rendezvous, and the allowlisted environment as ACP's
  `{name, value}` list; Grok spawns that child and Swallowtail never holds its
  `ProcessHandle`. The lease is bound to one exact ACP turn attempt named by
  `with_turn`, which is Contract 063's one active provider turn per server
  lease: while that lease is live no other turn may start. Cancellation settles
  the lease rather than only observing it, so an outstanding call is cancelled
  instead of being left free to dispatch, and turn terminal, cancellation, or
  deadline settles with the exact cause before the consumer sees the terminal
  outcome — including the transport-failure path, where the protocol pump is
  the terminal publisher. A lease the host could not join fails its own turn,
  is never masked by a normal completion, and refuses every later turn while it
  stays retained, and a turn whose start fails before any task exists settles
  before it reports the failed attempt. Settlement is serialized: one caller
  closes and every concurrent caller awaits that same completion, so a
  cancellation still joining can never be read as a clean result by the turn
  or by session close. Opening is bounded by the lesser of the caller's
  `with_open_deadline` and Contract 063's ten-second opening ceiling, across
  every step of the minted-open lifecycle including credential acquisition,
  resource resolution, process startup, and the courier ready barrier, which
  runs on a scoped task under that same bound and is joined on every path.
  Each step is raced individually so a step that owns partial resources still
  runs its own cleanup, and the success boundary is checked against the ceiling
  too, so opening can never succeed past it. A cleanup that fails while the
  barrier is being abandoned keeps its truth through abandonment, so the
  working resource and credential stay held there as well. Every failure after the lease is minted
  closes it explicitly and reports its cleanup truth: a failed registered close
  is never a clean session close, and both the session-close and the
  open-abort paths retain the working resource and credential rather than
  returning them for reuse beside work that may still execute. Omission is byte-identical: an open without a
  binding still sends `mcpServers: []`. Contract 061 stays
  `Unqualified / real_route_gate_pending` with the reason "callable seam
  present; live gate pending", and no feature-matrix cell moves. Provider-free
  fixtures only, over the real courier, kernel, lease, and dispatcher: courier
  declaration, namespaced `tools/list` identity and schema, one mediated
  round-trip inside a mounted ACP turn, revoked-before-dispatch, unknown tool
  name, cancellation of an in-flight call, settlement completed before terminal
  on both the prompt and the transport-failure paths, post-terminal and
  post-cancel refusal, refusal after a failed turn start, one shared cleanup
  truth across concurrent settlement, retained leases when cleanup fails at the
  ready barrier, the
  ten-second ceiling capping a generous caller budget and bounding the ready
  barrier, unbound-turn and retained-lease refusal, an unanswered
  open that reaches `session/new` and expires on its deadline, retained
  resource and credential on unjoined cleanup at both session close and open
  abort, close, and fail-closed transport, kind, identity, host, turn,
  deadline, and unspawnable-command paths. No live Grok, credential, provider call, or
  support claim. g05.035 card 118.
- ship the executable `admitted_claude_agent_sdk` worked example for
  `claude-agent.sdk`: admit the addable route with the three opaque
  host-owned references (interpreted-script launch recipe, sidecar
  environment, delegated subscription credential), lift the
  `AdmittedInstanceRecord` with `ClaudeAgentSdkSessionPreparation::from_admitted`,
  build the mediated-stdio registered-tool preparation over the
  private-loopback carrier with the courier proxy recipe, bind it through
  `with_registered_tools`, prepare, open, run one admitted turn, and close
  with the cleanup outcome. The guide's Explicit Inputs and Normal Path
  sections and the card 132 Desktop packet now point at it; nothing runs a
  live route. g05.035 card 142.
- bind one Contract 063 `RegisteredToolPreparation` into `claude-agent.sdk`
  open through `ClaudeAgentSdkSessionPreparation::with_registered_tools`
  (host-resolved courier path and Card 084 env) and
  `ClaudeAgentSdkSessionProfile::qualify`. The provider spawns the declared
  courier; Swallowtail never holds that `ProcessHandle`. Ready is the
  kernel-observed authenticated connect. Contract 061 stays
  `Unqualified / real_route_gate_pending` with the reason "callable seam
  present; live gate pending". Provider-free fake-SDK proofs cover
  declaration, one mediated round-trip, deny, cancel, close, omission,
  second-read, ready-after-connect, and unspawnable command. g05.035 card 125.
- bind one resolved Contract 063 selected-skill bundle to a fresh Claude Agent
  SDK session through the additive `ClaudeAgentSdkSessionProfile` binding,
  preparation, and driver surfaces. The bundle crosses as one labelled
  `selectedSkillBundle` input through the pinned sidecar's explicit plain-string
  `systemPrompt` surface, while fixed instructions, per-turn
  user text, workspace writes, ambient skills, and raw reference paths stay
  separate. Digest, bounds, reference, and text-encoding failures fail closed
  before SDK construction; resume and listing refuse redeclaration. The
  Contract 061 selected-skill row is available only for this prepared route;
  registered-tool mediation stays `Unqualified / real_route_gate_pending` and
  Card 084 consumer MCP remains separate. Provider-free fixtures only; no
  live provider pass is claimed. g05.035 card 126.
- bind a resolved selected-skill bundle to a prepared Codex app-server session
  through the additive `CodexSessionProfileInput::with_selected_skill_bundle`.
  The bundle crosses as one distinct labelled `selectedSkillBundle` input on
  the `thread/start` parameter surface that already carries the labelled
  `developerInstructions` input — never merged into instructions or user text,
  never a working-resource write. Digest, bounds, reference, and text-encoding
  failures stay typed before provider work; resumed or loaded threads refuse
  bundle redeclaration; provider-direct MCP remains withheld. The Contract 061
  `registered-tool.selected-skill-bundle` row becomes available for this route
  only. Provider-free fixtures only; no live provider pass is claimed. g05.035
  card 127.

### Added
- add the provider-neutral Contract 063 registered-tool and operation-bridge
  vocabulary with bounded selected skill/reference transport and provider-free
  lifecycle checks. Claude's route-local mediated stdio proxy and Codex's
  dynamic native-tool binding remain exact, while Grok consumer-MCP support is
  unqualified; these surfaces do not constitute a live provider pass. g05.035
  cards 114-118.
- add bounded first-turn model-qualification evidence to the opt-in debug
  observer for `supported_model_rejected`: requested/effective ids, catalogue
  size and digest, membership, phase/source, and declared/loaded identity
  labels. Failure predicates, codes, messages, order, and response shape stay
  unchanged; provider-free fixtures cover alias-only, canonical-only, both-id,
  and neither-id catalogues. g05.029 card 119.
- verify the loaded `@anthropic-ai/claude-agent-sdk` package manifest at open
  before `sdk.query` is constructed. Open evidence carries the loaded package
  version; mismatches fail typed `sdk_version_mismatch` with bounded declared
  and loaded identity evidence, while missing or unreadable identity fails
  typed `sdk_identity_unverifiable`. Provider-free matching, mismatching, and
  missing-manifest fixtures cover the gate. g05.029 card 120.
- make sessions terminal after any first-turn rejection. A retry fails typed
  `session_rejected_terminal` with the bounded original sidecar code, without
  replaying SDK input or provider work; explicit close remains available, and
  genuine first-message shape failures retain `init_missing`. Provider-free
  rejection-then-retry and rejection-then-close fixtures cover cleanup and
  no-replay evidence. g05.029 card 121.
- bound loaded SDK package identity lookup to the imported module's own package
  boundary, so unrelated ancestor manifests remain
  `sdk_identity_unverifiable` before SDK construction. Align sidecar model
  evidence with Rust's C0/C1 control-character predicate while preserving the
  existing byte, catalogue, key, digest, code, and observer bounds. Provider-
  free nested-package and shared boundary/control fixtures cover both paths.
  g05.029 card 124.
- add consumer-declared stdio MCP servers on `claude-agent.sdk` open as
  additive prepared input beside the Copy session profile. `strictMcpConfig`
  stays true, server env is an explicit child-allowlist object, every
  `mcp__` tool call goes through `canUseTool`, and required connect failure
  fails open typed. SSE/HTTP, in-process SDK servers, and managed MCP stay
  out. Provider-free fake-SDK proofs cover connect, mediation, deny-never-
  reaches-server, undeclared-before-construct, and required-server failure.
  g05.029 card 084.

### Added
- add opt-in provider-owned Claude Agent SDK session persistence with
  replay-free `resume` and `resumeSessionAt` attachment. Resume rebinds the
  host-leased cwd, first-party account, and exact `SessionResumeBinding`, while
  a separate bounded `listSessions` projection returns only provider session
  ids, leased cwd, timestamps, and titles; persistence remains disabled by
  default and provider-free proofs cover attach, mismatch, unknown-session,
  boundary, listing, and persistence-off paths. g05.029 card 083.

### Added
- add provider-sourced install guidance to absent discovery outcomes for Claude
  Code, Codex CLI, and Grok Build. Guidance carries only the harness name,
  vendor command, source URL, and freeze date; present outcomes carry none and
  discovery never executes the command. g05.029 card 088.

### Changed
- qualified `claude-agent.sdk` registered tools on the exact accepted Card 318
  live tuple (Research 301): the Contract 061 registered capability projects
  `Qualified` with `ExactOneShot` one-shot permission (one Allow dispatched
  `desktop/reconcile` exactly once with unchanged `{}` and correlated its fixed
  `{"ok":true}` result; Deny, cancellation, and stale/foreign controls
  dispatched zero times as pass evidence), `NoProgress`, and `NotCarried`
  selected-skill delivery, and the mediation-kind row moved from
  `real_route_gate_pending` to route-validation support. The route pins SDK
  `0.3.259`, native `2.1.259`, Node `22.23.2`, and the `0.4.4` sidecar tag
  exactly, so the compiled platform is the one variable axis: only the Darwin
  arm64 target the capsules ran on projects the qualified truth, and every
  other target publishes the unqualified truth with `platform_not_admitted`.
  The capsule's cleanup stays the accepted Contract 019 route-qualified
  degraded macOS posture, never renamed `Clean`. Route tests freeze the
  source, task, capsule, Desktop PR, review, merge, closeout, courier,
  attempt, dispatch, and correlation identities, and the frozen transcript
  gains the exact live Allow shape. The retired
  `CLAUDE_AGENT_SDK_REAL_ROUTE_GATE_PENDING_CODE` stays on the immutable 0.4.3
  surface but is published by no row; the unreleased 0.4.4 API surface adds
  `CLAUDE_AGENT_SDK_REGISTERED_TOOL_ROUTE` and
  `CLAUDE_AGENT_SDK_REGISTERED_TOOL_PLATFORM_NOT_ADMITTED_CODE`. Registered
  tool omission stays byte-identical. g05 batch card 153.
- retained the Claude Agent SDK's structured provider-failure facts end to end
  instead of collapsing them to generic `provider_failed`: the sidecar now
  projects the validated numeric `api_error_status`, the bounded
  `terminal_reason`, and the latest active-turn `rateLimitStatus` through the
  strict wire into the failed terminal diagnostic, rejecting malformed present
  values and resetting rate state at each turn boundary so idle or prior-turn
  notices never contaminate the next result. Only the documented `402`
  classifies billing-specific (`provider_billing_unavailable`,
  `EntitlementUnavailable`, configuration change required); `400` and `429`
  keep distinct explicitly mixed route codes without ever becoming
  `QuotaExhausted`, and absent or unlisted statuses stay generic. No status or
  rate notice authorizes retry, fallback, replay, or account mutation, and no
  provider prose, quota payload, or credential ever crosses the wire. No
  qualification, matrix, candidate, tag, or release consequence follows.
  g05 batch card 152.
- repaired the Claude Agent SDK sidecar's strict MCP-status projection to
  admit and discard every optional field the exact `0.3.259`
  `McpServerStatus` declaration (`package/sdk.d.ts:1114-1158`) permits —
  `serverInfo`, `error`, `config`, `scope`, and `tools` — instead of
  rejecting rows that carry them: a required connected server stays admitted
  however much declared metadata its row carries, and `failed`, `needs-auth`,
  and `disabled` rows reach their bounded failure codes rather than
  collapsing to `mcp_status_invalid`. Rows with an undeclared top-level key,
  unknown status, missing/foreign/duplicate names, a non-object entry, or a
  count mismatch stay fail-closed, and no raw error text, configuration,
  URL, header, path, or tool description ever crosses the projection. The
  fake SDK's status rows now carry all five declared optional fields with
  fixture-only markers, and the adapter's bounded regression corpus freezes
  the row-shape table plus the Card 145 Desktop diagnostic tuple (Research
  297), whose one authorized open stopped at the pre-repair bounded
  `mcp_status_invalid` before provider readiness with cleanup confirmed. No
  qualification, matrix, candidate, tag, or release consequence follows and
  both Contract 061 `claude-agent.sdk` cells stay unqualified. g05.035 card
  146.
- Raised qualified OpenCode HTTP ceiling from `1.18.28` to official npm
  `opencode-ai` `1.18.29` on the `opencode.server` axis. Compatible-extension:
  selected HTTP/SSE route files and OpenAPI byte-identical; only unmapped
  Codex OAuth model-id filtering changed. Research 292. g05.037 cards 135-136.
- qualified `grok-build.acp` registered tools on the exact maintained Grok
  Build `1.0.4..=1.0.5` segments from the accepted Card 128 live capsules
  (Research 295), version-scoped: `grok_build_acp_registered_tool_qualification`
  now takes the executable version and returns `Qualified` with
  `NotRepresented` one-shot Deny strength, `NoProgress`, and `NotCarried`
  selected-skill delivery only inside that maintained segment — deprecated
  `0.2.x`, the unprobed gap, and unverified-newer points project the
  unqualified truth and a registered open refuses with `version_not_admitted`
  before any host, lease, or provider work. Frozen ACP v1 session setup and
  the exact Grok artifacts expose no session-scoped selected-skill input, so
  that cell records the exact route limitation. The mediation-kind row moves
  from `real_route_gate_pending` to route-validation support on admitted
  versions, route tests bind the qualification to the capsule, receipt,
  Desktop PR, review, merge, and closeout identities, and
  `GROK_ACP_REAL_ROUTE_GATE_PENDING_CODE` is replaced by
  `GROK_ACP_REGISTERED_TOOL_ROUTE` and the version-scoped signatures in the
  unreleased 0.4.4 API surface. Registered-tool omission stays byte-identical.
  g05.035 card 143.

## [0.4.3] - 2026-09-06

### Added
- propagate bounded Claude Agent SDK termination causes, sanitized `turn_ended`
  result fields, close evidence, and redacted stderr tails into safe consumer
  diagnostics. Qualify SDK 0.3.259 rate-limit information updates as payload-free
  progress while preserving provider error results. Malformed and unmapped SDK
  messages remain terminal as `unknown_message`; provider-free sequence proofs
  cover advisory success, rejection, interrupt and cleanup. g05.029 card 105.
- add an explicit Grok Build ACP interactive-session permission exchange. The
  default reject-and-cancel path remains unchanged; the opt-in prepared session
  exposes bounded one-shot `allow_once` and `reject_once` choices through the
  exact runtime callback exchange, with turn-deadline and abandonment handling.
  Provider-free ACP fixtures cover both choices, timeout, cancellation
  abandonment, malformed requests, bounds, and no active turn. g05.029 card
  085.
- add bounded `Query.supportedModels` evidence and route-local `set_model` to
  the Claude Agent SDK sidecar. Unsupported models fail before `Query.setModel`;
  confirmed values update the effective model, while the pinned SDK's
  confirmation-free result returns typed `model_change_unconfirmed` and keeps
  the prior model. Add optional open-time `low`, `medium`, `high`, `xhigh`, and
  `max` effort with init-confirmed or requested-only evidence; no mid-session
  effort setter is invented. Provider-free fake-SDK proofs cover all paths.
  g05.029 card 082.

## [0.4.2] - 2026-09-06

### Added
- publish Contract 061 candidate K across the Mistral Vibe, Muse Code, Oh
  My Pi, and Qwen adapters. Prepared facades emit the exact 52-row tranche;
  the single interactive Oh My Pi attachment row is consumer-mediated per
  turn from its bounded plan capability, with provider-free ledgers and
  negative assembly coverage. g05.009 card 099.
- complete Contract 061 candidate B across Alibaba Conversations,
  Anthropic Managed Agents and Messages, and xAI Responses WebSocket. The
  prepared facades publish 74 exact rows and withhold only the two named
  Alibaba matrix-descriptor-only rows; adapter-local ledgers cover all 76
  rows, including the single consumer-mediated Managed Agents per-turn
  exchange. g05.009 card 098.
- admit explicit Claude Agent SDK `Bash` profiles under a read-write working
  resource lease. Every Bash call remains consumer-mediated in `default`,
  `plan`, and `acceptEdits`; the callback carries bounded command and
  description views with truncation, while the sidecar retains and returns the
  full input unchanged on allow. Provider-free fake-SDK proofs cover denial,
  execution, truncation, and no live credentials or provider calls. g05.029
  card 081.
- complete Contract 061 candidate L across OpenCode HTTP and Pi RPC/SDK-sidecar
  prepared facades: 64 emitted rows and 5 construction-time withheld rows
  across 69. The Pi sidecar keeps catalogue, usage, and activity rows withheld
  because its exact session plan has no corresponding role or requirement;
  adapter-local ledgers are bound bidirectionally to provider-free prepared
  facade fixtures, with retained-plan per-turn authority. g05.009 card 097.

### Fixed
- repair the `claude-agent.sdk` open path for SDK `0.3.259`: the spawn hook
  now accepts the frozen object-form `SpawnOptions`, first-party readiness
  gates on `accountInfo().apiProvider` while `subscriptionType`, `tokenSource`,
  and `apiKeySource` are labelled observations, sidecar rejection codes reach safe
  route diagnostics, bounded initialize and
  control evidence reports requested-with-supported-list readiness, and the
  first query requires `system/init` before publishing effective model and
  capabilities. Canonical effective models remain distinct from requested
  aliases, and floor-passing newer Node runtimes are recorded as
  `UnverifiedNewer`. Provider-free fake-SDK fixtures cover each path. The live
  editing turn remains unresolved: after readiness, `system/init`, canonical
  cwd, and effective-model evidence, the SDK returned `subtype: success` with
  `is_error: true` and no error text; Swallowtail records typed
  `ProviderFailed` code `swallowtail.claude-agent.sdk.provider_failed` with
  native exit code `1`. Card 102 owns the real consumer editing proof. g05.032
  card 100.

## [0.4.1] - 2026-09-05

### Added
- complete Contract 061 candidate F across Kimi ACP, headless, local-server,
  and Kimi Platform routes. Prepared facades now publish exact bounded route
  contributions; Kimi ACP adds outcome-backed catalogue observation and a
  projected-open seam that preserves exact reasoning/Plan acknowledgement and
  negotiated-model evidence without changing the existing open path. The four
  ledgers prove 75 emitted and 14 construction-time withheld rows across 89
  tuples. g05.009 card 034.
- add provider-neutral compound acknowledgement truth for independently
  state-associated reasoning and Plan halves. Exact provider values attach
  only to effective or rejected halves; reasoning-first rejection may mark a
  requested Plan half terminally not dispatched without claiming pending
  work. The value remains post-open, observation-only evidence and adds no
  request, mutation, routing, or acknowledgement authority. g05.009 card 079.
- select the `claude-agent.sdk` permission mode at open and change it
  mid-session. `ClaudeAgentSdkSessionProfile` binds an explicit admitted tool
  set and one of `default`, `plan`, or `acceptEdits` as an additive prepared
  input; the sidecar passes the admitted set as `tools`, never sets
  `allowedTools`, adds every withheld admissible tool to `disallowedTools`,
  and exposes a `set_permission_mode` wire command whose confirmed mode the
  new `ClaudeAgentSdkPreparedSession::open_route_session` handle returns or
  fails typed. `bypassPermissions`, `auto`, and `dontAsk` are unrepresentable
  and are refused by name before the SDK is loaded. The default profile is the
  unchanged read-only `Read`/`Glob`/`Grep` set under `default` mode.
- run a multi-turn `claude-agent.sdk` editing session. Admitting `Edit`,
  `Write`, or `MultiEdit` binds `ResourceAccess::ReadWrite` on the
  working-resource lease into the plan, the session access policy, and the
  `claude-agent-sdk-ambient-read-write` instance policy; a host that resolves
  a read-only lease fails the agreement before the sidecar starts. The lease
  is a location scope under `AmbientHost` and makes no bounded-filesystem
  claim. Every write is offered to the consumer through `canUseTool` with its
  tool input intact unless the consumer chose `acceptEdits`, and the
  provider-free fake-SDK proofs show a two-turn session writing only what the
  host admitted. g05.029 card 080.
- complete Contract 061 candidate C consumer route projections across
  `swallowtail-adapter-antigravity`, `swallowtail-adapter-bedrock`, and
  `swallowtail-adapter-cursor`. Prepared catalogue, headless, continuation,
  runtime, and ACP operation facades emit exact route and capability truth
  with deterministic per-route ledgers proving 51 emitted and 43 withheld rows
  across 94 census tuples, while keeping four no-control audits as negative
  coverage and withholding catalogue activity observation. g05.009 card 069.
- publish Contract 061 consumer-route projection for candidate J: exact 10
  `llama-cpp.attached`, 6 `llama-cpp.owned`, and 19 `ollama.attached` rows
  with 32 emitted and 3 construction-time withheld. g05.009 card 068.

### Changed
- scope shared preflight consumer-tool exclusion to bounded writable session
  profiles, admitting tool calls for ambient read-write harnesses while
  preserving the existing bounded rejection. g05.029 card 089.

## [0.4.0] - 2026-09-04

### Breaking
- require `InteractiveSessionHandle::close` callers to provide exact
  `HostServices` and a `SessionCleanupRequest` with one caller-selected
  absolute deadline. The boundary now covers active-turn interruption,
  escalation, task and pump joins, credential release, and resource release;
  expiry reports failed cleanup rather than allowing an unbounded or falsely
  clean close. The prior zero-argument close has no compatibility shim. This
  coordinated public API break targets `v0.4.0`. g05.023 card 058.
- remove the previously guaranteed but unqualified OpenAI Background `minimal`
  reasoning value from exact GPT-5.6 `openai.background` preparation. Admitted
  values are `none`, `low`, `medium`, `high`, `xhigh`, and `max`; `minimal` now
  fails before endpoint, credential, request, or provider work. The corrected
  opaque facade point is `openai-responses-background-2026-08-23` with private
  behavior revision `openai.responses-background-v2`. This guaranteed-behavior
  shrink requires coordinated pre-1.0 minor `v0.4.0`. g04.044.
- reject selected-tier OpenAI Background checkpoint restart reconciliation
  before network work. Explicit default-tier dispatch remains ordinary attached
  and one-reattachment only; selected-tier checkpoints cannot be restarted.
  Research 196, g04.049.
- cap `kimi-code.acp` at `0.38.0` under `QualifiedOnly`. Exact `0.39.0` and
  `0.39.1`, unpublished `0.38.1`/`0.39.2`, and farther `0.40.x` fail closed
  because the newer terminal path creates an uncontained local process. This
  shrinks the previously permitted unverified-newer posture above the maintained
  range. g05.017, card 043.

### Added
- add provider-neutral, operation-scoped task-reap reservations. The exact
  selected `ScopedTaskService` must grant owned reap authority before
  credential, resource, process, task, or provider effects, then binds that
  grant to one exact-host/exact-scope task before its future is polled.
  Unsupported, closing, and capacity-exhausted hosts fail at reservation;
  valid later relinquishment cannot lose a shutdown or capacity race.
  Host-local closes reservation admission during explicit shutdown, waits
  unused grants and reservation-backed tasks to settle, and joins bounded
  per-reservation reapers outside the task tree. Starting a reserved join moves
  the worker into that host ownership before returning its observation future,
  so cancelling the future before or after polling cannot detach work or
  release shutdown early. Forged or mismatched authority fails closed before
  task work. Ordinary unreserved spawn, explicit join, and join-on-drop are
  unchanged. The grant is ownership, not a boolean support probe, and there is
  no global task parking. Contracts 009, 010, 017, 019, and 047; g05.025 card
  061.
- add provider-neutral scoped-task relinquishment for caller-bounded
  operations. The selected `ScopedTaskService` accepts an unfinished
  `JoinedTask` only under its exact execution host and `ScopeId`, clears caller
  ownership only after a host reaper accepts it, and returns
  `TaskRelinquishOutcome::AcceptedForReap`. The result is not joined or cleanup
  completion. Host-local retains each per-transfer reaper under the outer
  selected-host lifecycle, whose explicit shutdown joins all retained reapers
  outside the task tree. Task-service clones carry weak handoff authority only.
  There is no adapter-global parking. Wrong authority, finished tasks, and
  repeat transfer fail closed while ordinary join/drop ownership stays
  unchanged. Contracts 009, 010, 019, and 037; g05.024 card 060.
- separate root process exit from owned descendant-tree completion in runtime
  process evidence: `ProcessTreeCompletion::{RootOnly, OwnedTreeEmpty}`,
  `ProcessExit::attesting_empty_owned_tree`, and
  `ProcessExit::tree_completion`. `ProcessExit::new` stays root-only, so no
  existing caller or fixture host gains a tree claim, and only a host whose
  concrete mechanism observed an empty owned tree may construct the attested
  state. `swallowtail-host-local` proves descendant enrollment and termination
  but cannot observe emptiness under `forbid(unsafe_code)`, so every local
  exit reports root-only on every platform. Card 059 falsified the candidate
  primitives natively — setsid escape, descriptor end-of-file with a live
  child, released-group identity, and reparenting to `launchd` — and found no
  sound owned-tree observation within the current ordinary host-local authority
  on macOS; the host stays root-only and adds no unsafe. Contracts 010 and 019,
  g05.023 cards 057 and 059.
- publish exact negotiated model-options observation on projected Claude Agent
  ACP session open: after existing model confirmation, parse one bounded
  `configOptions[id=model]` select, retain it on the session handle through
  the existing runtime seam, and emit only
  `feature.negotiated-model-options-observation` from a distinct active
  source. Required missing model entry fails both public opens through
  existing confirmation. Snapshot-detail malformation that still confirms
  `currentValue` is no snapshot on preserved `open_session` and close+fail on
  `open_session_with_projection` with
  `swallowtail.negotiated_model_options.invalid`. Load, resume, catalogue, and
  prepared contribution stay negative. Research 279, g05.022 card 056.
- add the provider-free `claude-agent.sdk` route: Anthropic's official
  `@anthropic-ai/claude-agent-sdk` `0.3.259`, carrying native `2.1.259`, driven
  through a source-tagged Node sidecar (exact Node `22.23.2`) over the private
  bounded `swallowtail-claude-agent-sdk-jsonl-v1` wire at behavior revision
  `claude-agent.sdk-v1`. Five qualified-only one-point axes bind the SDK
  wrapper, native binary, runtime, wire, and sidecar revision independently; no
  ACP or Claude Code claim transfers in either direction. The application
  provisions the runtime, the `.` SDK entry point, its peer dependencies, and
  the platform package; Swallowtail never installs, vendors, updates, repairs,
  or redistributes them. Swallowtail holds no subscription credential: it
  leases a delegated reference, admits only `firstParty` provenance with an
  `oauth` key source, refuses account identity fields, and mechanically forbids
  the credential-bearing `/bridge` and `/browser` subpaths, API-key helpers,
  and cloud auth refresh. The selected model is sent explicitly and confirmed
  from `system/init` evidence. Tool availability is restricted with `tools` and
  never auto-allowed with `allowedTools`; the read-only allow-list is enforced
  before any consumer round trip, and an allowed decision returns the
  provider's tool input unchanged while that input never crosses the wire. Open,
  start-turn, interrupt, and close are bounded by caller-supplied host
  deadlines that bound the return and the cleanup after it. The route is
  Unix-only: Windows retains no tree owner, so the addable row reports
  `Unsupported` and open refuses there. Close reports `Clean` only on
  `ProcessTreeCompletion::OwnedTreeEmpty`; on ordinary macOS, confirmed root
  completion after the declared descendant termination attempt is the
  operator-accepted `Degraded` posture, and an observed surviving descendant or
  unconfirmed root exit is `Failed`. Session persistence is disabled, so
  resume, fork, session management, model, effort, thinking, usage detail, MCP,
  hooks, plugins, skills, subagents, Bash, and terminal remain later layers.
  The exact package and native points were rebound from `0.3.258` after a full
  15-file package-tree inventory across the hop: 7 files identical, 8 changed,
  none touching the mapped subset. The new `permissionPrompts` selector,
  `user_message_uuids` correlation fields, task summary documentation, managed
  MCP settings, and the bridge and browser implementation changes are all
  classified unmapped, the credential-bearing subpath declarations are
  byte-identical, and `sdkCompat.harnessSchema` is unchanged, so the behavior
  revision, wire, Node, and sidecar source-tag axes all stay put.
  Every effect is preceded by cleanup authority: open reserves the
  open-guardian, pump, and close-guardian lanes from the exact selected task
  service and starts both guardian tasks before it acquires a credential,
  resolves a resource, starts the sidecar, or contacts the provider. A host that
  cannot commit those lanes, or cannot create those workers, refuses the whole
  operation there; after open returns, activating the cleanup guardian cannot
  fail. One enclosing guardian owns the connection, process, pump, remaining
  turn-deadline task, and both leases, and runs the ordered continuation whole:
  interrupt, native close, host termination request, root observation, pump
  join, working-resource release, credential release. Close hands that set over
  before it returns a future, so a runtime that refuses an elapsed deadline,
  missing time service, or wrong host without polling cannot strand live state.
  Caller expiry, caller cancellation, and a dropped cleanup future all transfer
  the guardian — never the pump alone — under the held exact-host, exact-scope
  reservation rather than joining it on the dropping thread, so no lease is
  released around still-live work and the caller reports unconfirmed cleanup
  without waiting. Cancelling a pending open also releases its guard's cleanup
  signal before that handoff, so the credential and working resource it holds
  are released immediately instead of at the abandoned open deadline. `AcceptedForReap` stays ownership transfer only and never
  becomes join or cleanup evidence. Research 278 and 280, Contracts 009, 010,
  017, 019, 029, and 047, g05.022 card 055.
- add `pi.sdk-sidecar` as a qualified exact `0.84.2` route through the
  application-provisioned Node `22.23.2` runtime, source-tagged sidecar, and
  private `swallowtail-pi-sdk-jsonl-v1` wire. New, load, and resume use the
  exact host-leased cwd with bounded typed replay on load, durable app-owned
  session state, no archive/restore/delete, and no substitution for `pi.rpc`.
  New consumers provision those exact runtime, sidecar, wire, SDK, and session
  directory axes; existing v0.3.3 consumers have no action unless opting into
  the new route. Rollback reverts to `v0.3.3`, omits the route and sidecar
  calls, and does not mix workspace versions or alias `pi.rpc`. Research 181
  and 228, g04.033/card 092 and g04.081.
- bind Cline ACP portable `HarnessMode::Plan` on exact `3.0.55`: optional
  `ClineSessionProfileInput::with_harness_mode(Plan)` advertises
  `HarnessModeSelection(Plan)`, requires unique `session/new` plan membership,
  sends one `session/set_config_option` `{configId: mode, value: plan}`, and
  requires response `mode.currentValue = plan` before readiness. Omission keeps
  current initialize/`session/new`/prompt frames with no mode request or Plan
  claim. Fresh context-losing replacement renegotiates the immutable selection.
  Plan widens no permission, auto-approve, resource, isolation, or account
  authority. Research 240, g04.086.
- bind OpenAI Realtime session-scoped reasoning effort on facade
  `openai-realtime-reasoning-2026-08-27`: admit exact
  `minimal|low|medium|high|xhigh` through
  `OpenAiRealtimeSessionProfileInput::with_reasoning_mode`, encode
  `session.update.session.reasoning.effort`, require matching
  `session.updated` acknowledgement, preserve omission bytes, and retain
  superseded `openai-realtime-2026-07-22` proof. Research 236, g04.084.
- add closed adapter-local `ClaudeCodeMaximumTurns` on `claude-code.headless`:
  `ClaudeCodeRunProfileInput::with_maximum_turns` dispatches one canonical
  `--max-turns <n>` appended to the existing command on the exact versions
  Research 226 probed. The type admits positive 32-bit integers only: exact
  artifacts show the native parser coerces with `Number` and rejects only
  `NaN`, so zero, negatives, fractions, `Infinity`, exponent, hexadecimal,
  grouped-digit, and empty inputs all parse, while the loop guard is a
  truthiness test under which a resolved `0` disables enforcement outright.
  The version gate is the exact probed set, not the qualified window: both
  `UnverifiedNewer` points and the never-published in-range `2.1.230` reject
  before process work. `ClaudeCodePreparedRun::start_run` is the only surface
  that dispatches a bound: `low_level_driver` returns an unbound driver and no
  public seam attaches one to a hand-built `ClaudeCodeHeadlessDriver`, so a
  bound can never be paired with another run's plan or with a run that omitted
  the selection. Omission
  preserves the exact prior argv and the approved environment, and is not a
  claim of unlimited execution because an ambient `CLAUDE_CODE_MAX_TURNS` stays
  authoritative when the flag is absent; explicit argv overrides it
  unconditionally with no environment inspection or mutation. A counted turn is
  one tool-use round trip only, never output tokens, tool calls, provider
  requests, retries, cost, or wall time. Reaching the native bound stays a
  provider failure with no output and unchanged joined cleanup.
  Research 226, g04.079
- add closed adapter-local `LlamaCppReasoningSelection` on `llama-cpp.owned`:
  `Disabled` dispatches canonical `--reasoning off` on exact
  `b10069-178a6c449` through `LlamaCppOwnedServingSelection::with_reasoning`
  and `LlamaCppOwnedDriver::with_reasoning`; omission preserves the current
  no-reasoning-argument launch and every `--ctx-size` row is unchanged.
  `--reasoning on` and `auto` are withheld as an unobservable per-request
  distinction and an exact synonym for the default; `--reasoning-budget` is
  withheld entirely because exact source discards it without a template
  thinking end tag. This is owned-serving dispatch and applied server state
  only: effective and observed reasoning behavior, model reasoning
  capability, and attached-route reasoning support stay unclaimed.
  Research 225, g04.078
- add closed Cursor-local `CursorHeadlessReadMode` on `cursor-agent.headless`:
  `Ask` dispatches canonical `--mode ask` on exact `2026.07.01-41b2de7`,
  `2026.07.23-e383d2b`, `2026.08.04-aaa8809`, and `2026.08.11-e8db854` with
  `ResourceAccess::Read` only; omission keeps `Read` on `--mode plan` and
  `ReadWrite` on no mode; read-write authority and newer unverified releases
  reject before process work; Ask is qualified dispatch and application only,
  claims no locally enforced read-only boundary, and adds no portable
  `HarnessMode`, isolation, permission, tool, approval, or network authority;
  Research 224, g04.077
- add optional portable `HarnessMode::Plan` on `qwen.headless` exact
  `0.21.15`, `0.22.0`, and `0.22.1` as canonical `--approval-mode plan`;
  omission keeps `--approval-mode default`; applied `session_start.permission_mode`
  is observed; `auto-edit|auto|yolo` stay unselected; Research 222, g04.075
- add typed exact-Codex-Exec model verbosity: `CodexModelVerbosity` admits
  `low|medium|high` on exact published `0.147.0`, `0.148.0`, `0.149.0`, and
  `0.149.1` for seven frozen slugs
  through prepared evidence and `--config model_verbosity="<value>"`; omission
  preserves the prior argv; live-catalog acceptance and effective length stay
  unclaimed; Research 213, g04.066
- add typed exact-llama.cpp-owned-`b10069` context-size selection:
  `LlamaCppContextSize` admits `1..=2147483647` and dispatches exact
  `--ctx-size N` through immutable prepared serving evidence; omission
  preserves the prior eleven-argument launch, while runtime acceptance,
  effective context, model fit, allocation, and observation remain unclaimed;
  Research 203, g04.056
- add typed exact-Mistral-Vibe-`2.24.2` caller-decreasing maximum turns:
  `MistralVibeMaxTurns` admits `1..=8` for one headless print child; omission
  preserves `--max-turns 8`, native limit remains provider-failed, and the
  fixed plan agent, trust, working-resource, deadline, cancellation, and
  cleanup boundaries remain unchanged; Research 199, g04.052
- add typed exact-Qwen-Code-`0.21.15` caller-decreasing headless budgets:
  `QwenSessionTurnBudget` admits `1..=24` and `QwenToolCallBudget` admits
  `0..=16` across structured runs, first and resumed turns, and fresh
  replacement children; omission preserves `--max-session-turns 24` and
  `--max-tool-calls 16`, the fixed 60-second wall bound and tool policy remain
  unchanged, and the process-local counters reset for every child; Research
  198, g04.051
- add typed DeepSeek V4 Pro adapter-local non-thinking selection for one-request
  structured runs: `DeepSeekThinkingMode::disabled()` dispatches exact
  `thinking.type=disabled`, omits `reasoning_effort`, and carries no portable
  `ReasoningSelection`; ordinary responses remain available while unexpected
  private `reasoning_content` fails closed, and every direct-continuation path
  remains enabled-only; Research 197, g04.050
- add typed OpenAI Background adapter-local standard service-tier selection:
  `OpenAiBackgroundServiceTier::standard()` dispatches exact Responses
  `service_tier: "default"` on ordinary attached runs and one in-process
  reattachment; omission preserves prior create bytes, active-run detachment
  rejects before effects, selected-tier checkpoints reject restart
  reconciliation before network work, and returned tier, price, latency,
  capacity, entitlement, and provider acceptance remain unclaimed; the exact
  facade advances to
  `openai-responses-background-2026-08-23-service-tier`; Research 196,
  g04.049
- add typed Gemini Live adapter-local default-only context-window compression
  for `gemini-3.1-flash-live-preview`: selected
  `GeminiLiveContextWindowCompression::sliding_window()` dispatches exact
  `contextWindowCompression.slidingWindow = {}` on initial setup, one planned
  rollover, and fresh restoration; omission preserves prior setup bytes,
  explicit trigger and target token forms remain withheld, no portable
  capability or shared request field is added, and dispatch does not claim
  provider acceptance or effective compression; Research 195, g04.048
- add exact Gemini Live caller-selected output-token maximum for
  `gemini-3.1-flash-live-preview`: positive values through `65_536` dispatch as
  `generationConfig.maxOutputTokens` on initial setup, one planned rollover,
  and fresh restoration; omission preserves the existing setup bytes, the
  maximum composes with every admitted thinking level, unsupported values fail
  before effects, and dispatch does not claim provider acceptance or effective
  generated length; Research 194, g04.047
- add exact Gemini Live reasoning selection for
  `gemini-3.1-flash-live-preview` through portable `minimal`, `low`, `medium`,
  and `high` values on initial setup, one planned rollover, and fresh
  restoration; omission keeps the existing `MINIMAL` bytes without claiming a
  caller selection, unsupported values and sibling OpenAI Realtime use fail
  before effects, and dispatch does not claim provider acceptance or effective
  reasoning depth; Research 193, g04.046
- add exact Qwen Code `0.21.15` reasoning selection for `qwen3.8-max` and
  `qwen3.8-max-preview` through portable `low`, `medium`, `high`, `xhigh`, and
  `max` values on structured runs, first and resumed turns, and fresh
  replacement; a bounded private stream-JSON control exchange rejects ambient
  override or substitution before the user message without claiming provider-
  effective reasoning depth; Research 189, g04.041
- add exact xAI Responses WebSocket reasoning selection for `grok-4.5`
  (`low`, `medium`, `high`) and `grok-4.6` (`low`, `medium`, `high`,
  `xhigh`), plus positive `max_output_tokens` through `2_147_483_647`, on
  structured runs and serial connection-local sessions; controls remain fixed
  through continuation and fresh replacement, and dispatch does not claim
  provider acceptance, effective reasoning depth, or exact generated length;
  Research 187, g04.039
- add exact Anthropic Messages effort selection for `claude-opus-4-7` through
  portable `ReasoningSelection` values `low`, `medium`, `high`, `xhigh`, and
  `max` on structured runs and fixed direct-continuation sessions; dispatches
  `output_config.effort` without adding Messages thinking or claiming effective
  effort; Research 185, g04.037
- add exact DeepSeek V4 Pro reasoning selection for `low`, `high`, and `max`
  across structured runs, tool continuation, later turns, and fresh local
  restoration; the reasoning-selected path and all direct continuation remain
  fixed to `thinking.type=enabled`, private reasoning replay remains adapter-
  held, and dispatch does not claim provider acceptance or effective depth;
  Research 186, g04.038
- add typed Ollama adapter-local context-window selection (`OllamaContextWindow`,
  `with_context_window`) on structured inference and interactive session
  profiles, with Research 184 positive-domain dispatch of `options.num_ctx`
  beside `num_predict`; dispatch does not prove provider acceptance or
  effective allocation; g04.036
- add typed Cursor headless model parameters (`CursorHeadlessFast`,
  `CursorHeadlessContext`, `with_fast`, `with_context`, `with_effort`) with
  Research 183 deliver-now tuples, canonical single-argument `--model`
  dispatch, and qualified `ReasoningSelection` for high effort on
  `claude-opus-4-8` and `claude-opus-5` only; dispatch does not prove provider
  acceptance; g04.035

### Changed
- raise the Codex CLI qualified ceiling from `0.152.0` to official npm
  `@openai/codex` `0.152.1` on the shared `codex.cli` exec and app-server
  axes. Compatible extension of the existing JSONL and workspace-roots
  behaviors: selected mapped flags and methods stay; the complete
  shipped-tree and source-tree deltas are Guardian, test, and version-bump
  bounded; downloaded official binaries were hashed and never executed.
  Unpublished `0.149.2`, `0.150.2`, and `0.151.1` stay incompatible;
  unpublished `0.152.2` remains visible `UnverifiedNewer`. Feature-specific
  exact version sets stay on the `0.147.0..=0.149.1` probed points.
  Research 275, g05.020.
- raise the Claude Code headless and response-only qualified ceilings from
  `2.1.252` to official npm `@anthropic-ai/claude-code` `2.1.257`. Compatible
  extension of the existing stream-JSON behaviors: selected mapped flags stay;
  `--system-prompt-snapshot`, `--bg` resume wording, `sdk-tools.d.ts` extras,
  and changelog `2.1.257` surfaces stay unmapped. Official `2.1.257` help is
  not byte-identical to frozen `2.1.252`. Unpublished `2.1.244`, `2.1.249`,
  and hop-skipped `2.1.253` through `2.1.256` stay incompatible; unpublished
  `2.1.258` remains visible `UnverifiedNewer`. Watcher stays exact `2.1.251`
  and is not live-ready. Maximum-turn and other feature-specific exact
  version sets stay on the `2.1.220..=2.1.241` probed points. Research 273,
  g05.019.
- raise the Claude Agent ACP qualified ceiling from `0.70.0` to official npm
  `@agentclientprotocol/claude-agent-acp` `0.73.0`. Operator restart after
  official latest moved during the unmerged `0.72.0` family. Compatible
  extension of `claude-agent.acp.initialize-meta-extensions-v7`: selected
  mapped ACP routes stay; `#1004` keeps mapped mode `id`/`category` and
  `plan`/`acceptEdits`; `#1045` leaves steering unmapped and the permission
  callback observable contract unchanged; `0.72.0` effort,
  `user_message_uuid` result attribution, PostModelSwitch mirroring, and
  PreModelSwitch session/new fallback stay classified and selected-compatible
  because Swallowtail still confirms model/effort via explicit
  `set_config_option` plus exact match. `0.73.0` changes only `package.json`
  (version plus Agent SDK pin `0.3.252`→`0.3.257`); every `dist/**` file is
  byte-identical to `0.72.0`. Additive `sessionCapabilities.subagents`,
  native subagent/async-task updates, session titles, Providers API, ACP SDK
  `1.4.0` elicitation rename, and the Agent SDK pin stay unmapped. Published
  intermediates `0.71.0`, `0.72.0`, and `0.73.0` are qualified; unpublished
  `0.58.0` stays incompatible; unpublished `0.74.0` remains visible
  `UnverifiedNewer`. Host `0.63.0` stays observation-only. Claude Code and
  the watcher stay untouched. Research 272, g05.018.
- cap `kimi-code.acp` at `0.38.0` under `QualifiedOnly`. Operator A2: indefinite
  posture change with one artifact-level reopen trigger. Claim identity moved
  from `kimi.acp.executable-window-2` to `kimi.acp.executable-window-5` because
  Contract 029 revises the claim when newer-version posture or exclusions
  change. Frozen historical `window-3` and `window-4` stay reserved.
  Segments stay exact `0.28.1` plus `0.29.0..=0.38.0`; exact `0.39.0`
  and `0.39.1` stay excluded. Unpublished `0.38.1`, unpublished `0.39.2`, and
  farther `0.40.x` fail closed with them. No new ACP behavior revision.
  `kimi-code.local-server` and headless stay `AllowUnverified`. g05.017, card
  043.
- correct the Kimi Code headless compatibility split and qualify the
  agent-core-v2 revision through official npm and GitHub
  `@moonshot-ai/kimi-code` `0.39.1`. The default `kimi -p` engine becomes
  agent-core-v2 `runV2Print` at `0.33.0`, not `0.38.0`:
  `experimental-v2.ts` redefines `isKimiV2Enabled()` there from
  `KIMI_CODE_EXPERIMENTAL_FLAG` truthy to `KIMI_CODE_LEGACY_FLAG` not truthy,
  and this adapter never sets that flag. `kimi.headless.stream-json.v1`
  therefore corrects down from `0.29.0..=0.37.2` to `0.29.0..=0.32.0`, and
  `kimi.headless.stream-json.v2` corrects down and extends from exact
  `0.38.0` to `0.33.0..=0.39.1`. `0.33.0..=0.37.2` had been claimed as
  qualified v1 since g04.064 while emitting the `system.version` preamble the
  v1 decoder rejects; host `0.34.0` sat inside that span and now classifies
  as qualified Maintained v2. Unpublished `0.39.2` remains visible
  `UnverifiedNewer` on the headless axis. Research 270, g05.016.
- stop the Kimi Code ACP axis at `0.38.0` and exclude exact `0.39.0` and
  `0.39.1`. From `0.39.0` the agent-core-v2 ACP terminal runner replaces two
  fail-closed errors with a local host-process spawn in the leased working
  resource, and this route always advertises `terminal: false`, so that
  branch always applies. The route declares `HarnessIsolation::AmbientHost`
  with no isolation claim, Contract 015 denies filesystem containment from
  process ownership and treats a terminal request from a terminal-less client
  as scope-stopping, and no adapter or runtime control mediates the spawn.
  Both points classify `Incompatible` rather than unverified-newer, because
  exclusions are assessed before the newer-version path. The ACP ceiling
  stayed `0.38.0`. That landing left `AllowUnverified` above the named
  exclusions; card 043 later moved the posture to `QualifiedOnly`. No new ACP
  behavior revision was created: wire-shape stability across
  `0.38.0`→`0.39.1` is real and is not sufficient to qualify an authority
  change. Research 270, g05.016.
- raise the Pi RPC qualified ceiling from `0.84.3` to official npm
  `@earendil-works/pi-coding-agent` `0.84.4`. Compatible extension of
  `pi.rpc.strict-lf-v0.84.0-message-update-delta`: selected mapped commands
  and argv stay; `clear_queue`, terminal capability overrides, extension UI
  prompt events, bundled bin path, and streaming `usage` stay unmapped.
  Standing-unused help-unselected `--` and `powershell` remain unmapped
  carry-forwards, not new `0.84.4` deltas. Unpublished `0.83.1` stays incompatible;
  unpublished `0.84.5` remains visible `UnverifiedNewer`. `pi.sdk-sidecar`
  stays exact `0.84.2`. Research 268, g05.015.
- raise the Claude Code headless and response-only qualified ceilings from
  `2.1.251` to official npm `@anthropic-ai/claude-code` `2.1.252`. Compatible
  extension of the existing stream-JSON behaviors: selected mapped flags stay;
  `--restricted`, background-session commands, and watcher flags stay unmapped.
  Official `2.1.252` help is byte-identical to frozen `2.1.251`. Unpublished
  `2.1.244` and `2.1.249` stay incompatible; unpublished `2.1.253` remains
  visible `UnverifiedNewer`. Watcher stays exact `2.1.251` and is not
  live-ready. Maximum-turn and other feature-specific exact version sets stay
  on the `2.1.220..=2.1.241` probed points. Research 266, g05.014.
- raise the Codex CLI qualified ceiling from `0.151.0` to official npm
  `@openai/codex` `0.152.0` on the shared `codex.cli` exec and app-server
  axes. Compatible extension of the existing JSONL and workspace-roots
  behaviors: selected mapped flags stay; `fork`, `--thread-source`,
  `thread/turns/list`, `thread/items/list`, `--code-mode-host`,
  `thread/shellCommand`, and ModelProvider auth-recovery notifications stay
  unmapped. Unpublished `0.149.2`, `0.150.2`, and `0.151.1` stay
  incompatible; `0.152.1` remains visible `UnverifiedNewer`. Feature-specific
  exact version sets stay on the `0.147.0..=0.149.1` probed points.
  Research 264.
- raise the Codex CLI qualified ceiling from `0.149.1` to official npm
  `@openai/codex` `0.151.0` on the shared `codex.cli` exec and app-server
  axes. Compatible extension of the existing JSONL and workspace-roots
  behaviors: selected mapped flags stay; `fork`, `--thread-source`,
  `thread/turns/list`, `thread/items/list`, and `--code-mode-host` stay
  unmapped. Published intermediates `0.150.0` and `0.150.1` are qualified;
  unpublished `0.149.2` and `0.150.2` stay incompatible; `0.151.1` remains
  visible `UnverifiedNewer`. Feature-specific exact version sets stay on
  the `0.147.0..=0.149.1` probed points. Research 262.
- raise the Claude Code headless and response-only qualified ceilings from
  `2.1.241` to official npm `@anthropic-ai/claude-code` `2.1.251`. Compatible
  extension of the existing stream-JSON behaviors: selected mapped flags stay;
  `--restricted`, background-session commands, and watcher flags stay unmapped.
  Published intermediates `2.1.242`, `2.1.243`, `2.1.245`, `2.1.246`,
  `2.1.247`, `2.1.248`, and `2.1.250` are qualified; unpublished `2.1.244` and
  `2.1.249` stay incompatible; `2.1.252` remains visible `UnverifiedNewer`.
  Maximum-turn and other feature-specific exact version sets stay on the
  `2.1.220..=2.1.241` probed points. Research 261, g05.005.
- raise the Qwen headless qualified ceiling through official npm
  `@qwen-code/qwen-code` `0.22.3`: keep exact `0.21.15` reasoning-control,
  extend same-revision `0.22.0..=0.22.3` via published `0.22.2`, keep
  unpublished `0.21.16` incompatible, and leave reasoning/budgets exact
  `0.21.15`. Research 258, g05.004.
- raise the Qwen headless qualified ceiling through official npm
  `@qwen-code/qwen-code` `0.22.1`: keep exact `0.21.15` reasoning-control,
  add same-revision `0.22.0..=0.22.1`, keep unpublished `0.21.16`
  incompatible, and leave reasoning/budgets exact `0.21.15`. Research 216,
  g04.069.
- raise the Pi RPC qualified ceiling through official npm
  `@earendil-works/pi-coding-agent` `0.84.3`: exact published points
  `0.80.10` through `0.84.3`, unpublished `0.83.1` stays incompatible, and
  `0.84.0` keeps private message-update-delta; `toolcall_start` extras,
  `--`, `powershell`, bundled bin path, and streaming `usage` stay
  unmapped. Research 215, g04.068.
- Qualify Kimi Code headless exact `0.38.0` under adapter-private
  `kimi.headless.stream-json.v2` for default agent-core-v2 `runV2Print`
  stream-json. Deprecate `0.29.0..=0.37.2` under
  `kimi.headless.stream-json.v1`. Keep public facade
  `kimi-headless-stream-json-v1`, enforce matching `system.version` preamble at
  runtime, and keep synthetic `0.38.1` permitted `UnverifiedNewer` on the v2
  revision. Research 211, g04.064.
- Retract Kimi Code headless qualified ceiling from `0.38.0` to `0.37.2` under
  existing `kimi.headless.stream-json.v1`. Research 210 proved naked npm
  `0.38.0` `kimi -p` defaults to agent-core-v2 `runV2Print`, not the legacy v1
  corpus Swallowtail audited; the adapter does not set `KIMI_CODE_LEGACY_FLAG`.
  Exact `0.38.0` headless remains visible `UnverifiedNewer` until v2
  stream-json is independently qualified. ACP and local-server `0.38.0`
  qualifications stand. Research 210, g04.063.
- Raised qualified Claude Code headless and response-only ceilings from
  `2.1.238` to official npm `@anthropic-ai/claude-code` `2.1.241`.
  Compatible-extension: official extracted `--help` is byte-identical to
  `2.1.238`. Published intermediates `2.1.239` and `2.1.240` are
  qualified; `2.1.242` remains visible `UnverifiedNewer`. Research 202,
  g04.055.
- Raised qualified Codex CLI ceiling from `0.149.0` to `0.149.1` on the
  `codex.cli` axis (both `codex.exec` and `codex.app-server` routes).
  Compatible-extension: selected mapped flags unchanged, schema bundles
  byte-identical, ModelListParams unchanged. Exec help differs only by
  unmapped `--thread-source`. Research 201, g04.054.
- Raised qualified Gemini CLI ACP and headless ceilings from their previous
  `0.51.0` and `0.51.0..=0.52.0` bounds to maintained
  `0.51.0..=0.56.0` on their separate version axes. Official published
  intermediates are qualified; `0.56.1` remains visible `UnverifiedNewer`.
  Selected lifecycle and stream shapes remain compatible, provider-private
  invalid-stream additions stay unmapped, and transcript management remains
  unsupported. Research 182, g04.034.
- Raised qualified Kimi Code ACP, headless, and local-server ceilings from
  `0.37.2` to official `@moonshot-ai/kimi-code` `0.38.0` on the
  `kimi-code.executable` axis. Compatible-extension: selected ACP,
  headless, and local-server protocol blobs byte-identical; `acp --region`,
  WaitFor, advertised close/delete, and watch-fs `runtime_id` stay
  unmapped. Research 179, g04.032.
- Raised qualified OpenCode HTTP ceiling from `1.18.20` to official npm
  `opencode-ai` `1.18.28` on the `opencode.server` axis. Compatible-extension:
  all eight published patch hops keep `surface-19`; baseline, historical gaps,
  claim id, and `AllowUnverified` stay unchanged. Research 285, g05.028.
- Raised qualified OpenCode HTTP ceiling from `1.18.18` to official npm
  `opencode-ai` `1.18.20` on the `opencode.server` axis. Compatible-extension:
  tagged OpenAPI byte-identical through `1.18.19`; selected execution, delete,
  import, and continuity closures unchanged; `surface-19` kept. Research 176,
  g04.029.
- Raised qualified Antigravity catalogue and headless ceiling from
  `1.1.15` to official GitHub `google-antigravity/antigravity-cli`
  `1.1.17`: `1.1.9..=1.1.17`, published intermediate `1.1.16` qualified,
  `1.1.8` stays independently unqualified, and `mcp` plus `--input-format`
  stay unmapped. Research 177, g04.030.
- Raised qualified Codex CLI ceiling from `0.148.0` to `0.149.0` on the
  `codex.cli` axis (both `codex.exec` and `codex.app-server` routes).
  Compatible-extension: exec help byte-identical, selected mapped flags
  unchanged, ModelListParams unchanged. Research 172, g04.025.
- Raised qualified Qwen Code headless ceiling from `0.21.14` to official
  `@qwen-code/qwen-code` `0.21.15` on the `qwen-code.package` axis.
  Compatible-extension: selected mapped flags unchanged; `types.ts` and
  `systemController.ts` byte-identical; `config.ts` changed only unmapped
  `--session-id` occupancy. Research 173, g04.026.
- Raised qualified Ollama attached ceiling from `0.32.14` to official
  GitHub `ollama/ollama` `v0.32.15` on the `ollama.runtime` axis.
  Compatible-extension: `api/types.go` byte-identical; selected native
  structs and routes unchanged; `routes.go` changed only unselected
  scheduler cache and parser-error cancel. Exclusions `0.32.2` and
  `0.32.10` stay. Research 174, g04.027.
- Raised qualified Claude Code headless and response-only ceilings from
  `2.1.235` to official npm `@anthropic-ai/claude-code` `2.1.238`.
  Compatible-extension: installer wrapper files match `2.1.235` except
  the version pin; selected stream-JSON flags stay; published
  intermediates `2.1.236` and `2.1.237` are qualified. Later stables
  stay AllowUnverified. Research 175, g04.028.
- Raised qualified Oh My Pi RPC ceiling from `17.3.8` to official npm
  `@oh-my-pi/pi-coding-agent` `17.4.0`: maintained `17.2.9..=17.4.0` on
  `oh-my-pi.rpc-v2-v17.2.9`. Minor-line step; private-milestone checked
  and mapping unchanged. Unpublished `17.3.6` stays. Tokenizer JS API,
  `omp ps`, `/cleanse`, and extended-context stay unmapped. Research 178,
  g04.031.
- advance current source to 40 packages and 49 production routes, including
  `pi.sdk-sidecar` and `claude-agent.sdk`, while preserving the immutable
  `v0.3.3` 40-package, 47-route baseline; publish
  [v0.4.0 candidate release notes](docs/releases/0.4.0.md) with every classified
  break, upgrade, rollback, package, route, known limit, and source-only
  distribution truth

## [0.3.3] - 2026-08-19

### Added
- add the separately selectable `swallowtail-adapter-deepagents` package and
  exact Deep Agents ACP `0.1.25` route with qualified-only claim, empty extra
  argv, and host-owned provider API keys without a credential lease
- add the separately selectable `swallowtail-adapter-kiro` package and exact
  Kiro CLI ACP `2.18.1` route with qualified-only claim and local-account
  access
- add the separately selectable `swallowtail-adapter-openhands` package for
  exact OpenHands Agent Server `1.42.1` identity, driver, and prepared
  facade; `openhands.agent-server` is not a production route because live
  HTTP/WebSocket conversation stays unwired
- add the separately selectable `swallowtail-adapter-cline` package and exact
  Cline `3.0.55` ACP and headless routes with qualified-only claims,
  local-account access, and no credential lease
- add the separately selectable `swallowtail-adapter-goose` package and exact
  Goose `1.46.0` ACP route with qualified-only claim and local-config access
- add the separately selectable `swallowtail-adapter-copilot-cli` package and
  exact Copilot CLI `1.0.80` ACP route with qualified-only claim, visible
  public preview, and host-account access
- add the separately selectable `swallowtail-adapter-mistral-vibe` package
  and exact Mistral Vibe `2.24.2` headless route with qualified-only claim
  and local-config access
- add the separately selectable `swallowtail-adapter-qoder` package and exact
  Qoder CLI `1.1.25` headless route with qualified-only claim and
  local-config access
- add the separately selectable `swallowtail-adapter-zcode` package and exact
  ZCode app-server `0.16.3` route with qualified-only claim, host-approved
  Node payload, and no credential lease
- add the separately selectable `swallowtail-adapter-deepseek-harness` package
  and exact DeepSeek Harness JSON-RPC `0.1.0rc6` and local-server `0.1.0-rc.6`
  routes with qualified-only claims, host-owned Cordis configuration, and no
  credential lease

### Changed
- raise the Antigravity catalogue and headless qualified ceiling through
  official GitHub `google-antigravity/antigravity-cli` `1.1.15`:
  `1.1.9..=1.1.15`, `1.1.8` stays independently unqualified, and
  `--input-format` plus Gemini API-key sign-in stay unmapped
- raise the Oh My Pi RPC qualified ceiling through official npm
  `@oh-my-pi/pi-coding-agent` `17.3.8`: maintained `17.2.9..=17.3.8` on
  `oh-my-pi.rpc-v2-v17.2.9`; unpublished `17.3.6` stays; `providers.cacheRetention`,
  advisor, ACP, session switching, and subagent authority stay unmapped
- raise Kimi Code ACP, headless, and local-server qualified ceilings through
  official `@moonshot-ai/kimi-code` `0.37.2`: ACP and headless reuse
  declared-effort and stream-json through `0.29.0..=0.37.2`; local-server
  heartbeat-ping extends to `0.35.0..=0.37.2`; advertised ACP close/delete,
  `acp --login`, terminal-auth metadata, and watch-fs `runtime_id` stay
  unmapped
- raise the Qwen headless qualified ceiling through official npm
  `@qwen-code/qwen-code` `0.21.14`: `0.19.11..=0.20.1` and
  `0.21.0..=0.21.14`, unpublished stable `0.20.2` stays incompatible, and
  `qwen sessions ps` / `/advisor` / live-session registry stay unmapped
- raise the Grok Build ACP qualified ceiling through official npm
  `@xai-official/grok` `1.0.5`: maintained `1.0.4..=1.0.5` on
  cached-token-model-4-6-v3; alpha `1.0.6` stays UnverifiedNewer and is not
  official latest; `--leader-socket` and vendor `_x.ai/*` notifications stay
  unmapped
- raise the Claude Code headless and response-only qualified ceilings through
  official npm `@anthropic-ai/claude-code` `2.1.235`: headless
  `2.1.220..=2.1.235`, response-only `2.1.227..=2.1.235`; later stables stay
  AllowUnverified, and spellcheck plus unused help flags stay unmapped
- raise the Claude Agent ACP qualified ceiling through official npm
  `@agentclientprotocol/claude-agent-acp` `0.70.0`: `0.53.0..=0.70.0`
  excluding unpublished `0.58.0`; Providers API, goal, Air, and file-change
  initialize `_meta` stay unmapped
- raise the Codex exec, app-server, lifecycle, and thread-catalogue qualified
  ceiling through official npm `@openai/codex` `0.148.0`; later stables stay
  AllowUnverified, existing gaps stay incompatible, and `fork` / `thread/fork`
  / Bedrock stay unmapped
- raise the Pi RPC qualified ceiling through official npm
  `@earendil-works/pi-coding-agent` `0.84.2`: exact published points
  `0.80.10` through `0.84.2`, unpublished `0.83.1` stays incompatible, and
  `0.84.0` adds private message-update-delta; streaming `usage` on
  `message_update` stays unmapped
- raise the Ollama attached native runtime qualified ceiling through official
  GitHub `v0.32.14`: `0.14.0..=0.32.14` reuses `ollama.native-text-v1`, keeps
  `0.32.2` excluded, and adds GitHub-prerelease `0.32.10`
- add exact Cursor Agent catalogue, ACP, and headless milestones
  `2026.07.23-e383d2b`, `2026.08.04-aaa8809`, and `2026.08.11-e8db854`;
  calendar gaps stay unsupported
- replace the `claude-code.response-only` patch-version equality gate with a
  protocol-compatibility policy: `2.1.227` remains the proven floor,
  `2.1.228` adds live evidence, the qualified ceiling is `2.1.235`, later
  stable releases may run provisionally, known-bad releases can be denied
  explicitly, and every run still fails closed on command, init, tool/MCP,
  thinking, usage, assistant, or terminal drift
- advance current source to 40 packages and 47 production routes while
  preserving the immutable `v0.3.2` 30-package, 36-route baseline; publish
  [v0.3.3 candidate release notes](docs/releases/0.3.3.md) with upgrade,
  rollback, package, route, and source-only distribution truth

### Fixed
- upgrade transitive `h2` `0.4.15` to `0.4.17` for RUSTSEC-2026-0258
  unbounded empty DATA frames

## [0.3.2] - 2026-08-11

### Added
- add the separately selectable `swallowtail-adapter-command-code` package and
  exact Command Code `1.15.1` headless route with plan-mode one-shot runs,
  bounded NDJSON activity and usage, local provider account access, and
  explicit retained interactive continuity through exact session resume
- add the separately selectable `swallowtail-idioms` package with portable
  idiom records, deterministic confidence decay and merge, lint, bounded
  selection, fail-soft signal recording, a static-rules backend, and registry
  pull/push merge without transport authority
- add opt-in route-path idiom delivery through runtime host ports, fixed
  caller/provider/route/session folding, capability gating, and Codex
  app-server conformance
- add the exact Claude Code `2.1.227` `claude-code.response-only` route for one
  bounded text response through local Max/OAuth with empty tools and MCP, no
  working resource or retained session, and no structured-output claim

### Changed
- classify exact Claude Code medium-effort thinking-token estimates as
  content-free coalescible progress while validating and discarding the empty
  private-thinking envelope before the single assistant text result
- admit Codex app-server child activity from the exact root
  `subAgentActivity(kind=started)` spawn confirmation without weakening
  fail-closed handling for unobserved child identities
- advance current source to 30 packages and 36 production routes while
  preserving the immutable `v0.3.1` 28-package, 34-route baseline; publish
  [v0.3.2 candidate release notes](docs/releases/0.3.2.md) with upgrade,
  rollback, package, route, and source-only distribution truth

### Fixed
- diagnose approved npm shebang launches that require an exact host-side
  interpreter recipe when ambient `PATH` is intentionally absent
- keep Effigy doctor health routing cheap instead of invoking broad validation

## [0.3.1] - 2026-08-08

### Added
- publish [v0.3.1 release notes](docs/releases/0.3.1.md) for the compatible
  debug-observation and provider-session history patch
- add Contract 054 portable provider-session history pages: plan/request/
  response, plan-bound older cursors, `Exact` / `AtLeast` / `Unknown` totals,
  newest-first window helper, and a read-only driver role distinct from load
  and reconciliation
- prove `codex.app-server` synthetic newest-first history pages over bounded
  `thread/read(includeTurns: true)` without control side effects
- prove `opencode.http` and retained `alibaba.conversations` history pages over
  their existing ascending replay walks without live handles or control side
  effects; runtime history plans accept resource-free DirectModelInference
  posture as well as ambient working-resource harness routes
- document provider-session history pages and the Codex, OpenCode, and Alibaba
  retained mappings; ACP load-as-history routes stay unsupported
- add Contract 053 opt-in debug observation: structured `DebugObservation`
  records, defaulted `DiagnosticObserver::observe_debug`, and fail-soft
  `HostServices` emit helpers for restricted wire and lifecycle context
- emit failure-path debug observations across shared discovery/prep, ACP/RPC,
  headless, hosted HTTP/SSE/WS, realtime, remote ACP, Anthropic managed-agent,
  Ollama, llama.cpp attached/owned, and Bedrock catalogue surfaces without
  changing safe diagnostics
- document host opt-in wiring and the current emitter inventory in the
  debug-observation guide and runtime example

## [0.3.0] - 2026-08-08

### Added
- expose shared runtime helpers for installed-executable discovery, prepared
  plan construction, ordered event emission, and terminal projection
- add exact malformed-inbound diagnostics and regression coverage across the
  Codex app-server boundary

### Changed
- **Breaking:** make `codex_cli_binding` and `ollama_runtime_binding` return
  `Option<InterfaceVersionBinding>` so malformed provider-observed versions
  fail closed instead of reaching an infallible parse path
- centralize repeated adapter discovery, preparation, run-loop, and runtime
  plan-family machinery without changing the 28-package or 34-route set
- publish [v0.3.0 candidate release notes](docs/releases/0.3.0.md) with the
  exact API migration, rollback, and source-only distribution boundary

### Fixed
- bound local-process reader joins, preserve force-stop race truth, and close
  runtime waiter and sender-drop paths without hangs
- enforce remote ACP deadlines and joined worker cleanup across HTTP and
  WebSocket transports
- remove provider-reachable panic paths, reject malformed versions and
  unexpected tool-call shapes safely, and preserve exact adapter diagnostics
- make docs indexes, route inventory, MSRV selection, and literal-only version
  parse checks deterministic release gates

## [0.2.0] - 2026-08-06

### Added
- add the separately selectable `swallowtail-adapter-muse` package and exact
  `muse-code.headless` route for local Meta account access to
  `meta` / `muse-spark-1.2`
- add explicit Muse reasoning effort, prepared read-only execution, bounded
  JSONL activity, exact signed-payload discovery, and operator-gated live
  acceptance evidence

### Changed
- promote the coordinated source release to 28 packages and 34 production
  routes without changing crates.io, GitHub Release, binary, or installer
  posture
- raise the verified Rust floor to `1.95.0` for all packages and retire the
  separate Bedrock override; this breaking requirement makes the release
  `0.2.0`
- split Muse event and corpus internals before release without changing public
  API, diagnostics, or guaranteed behavior
- publish [v0.2.0 release notes](docs/releases/0.2.0.md) with exact upgrade,
  rollback, support, and known-limit guidance

## [0.1.1] - 2026-08-06

### Changed
- publish [v0.1.1 release notes](docs/releases/0.1.1.md) for the compatible
  source-tag repair

### Fixed
- preserve accepted Anthropic Managed Agents cancellation as `Cancelled` when
  cancellation and the operation deadline become ready concurrently
- synchronize Kimi detachment conformance with the fixture peer before
  asserting observer-close evidence under workspace contention

## [0.1.0] - 2026-08-06

### Added
- selected one annotated Git tag as the initial distribution; crates.io,
  GitHub Release assets, binaries, sidecars, and installers are excluded
- coordinated 27 independently selectable Rust library packages at version
  `0.1.0`
- qualified 33 production routes across installed harnesses, attached and
  owned local runtimes, hosted APIs and SDKs, and realtime services
- made adapter-local prepared facades the normal integration path while
  retaining provider-neutral low-level runtime roles
- added explicit configured-instance, model-route, access, host-service,
  policy, preflight, operation, event, terminal, and cleanup evidence
- added model catalogue, structured-run, interactive-session, realtime,
  callback, activity, task-list, subagent, lifecycle, reconciliation,
  restoration, detachment, and failure contracts where routes support them
- kept provider credentials, billing, prompts, tools, routing, retry, fallback,
  persistence, and product UI downstream
- retained exact provider and harness version qualification independently from
  the Swallowtail package version
- established Rust `1.90.0` as the general floor, Rust `1.94.1` for Bedrock,
  and Apple Silicon macOS as the initial verified target
- removed Bedrock's legacy Rustls 0.21 dependency path and automated advisory,
  license, and source policy
- replaced declaration hashing with a pinned 27-package semantic public API
  baseline containing 7,819 normalized entries
- documented every supported public item and made all 27 crates deny missing
  public documentation
- completed canonical guidance and compiling normal-path examples for all 33
  routes and every portable feature family
- added deterministic package, API, documentation, MSRV, security, route,
  guide, example, facade, lifecycle, and external-consumer validation surfaces

### Changed
- Established this tag as the first pre-1.0 public API and guaranteed-behavior
  baseline. Compatible changes advance the patch version; breaking API or
  guaranteed-behavior changes advance the minor version; provider
  qualification remains a separate axis.
- Defined migration from existing path or revision integrations: move every
  direct dependency to the same tag and update the lock file atomically.
  Rollback restores the previous manifests and lock file; `v0.1.0` never moves.
- Added [v0.1.0 release notes](docs/releases/0.1.0.md) covering package
  selection, route inventory, installation, limits, and remaining gates.
