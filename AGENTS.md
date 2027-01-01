# Swallowtail Agents

Swallowtail is a Rust workspace of provider-neutral agent-runtime crates: one
core vocabulary, a runtime, host support, and opt-in adapters that expose each
provider or harness through explicit capabilities and typed prepared paths.
Consumers (Bovine Desktop, Soundcheck, the Longhorn provider-free fixture)
select an exact route; Swallowtail never flattens providers into a generic
router. Compatibility is claimed per exact
interface version from frozen artifacts, never from `latest`. Releases are
source-only annotated tags.

Swallowtail is standalone. Consumers provide evidence; they do not own
Swallowtail decisions. Nucleus holds the plan but does not depend on
Swallowtail; neither does Monkey. Who uses what:
[consumer runtime evidence](docs/knowledge/architecture/consumer-runtime-evidence.md).

## Where things live

- Docs entry point: `docs/README.md`
- Knowledge (one owner per fact): `docs/knowledge/README.md`
- Open questions: `docs/knowledge/questions.md`
- Consumer guides, route and feature matrices: `docs/guides/`
- Retained research evidence: `docs/research/`
- Release compatibility notes: `docs/releases/`

The plan (lanes, their documents and their order), leads, papercuts, brief
drafts, tasks and status live in Nucleus, never in this repository. Read what's
next with `plan.get` (see the `nucleus` skill).

## Commands

```sh
effigy tasks
effigy doctor
effigy test --plan
```

- `effigy validate:focused <pkg>...` — whole-package nextest and clippy for
  one to four exact workspace packages; milestone proof, not a task default
- `effigy package:verify-affected <pkg>...` — package archive assembly for the
  same scope
- `effigy format:package <pkg>...` — exact-package fmt for one to
  four workspace packages; never the whole workspace
- `effigy check:current <pkg>` / `effigy lint:current <pkg>` — locked
  all-target compile check or warnings-denied clippy for one currentness crate
- `effigy lint:deps` — unused-dependency check (cargo-machete) across the
  workspace; move a test-only dependency to `[dev-dependencies]` rather than
  ignoring it
- `effigy qa:docs` — docs, link, index and guide checks
- `effigy qa:routes` — route, feature and activity matrix checks
- `effigy validate:oxide-routing` — selector routing inventory and hermetic
  Oxide/plain-Cargo routing tests; run it when selectors or the helper change
- `effigy qa` — the full board

Ordinary build, check, clippy, test and nextest selectors run through Oxide,
as do fmt, metadata and deny routes and the doc gate. Cargo-running tools and
private-target or temporary-workspace drivers take one `oxide exec --` lease
through the same helper. There are no per-selector plain-Cargo escape
selectors: `GITHUB_ACTIONS=true` selects the plain branch on hosted runners,
and Effigy's one-run `EFFIGY_OXIDE_ESCAPE=cargo` or running Cargo by hand is
the only local escape. The genuine exceptions, with their reasons, live in the
[validation tiers](docs/guides/validation-tiers.md#oxide-adoption-boundary).

Prefer `effigy <task>` over raw commands. `effigy doctor` is orientation, not
validation. Do not add package scripts that merely re-export Effigy tasks.
Details: [validation tiers](docs/guides/validation-tiers.md).

Agent guidance lives in Effigy's maintained `skills/effigy/` source. Use an
installed copy at one global root: `~/.agents/skills/effigy`,
`~/.codex/skills/effigy`, `~/.claude/skills/effigy`, or
`~/.cursor/skills/effigy`; aliases should resolve to one canonical directory.
If the skill is missing or stale, install or refresh that source with the
agent platform's skill installer, then start a fresh agent context. Keep
Swallowtail's selectors and guardrails here. The `effigy` executable is
separate; if it is missing, use the [Effigy installation
instructions](https://github.com/inflatable-cookie/effigy#install). Before
validation, check `command -v effigy` and `effigy --version`. Run checks
through Effigy selectors; heavy work routes through the Nucleus
scheduler. A `scheduler_unreachable` result is a blocker, never permission
for raw-tool or direct-execution fallback. Effigy v0.14 has no local
admission query (Tom approved this preflight replacement, 2026-10-07).
That scheduler admission is the Rust Nucleus role admission for the
assignment, distinct from the retired TypeScript Effigy hook. Inside an
admitted Nucleus worker or reviewer assignment, run the named Effigy
selectors normally: absence of `EFFIGY_ADMISSION_HOOK` is expected there,
with no separate hook installation or admission query. This does not make
unscheduled heavy work allowed outside such an assignment.

## Product rules

- Do not implement runtime, provider, transport, or process behavior before
  the relevant contract is clear enough to test.
- Keep crates and modules small and focused. Keep provider-neutral vocabulary
  free of consumer and provider dependencies. Make dependency direction
  visible and acyclic.
- Expose provider differences through capabilities, not silent flattening.
- Keep product prompts, tools, policy, workflows, and durable state
  downstream.
- Format with `cargo fmt -p <crate>`. The workspace uses edition 2024; do not
  pass `rustfmt --edition 2021` on individual files.
- Wrap isolated provider probes in `scripts/run-with-isolated-home.sh
  --home-var GROK_HOME -- …`, or restore host `HOME` and unset provider-home
  variables before running `effigy` or `cargo`.
- **Version currentness.** Revalidate route families through the Contract 029
  checkpoint ([procedure](docs/knowledge/operations/version-currentness-checkpoint.md),
  repo skill `.cursor/skills/version-currentness/`). A checkpoint writes
  research; it does not change claims. Extend one family at a time; never
  bulk-bump from `latest`. Scope follows the route's tier
  ([route dispositions](docs/knowledge/architecture/route-dispositions.md)).
  On a tier-1 route a named incompatible reason is never an endpoint: it gets
  an adaptation task that qualifies the current release (No Terminal Stop). A
  generic ACP descriptor qualifies by one repeatable scenario on the exact
  official artifact; a failure gets an adaptation owner. Cut routes get no
  new adaptation tasks (Contract 029, Currentness By Tier).
- **Feature matrix.** An unavailable cell is exactly one of: a provider
  limitation citing frozen evidence; a producer gap naming the Nucleus lane
  that builds it (`lane:<key>`); or evidence pending, naming an open
  question in `docs/knowledge/questions.md` that states the gate owner, the
  decision tree into the other two kinds, and the cells it covers. A cross
  with none of the three is a matrix defect. "Withheld" is a producer gap with
  a reason, never a finished result. Reconcile consumer requirements against
  required cells, not against truthful reporting. Rule detail:
  [route matrix](docs/guides/provider-route-matrix.md).

## Guardrails

- Releases are source-only annotated tags ([release](docs/knowledge/contracts/release.md),
  Contract 036). No gate, changelog or merge authorizes a tag, tag push,
  publication, GitHub Release, or consumer/provider mutation; each needs
  explicit operator authority naming the exact SHA. Never move or recreate a
  tag.
- Live provider turns, paid-model spend and credentials need operator
  authority. Prove the probe harness against fakes before spending a live
  attempt.
- When the knowledge files don't settle a direction, ask the operator rather
  than inventing product policy.
- When a change alters what is true, update the owning knowledge file in the
  same PR.
- An operator ruling given in conversation goes into its owning file before
  the thread ends.

## Papercuts and leads

File small, recurring friction in Nucleus with `papercut.add`, and unplanned
ideas or observations with `lead.add` (see the `nucleus` skill). The
repository holds no papercut file or triage folder.

## Shell snippets

Snippets run under the default interactive shell (zsh), not the bash shebangs
of `scripts/`. Never assign zsh special parameters as ordinary variables:
`path` is tied to `PATH`, and `status` is read-only. Use task-specific names
(`output_path`, `exit_status`) instead.

## Writing

Artifacts and PR descriptions use glue-light style:
[writing style](docs/knowledge/contracts/writing-style.md).

## Validate

Briefs name every Effigy selector covering the change: tests and QA groups
for touched code, a compile of it, `effigy qa:docs` when docs change,
`effigy qa:routes` when route or matrix truth changes, and any proof the brief
names or the change alters. Include format, API, package or other covering
proof when the actual change requires it. Workers run those checks once, open
the PR and report. Reviewers run the same checks and exercise the behaviour.
Skip the full `effigy qa` / `ci` and repeat passes per task; do not skip a
covering selector merely because it belongs to a QA group.

The planner runs full `effigy qa` through Nucleus on `main` at release points
and after major chunks of work, then briefs fixes for failures.
`validate:focused` runs whole package suites; it is not the task default.
Use it only when the brief establishes that this package scope covers the
change, rather than adding it as a validation ritual.

Nucleus validates merges through GitHub CI; it runs no separate pre-merge
command for this repository (Q-002).

<!-- oxide:begin -->
<!-- oxide:workspaces: . -->
## Rust commands: use `oxide`

Covers Cargo workspaces `.`, relative to this file's folder.

- Write `oxide` wherever you would write `cargo`: `oxide check`, `oxide test`, `oxide run -- <args>`, `oxide add <crate>`.
- Profiles: `quick` (default), `--profile debug` for a debugger, `--release`. Oxide places build output, so it refuses `--target-dir`.
- A tool that runs Cargo itself (Tauri CLI, npm or bun scripts): `oxide exec -- <command>`.
- A `waiting for …` line means another build holds a slot; let it wait. `oxide status` shows the pool, slots and waits.
- Use `oxide clean`, not `cargo clean`.

Managed by `oxide init`; edits between these markers are replaced.
<!-- oxide:end -->
