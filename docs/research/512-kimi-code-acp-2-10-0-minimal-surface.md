# 512 Kimi Code ACP 2.10.0 minimal surface

Disposition: report-only. This record changes no claim, descriptor,
exclusion or ceiling. `kimi-code.acp` stays at `0.28.1` and `0.29.0..=0.38.0`
under `QualifiedOnly`, with `0.39.0` and `0.39.1` excluded. It follows
[Research 270](270-kimi-code-0-39-1-identity.md),
[Research 325](325-kimi-code-0-43-0-installed-identity.md) and
[Research 403](403-kimi-code-acp-2-1-1-currentness-stop.md), and uses
[Research 511](511-claude-agent-acp-0-117-0-minimal-surface.md) as the model
for the verdict.

## Verdict

**Blocked** on the generic `KIMI` descriptor's minimal surface: `terminal:
false`, no consumer MCP, no client fs or terminal callbacks.

Those three withholdings close the terminal-backed, consumer-MCP and
client-fs paths. They do not close the paths that matter most. With the
terminal off, Kimi takes its provider-local process branch for every Bash call,
as Research 403 found at `2.1.1`. The same `2.10.0` process also runs the user's
hooks, the user's MCP servers, the approval-free read-only Bash subset, `rg`,
`FetchURL`, `WebSearch`, and an `rg` download on first search. None of those
passes through an ACP capability Swallowtail controls.

A qualifiable variant would need a launch-time surface Swallowtail controls:
an isolated Kimi home, a pinned permission mode and tool set, and a pinned
launch environment. Each element would need its own proof against this exact
artifact. Whether to pursue that, or to cut, is Tom's call.

## Identity

| Item | Value |
| --- | --- |
| npm `latest` | `2.10.0`; `canary` `2.11.0-canary.20261211020145-b2bed32` is not admitted |
| npm publish time | `2026-12-10T08:43:29.902Z`, provenance attestation present (SLSA v1) |
| Tarball | `kimi-code-2.10.0.tgz`, 798 files |
| Integrity | `sha512-hqoa3SDO6oWewpC+Li1DjdOurcwBApEGUrchKoooHBpYxxV9+1skkzPj3mXNZxHcrdq6mc/js2r2kzBN0xS7QA==` (matched on download) |
| Tarball SHA-256 | `aed98f6f2c12c0bda46e7727c430b43835c585dde312e8058a12a5d2eb9a1710` |
| Shape | one bundle, `dist/main.mjs` (26,224,819 bytes, 570,441 lines), with `packages/acp-server` and the engine inlined; `web-dist`, native prebuilds, one install-time `postinstall` |
| GitHub release | `@moonshot-ai/kimi-code@2.10.0`, published `2026-12-10T08:35:15Z`, not prerelease |
| Tag and commit | annotated tag object `f5ad0a3122324ce5755ecbb3f87dca241e77572e`, peeled to commit `1597e9c3553f7e1cebbf534717275237f39da741` |

Sources: [npm package](https://www.npmjs.com/package/@moonshot-ai/kimi-code),
[release](https://github.com/MoonshotAI/kimi-code/releases/tag/%40moonshot-ai%2Fkimi-code%402.10.0).

The bundle keeps `// ../../packages/...` source markers. Line numbers below are
in `package/dist/main.mjs` of that tarball. The `2.10.0` artifact was read
statically. It was not diffed against `2.1.1`, and the `2.1.1` tree digests
from Research 403 were not recomputed.

## Method

- Downloaded the tarball into run scratch and checked the npm integrity and
  SHA-256 above. No install, no provider call, no credential, no live session.
- Read the ACP server modules (`main.mjs:536883–540145`) and followed each
  path they reach into the engine, using the source markers.
- Enumerated every Node `child_process` spawn and every `fetch` call in the
  bundle by module, then kept the sites reachable from `initialize`,
  `session/new`, `session/prompt`, or process start.

Limits: this is a bounded trace, not an exhaustive call graph. The caller chain
for the session-presence `ps` probe (S-ps) at session open was only partly
traced. Paths that a text prompt can reach only through an image block were
noted and not expanded.

## What the surface sends and what the artifact does with it

- `initialize` binds fs and terminal capabilities from the client
  (`main.mjs:539276–539279`, `539598–539608`). Terminal is off, so
  `AcpEnvironmentOverlay` leaves the local process service in place
  (`539878–539885`), and `AcpProcessService` takes its fallback
  `this.local.spawn` branch for every call
  (`539787–539788`).
- `session/new` carries `mcpServers: []` (Swallowtail's surface). The server
  passes the client's list through (`539315`). It sets `environmentId: "local"`
  (`539316`).
- Permission defaults to `manual` (`537173–537189`, `285130`). Approvals go to
  the client through `session/request_permission` (`539529`).

## Reachability and classification

The three classes follow the brief. "Withheld" means reachable only through a
negotiated capability Swallowtail does not advertise. "Regardless" means
reachable with the minimal surface. "Unreachable" means not on the ACP path.

### Process start (before `session/new`)

| ID | Path | Evidence | Class |
| --- | --- | --- | --- |
| L-shell | On POSIX, the login shell runs `$SHELL -l -c /usr/bin/env` to merge `PATH`. `HostEnvironmentService` is registered eagerly, so this runs at launch. | `234112–234119`, `234174`, `385–393`, `414–419`, `430–437` | Regardless |

This is a launch-time spawn, outside the brief's "session open or text
prompt" frame. It is listed because it happens in the same process before any
session exists.

### Session open (`session/new`)

| ID | Path | Evidence | Class |
| --- | --- | --- | --- |
| S-mcp | Stdio MCP servers from `~/.kimi-code/mcp.json` and enabled plugins connect during session construction. The user file loads whether or not the project is trusted. Project MCP files need trust. | `27709`, `81026–81035`, `105477–105482`, `105645–105652`, `73439` | Regardless |
| S-hooks | `SessionStart` hooks from `~/.kimi-code/config.toml` and plugin manifests spawn a shell command. The spawn uses the app-level host process service, which the ACP overlay does not wrap. | `271484`, `270799–270806`, overlay `539871–539885` | Regardless |
| S-ps | On POSIX, `processStampAlive` runs `ps -o stat= -o etime= -p <pid>` for session presence and lock checks. Read-only and local. The open-time caller chain was partly traced. | `294035`, `294113`, `294321`, `298983` | Regardless, if reached on open |
| S-auth | Session open reads the cached token only. It makes no refresh and no network call. | `301546–301582`, `31230` | Unreachable at open |
| S-consumer-mcp | Client `mcpServers` in `session/new` become server config. Swallowtail sends `[]`. | `539315` | Withheld |

### Text prompt (`session/prompt`)

| ID | Path | Evidence | Class |
| --- | --- | --- | --- |
| P-slash | Built-ins `/status`, `/usage`, `/tasks`, `/mcp` and `/help` read local state. `/compact` starts a model call, which is the intended provider path. | `537220–537301` | Regardless for `/compact`; others local |
| P-hooks | `UserPromptSubmit` and `PreToolUse` hooks spawn through the same host process service as S-hooks. | `271928`, `271847`, `270802` | Regardless |
| P-bash-ro | The read-only Bash subset (`git log`, `git status`, `git diff`, `rev-list`, `docker ps` and similar) is auto-approved with no client callback. The command spawns through the local process service. | `235715–235760`, specs from `234876`, Bash tool `236285–236321`, local branch `539787–539788` | Regardless |
| P-bash-rw | Other Bash calls go to `fallback-ask`, then `session/request_permission`. Swallowtail controls that answer. | `322959–322962`, `539529` | Callback-mediated, so excluded |
| P-bash-open | The callback is bypassed if the user's `defaultPermissionMode` is `auto` or `yolo`, if a user `[permission.rules]` allow matches, or under the yolo policy. | `285107`, `285808–285816`, `323199`, `323256` | Regardless, config-dependent |
| P-rg | `Glob` and `Grep` are auto-approved. They probe and run `rg` through the process service. | `237351`, `237930–237932`, `236945` | Regardless |
| P-rg-get | With no `rg` on `PATH` and none in `<home>/bin`, `allowCachedFallback` downloads `rg` from `code.kimi.com/kimi-code/rg` and writes it to `<home>/bin`. | `236639`, `236748`, `236623`, `236618`, `32350` | Regardless |
| P-fetch | `FetchURL` is auto-approved. The local provider performs an HTTP(S) GET of a model-chosen URL. The Moonshot provider calls a remote fetch service with a local fallback. | `322922–322945`, `285019–285025`, `316609`, `316721`, `316734` | Regardless |
| P-search | `WebSearch` is auto-approved. The Moonshot search provider posts the query to a remote endpoint with the membership token. | `302816`, `302956`, `302995` | Regardless |
| P-write | `Write` and `Edit` go to `fallback-ask`, so outside-tree writes need a callback. In-tree writes are approved by `git-cwd-write-approve`, which keeps them inside the working resource. | `323030`, `322959` | Callback-mediated outside; in-tree excluded |
| P-agent | `Agent` and `Skill` are auto-approved. Subagents inherit the same policies. No new spawn site was found in the skill module. | `322922–322945` | Not a new path |
| P-llm | Model requests go to the membership base URL. | `31582`, `31713` | Intended provider transport |
| P-auth | OAuth refresh to `https://auth.kimi.com/api/oauth/token` on an expired token during a turn. | `29694–29697`, `31335`, `31525` | Intended provider auth; no ACP callback |
| P-term | Terminal-backed Bash runs only when the client advertises `terminal`. | `539279`, `539880` | Withheld |
| P-fs | Client fs callbacks run only when the client advertises fs. Otherwise the local fs is used. | `539598–539608`, `539646` | Withheld; falls back to local writes |

### Writes outside the working resource

| ID | Path | Evidence | Class |
| --- | --- | --- | --- |
| W-home | Session state and logs go under `KIMI_CODE_HOME`, default `~/.kimi-code`. | `26832`, `539916` | Regardless |
| W-cred | OAuth credentials are kept under `<home>/credentials` and rewritten on refresh. | `33792`, `29694–29697` | Regardless |
| W-rg | The `rg` cache goes under `<home>/bin`. | `236618`, `236748` | Regardless, on P-rg-get |
| W-images | Prompt image originals go to the session media directory. Text-only prompts do not reach this. | `539956` | Not reached by text prompts |

### Not reached on the ACP path

| Surface | Where it runs | Evidence |
| --- | --- | --- |
| Remote Control | kap-server start and the TUI `web` command. `runAcpServer` does not start it. | `465299`, `526153`, `531576` |
| Cloud telemetry | `createCloudAppender` is used only by kap-server and the print runner. | `233872`, `512007`, `532768` |
| Update preflight | `handleMainCommand` only. `kimi acp` dispatches through `src/cli/sub/acp.ts`. | `570219`, `540111–540145` |
| Client configs | TUI and kap-server. | `453227`, `453347`, `547467`, `492204` |
| Capability probes and installs (`kimi-cu`, `kimi-webbridge`) | kap-server REST routes. | `265590`, `492068–492117` |
| Feedback upload, marketplace, file launch, SSH hosts | REST and CLI paths. ACP sessions use `environmentId: "local"`. | `539316` |

## Where this leaves the descriptor

Research 403 found that, at `2.1.1`, no shipped per-session control disables or
host-mediates both local spawn branches. `2.10.0` keeps that branch structure:
with terminal off, every call takes `this.local.spawn`. Turning on `terminal`
would only change which branch a matching Bash call takes. So `terminal: false`
selects the local path, and the minimal surface does not remove it.

Against Research 511's rule that provider-side paths outside ACP negotiation
must be unreachable, the answer is the same. The Claude route's Remote Control
and plugin-command blockers have no counterpart in this ACP path. Kimi's
blockers are the local hook, MCP, Bash, `rg`, and fetch paths above, plus the
approval-free `WebSearch` and `FetchURL`.

## What a qualifiable variant would need

A variant could only qualify on a launch-time surface that Swallowtail
controls, not on the current descriptor. It would need, each proven on this
artifact:

1. **Isolated Kimi home.** Only `credentials/` and a Swallowtail-written
   `config.toml`, with no `mcp.json` and no plugins. That removes S-mcp, S-hooks,
   and the user-config parts of P-bash-open. The home layout is at `33792` and
   `26832`. Config sections exist for `tools` (`283614–283618`), `permission`
   (`104456`), `mcp` (`75199`), `hooks` (`270787`), and `defaultPermissionMode`
   (`285113`).
2. **Pinned permission and tool set.** `defaultPermissionMode = "manual"`, plus
   `[tools].disabled` for `FetchURL` and `WebSearch`. The tool set is
   config-controlled. The read-only Bash auto-approve and `Glob`/`Grep` are
   code, not config. They remain unless Bash is removed or the residual is
   accepted by decision.
3. **Pinned launch environment.** `SHELL` set so the launch shell is chosen
   (`385–393`), and `rg` present on `PATH` or in `<home>/bin` so no CDN fetch
   happens (`236639`).
4. **Exact-artifact scenario.** Start `kimi acp` at `2.10.0` with the pinned
   home and environment. Run `initialize`, `session/new` on a fixture cwd, one
   harmless text prompt, cancel, and close. An outside process and network
   observer should record only the pinned set. Negative prompts should then try
   each row above. This is not run here; it needs operator authority for any
   live session.

Until a surface like that exists and is proven, the stated minimal surface stays
blocked. Research 403's terminal-branch conclusion stands for `2.10.0`.

## Sources

- [Kimi Code npm package](https://www.npmjs.com/package/@moonshot-ai/kimi-code)
- [Kimi Code `2.10.0` release](https://github.com/MoonshotAI/kimi-code/releases/tag/%40moonshot-ai%2Fkimi-code%402.10.0)
- [Contract 015: ACP v1 Negotiation and Client Callbacks](../knowledge/contracts/015-acp-v1-negotiation-and-client-callbacks.md)
- [Contract 029: Interface Version Qualification and Compatibility](../knowledge/contracts/029-interface-version-qualification-and-compatibility.md)
