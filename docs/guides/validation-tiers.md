# Validation Tiers

Use the smallest proof that owns the current change. Broader gates remain
mandatory at their milestone; they are not normal per-edit feedback.
New to the shared vocabulary? Read [Key Concepts](key-concepts.md).

All selectors in this guide are deterministic unless a command is explicitly
named as a live probe. They do not authorize authentication, provider prompts,
remote mutation, allowance spend, or destructive cleanup.

## Task Proof

Tom's directive (2026-09-30): targeted checks per task, full QA at milestones.
Briefs name Effigy selectors for tests of the changed behaviour and a compile
of the touched code, plus relevant static checks below. Use a test target or
filter that proves the change; package selection alone is not a test filter.
If no selector covers that scope, add a narrow selector as part of the task.
`effigy test:rust` runs the workspace suite with fixed arguments. Put focused
nextest arguments such as `--test` and `-E` in a named `validate:*` selector.

Workers run those checks once, open the PR and report. Reviewers read the diff,
run the same checks and exercise the behaviour. Neither runs whole suites or
repeat passes. Queue runs no separate per-task validation command; GitHub CI
gates merges.

## Hosted Process Coverage

Tom approved this policy on 2026-12-22 after 15 hosted macOS jobs across five
PRs were cancelled before checkout. Successful shards took under two minutes.

CI runs both `ci-process` shards on Linux for every PR. A platform-sensitive
PR also runs the complete `ci-process` profile, without partitioning, in one
`macos-15` job. The same full macOS job runs on every `main` push, dispatch
and `v*` tag push. Linux and macOS use the same archive, process-test
selection and pinned Node setup. Stale PR runs are cancelled.

[The classifier](../../scripts/ci-platform-sensitive.py) compares the PR head
to its merge base using the event's base and head SHAs in the checked-out PR
history, including for forks. It selects host and process code, platform and
sandbox code, runtime launch and cleanup dependencies, native assets, the
process tests and their fixtures, and changes to build inputs, toolchains, CI
or test selection. Routine documentation and unrelated adapter tests use
Linux coverage. The classifier checks both paths of a rename and the old path
of a deletion. Missing or incomplete history selects macOS.

`Process coverage` checks both Linux shards and the macOS result. On a PR,
it requires a successful classification and accepts a skipped macOS job only
when the classifier explicitly records that macOS is unnecessary. If forge
rules require process coverage, use `Process coverage` as the stable context.
The retired macOS shard names can no longer satisfy a rule that names them.
SDK240 trusted-native qualification is a separate workflow with its own
platform and path requirements.

## Whole-Package Proof

Pass one to four exact workspace package names:

```sh
effigy validate:focused \
  swallowtail-adapter-pi \
  swallowtail-adapter-acp
```

This runs:

1. one nextest invocation for the selected packages
2. one warnings-denied all-target clippy invocation for the same packages

Both build every feature (`--all-features`), as the workspace suite and the
currentness lints do, so a feature-gated path is not left unbuilt.

It does not infer scope from the worktree or filter tests within a package.
Despite its name, `validate:focused` runs whole package suites. It is not a
per-task default; reserve it for milestone package proof.

## Stress Proof

Nextest exits 0 even when stress iterations fail (`--stress-count N`), so a
stress claim must never rest on the child status or on reading the summary
by eye. The required way to make a stress claim in a brief or PR is:

```sh
effigy test:stress <package> <filter> [count]
```

The selector runs Nextest stress through the Oxide route and fails unless
the captured output ends in a Nextest summary line of the exact all-passed
form `Summary [...] N/N stress run iterations: N passed` with every
iteration passed. A missing summary, an unparseable summary, extra leading
or trailing text on the summary line, or a total that disagrees with the
requested count (default 10) all fail closed. The wrapper streams the
Nextest output while it runs and then checks the saved log, so the proof is
the parsed summary, not the exit status the child returned.

## Affected Archive Proof

When a card requires package evidence:

```sh
effigy package:verify-affected \
  swallowtail-adapter-pi \
  swallowtail-adapter-acp
```

Each archive is assembled and inspected independently. Selected extracted
packages then compile through one shared temporary target against local
unpublished Swallowtail dependencies. The temporary subset lock is generated
offline. The repository lock is unchanged.

Extracted packages keep the `crates/<package>` position, so a test that embeds
workspace evidence through `../../../` resolves against that temporary root;
the run copies only the read-only workspace lock and retained research records
there, never into a package. A test that embeds a sibling package's fixtures
(`../swallowtail-<package>/tests/...`) needs that sibling in the same group,
because the extracted tree contains only the selected packages.

## Static Gates

Run only the relevant static truth:

- `effigy qa:docs` for docs
- `effigy qa:routes` for route, lifecycle, feature, or activity matrices
- `effigy format:check` for Rust formatting across the workspace
- `effigy format:package <pkg>...` for Rust formatting of one to four exact
  workspace packages; runs `cargo fmt` for that scope only. The check-only
  workspace gate is `effigy format:check`; CI runs `cargo fmt --all -- --check`
- `effigy check:current <pkg>` for locked all-target compile checks on a single
  currentness crate
- `effigy lint:current <pkg>` for warnings-denied all-target Clippy on a single
  currentness crate
- `effigy check:python-format <file>...` for any other Python file, same rules
- `effigy lint:scripts` for shellcheck, Ruff and actionlint over the maintained
  scripts, hooks and workflows (see the Script Lint Prerequisite below)
- `effigy package:api` for public Rust declarations
- `effigy package:metadata` for package topology

Use `effigy check:examples` when public examples or their linked guides
change. Use `effigy qa:docs` for guide indexes and links. Use
`effigy qa:routes` whenever a route, feature, activity, lifecycle, or coverage
map changes.

## Python Format Prerequisite

`effigy check:python-format` needs the Ruff version pinned in
`config/pins.env` (`0.17.6`) on `PATH`. The check refuses
any other version. It never rewrites files. Install the pinned formatter in a
task-owned environment, not globally:

```sh
python3 -m venv "$HOME/.local/share/swallowtail/ruff-0.17.6"
"$HOME/.local/share/swallowtail/ruff-0.17.6/bin/pip" install ruff==0.17.6
PATH="$HOME/.local/share/swallowtail/ruff-0.17.6/bin:$PATH" \
  effigy check:python-format scripts/check-docs-links.py
```

Prefix `PATH` on the one validation invocation only. Do not edit shell startup
files. `pipx install ruff==0.17.6` or `uv tool install ruff==0.17.6` also
work. `effigy lint:scripts` provisions Ruff automatically through
`scripts/ensure-pinned-ruff.sh`; it uses a matching host Ruff or a cached venv,
and creates that venv on first use. The cache defaults to
`~/.cache/swallowtail/pinned-ruff` (or `$XDG_CACHE_HOME/swallowtail/pinned-ruff`);
`SWALLOWTAIL_PINNED_RUFF_CACHE` relocates or pre-seeds it. A first local install
needs `python3` and package-index access. Hosted CI installs the same Ruff pin
into its runner venv.

## Script Lint Prerequisite

`effigy lint:scripts` runs three gates: `lint:shell` (shellcheck over every
maintained shell script and git hook), `lint:python` (Ruff over `scripts/`,
rules in `ruff.toml`) and `lint:workflows` (actionlint over
`.github/workflows`). Shellcheck and actionlint must be on `PATH` at the
versions pinned in `config/pins.env` (`SWALLOWTAIL_SHELLCHECK_VERSION=0.11.0`,
`SWALLOWTAIL_ACTIONLINT_VERSION=1.7.12`); the gate refuses any other version.
Ruff follows the Python Format Prerequisite above, with local provisioning for
`lint:scripts`. Hosted CI installs all three at these pins in the
`stable-contracts` job.

## Pinned Node Prerequisite

The Pi SDK sidecar wire tests assert the exact qualified Node runtime, and
CI pins that runtime from `config/pins.env` (`22.23.3`). The selectors that run
those tests provision the pinned runtime themselves through
`scripts/ensure-pinned-node.sh`, so local runs match CI whatever the host
default Node is:

- `effigy test:rust`
- `effigy validate:current-pi-sdk-sidecar`
- `effigy validate:current-pi-sdk-sidecar-node`
- `effigy validate:pi-replay-cleanup`
- `effigy validate:focused swallowtail-adapter-pi`

The wrapper prefers a host `node` that already reports the pinned version,
else reuses a verified copy in the local cache, else fetches the official
`nodejs.org` tarball and checks its SHA-256 before extracting it. The cache
lives under `~/.cache/swallowtail/pinned-node` (`SWALLOWTAIL_PINNED_NODE_CACHE`
relocates or pre-seeds it). Once the cache holds the pinned runtime the
wrapper makes no network request. Provisioning runs under a lock that records
its owner's pid: a lock whose owner has died is taken over at once, only the
run that took a lock releases it, and the runtime is extracted beside the cache
entry and renamed into place. It never skips the version assertion and never
loosens what the tests accept. CI keeps its own setup-node pin; the wrapper
is a local-run concern.

## Milestone And Release Gates

The planner runs `effigy qa` on `main` at release points and after major chunks
of work, then briefs fixes for what it finds. Release acceptance owns additional
release gates:

- workspace: `check:rust`, `check:examples`, `lint:rust`, `lint:deps`, `test:rust`, `qa`
- package: `package:docs`, `package:msrv`, `package:release-floor`,
  `package:source-consumer`, `package:check`
- consumer: `proof:consumers`
- installed live evidence: `probe:*`

Do not run broad gates per task. Do not weaken or skip release evidence.

## Failure And Scope

Focused selectors reject:

- no package names
- more than four packages
- duplicate packages
- unknown workspace packages
- option-like package names

Use exact package names. Changed-file inference is deliberately absent.

Validation output is proof for the named selector and revision only. It does
not promote a provider version, route capability, credential posture, runtime
availability, or live compatibility. Keep failed deterministic proof separate
from an optional live-probe failure; neither grants retry or fallback.

Compiling a guide example proves its API shape. Authored route examples also
need route support evidence linked from the [integration guide map](integration-guide-map.md);
example compilation alone does not qualify a route or capability. Adapter
maintainers also run the targeted checks their task brief names. Release
operators run the milestone and release gates only when the accepting brief
requires them.

## Oxide Adoption Boundary

### Tom's 2026-10-25 ruling

Tom's Oxide Supervisor `d5260e79-e0f9-47d6-b854-123a59e0b1d3` relayed Tom's
2026-10-25 ruling: every ordinary local Rust route uses `oxide <cmd>` or
`oxide exec -- <tool>` when a tool runs Cargo itself or needs its own target.
It supersedes the earlier one-use deferral and per-selector escape retention:
there are no `<selector>:cargo` sibling selectors and no project escape
variable. The only local escapes are Effigy's `EFFIGY_OXIDE_ESCAPE=cargo` for
one run and running Cargo by hand. Missing Oxide never silently selects Cargo.

Run `oxide init` for the managed guidance. The switch preserved private-target
ownership, cleanup, toolchain pins, filters, profiles and test semantics. It
grants no authority to change target custody, remove outputs, install tools or
run release or provider commands. `.github` CI and product code or fixtures
whose subject is Cargo retain their recipes. The installed Oxide workflow
contract owns supported storage and process behaviour; a routed wrapper is not
proof of cache reuse or containment, and this repository claims no
fingerprint-equivalence or saving from routing.

Tom's 2026-10-23 standing approval covers supported Oxide adoption in Rust
projects with Paseo workspaces (decisions
`3b041cf4-df3d-4e17-9886-5af51428ecf3` and
`e1c1d3b5-9ff2-4f42-81b6-7e2a3f6e3a14`). The
[Oxide workflow contract](https://github.com/inflatable-cookie/oxide/blob/main/docs/knowledge/contracts/workflow.md#switching-an-existing-project)
owns switching semantics. Effigy still owns task routing and host admission.

Adoption permits the generated agent-document block and supported routing
changes, not global configuration changes, live provider probes or output
cleanup. Nucleus and consumer repositories are outside this project's scope.
A target symlink needs an exact non-directory ignore rule such as `/target`;
`/target/` does not suffice. Build-slot placement on Builds is separate from
final-output profile links. Profile links and one-use seeding are not shipped.

### Routes and their single escape

`scripts/oxide-rust.sh` is the one place that spells a plain Cargo command. A
route runs `bash scripts/oxide-rust.sh <cargo command> <same arguments>`; the
helper passes those arguments to Oxide unchanged and replaces itself with the
tool, so argv, exit status, signals, stdout and stderr are the tool's own. That
covers ordinary builds, checks, clippy, tests and nextest, and the
non-building metadata, fmt, deny, machete, doc and public-api routes. The maintained
scripts that own a validation or release proof route their Cargo commands
through the same helper.

- **Hosted CI.** `GITHUB_ACTIONS=true` selects the plain-Cargo branch, because
  hosted runners have no `oxide`. `.github/workflows` stays byte-identical and
  keeps its raw Cargo commands; the helper branch is the only CI-specific step.
- **One-run escape.** `EFFIGY_OXIDE_ESCAPE=cargo effigy <selector>` is Effigy's
  escape, honoured by the helper for that run and never persisted in the
  manifest or the environment. Any other value refuses before a tool starts.
  Running `cargo` by hand is the only other plain route.
- **Missing Oxide.** Locally, an absent `oxide` exits 127 and names the escape.
  It never falls back to Cargo silently.
- **Toolchain pins.** `cargo +<name>` becomes `RUSTUP_TOOLCHAIN=<name> oxide …`.
  The pin, compiler, features, filters, nextest profile and package scope are
  unchanged; the plain branch passes the same variable to Cargo.
- **Guard.** `effigy validate:oxide-routing` owns the inventory. It fails on a
  `:cargo` escape selector, on the retired project escape variable, on a
  selector that spells a Cargo command without being routed or listed here, on
  a selector that takes `--host-tool` itself instead of letting the tool own its
  lease, on a leading `+toolchain` argument, on a changed command list for the
  routes this guide transitioned, on a maintained script that disagrees with its
  classification, on a private target without its marker and cleanup, on a
  foreign-workspace driver without its own build directory, and on a changed
  release include, workflow, target ignore rule or agent block.
  `effigy check:oxide-routing` is its syntax and compile companion.

### Tools and ordinary script routes

A maintained script that runs Cargo itself re-executes once through the
helper's `--host-tool` mode, which is one `oxide exec --` lease. Its own
`cargo` words are the tool's, so no route takes two leases:

- `validate-focused-packages.sh`, the Clippy step of `check-release-floor.sh`,
  `check-msrv.sh`, `check-package-metadata.sh`,
  `generate-public-api-baseline.sh`, `format-packages.sh` and
  `scripts/validation/package-scope.sh` are ordinary routes: they call the
  helper, and the whole-workspace and package lanes keep their own scope,
  filters and pins. Their nested courier builds take the task-owned target the
  test helper creates when `CARGO_TARGET_DIR` is the checkout's own target.

### Named proof exceptions

A proof that must build outside the shared project state keeps both its own
target directory and its own build directory inside its run-owned scratch root.
Its finals and intermediates therefore never enter this checkout's `target` or
this project's shared slot, and the run removes only the directory it created:

- `run-with-owned-cargo-target.sh` (`test:rust`, the test step of
  `check-release-floor.sh` / `package:release-floor`,
  `check:sdk-courier-timeout`, `validate:sdk-courier-timeout`,
  `validate:sdk-courier-idle`, `validate:sdk-registered-lifetime`,
  `validate:run-owned-courier-target`) runs
  workspace nextest, the MSRV floor test, and the courier and SDK validation
  groups under one fresh run-owned `CARGO_TARGET_DIR` plus a build directory
  inside it. Its scratch root defaults beside the sibling checkouts, outside
  `TMPDIR`, so a cold workspace build does not exhaust a small test temp.
  `SWALLOWTAIL_VALIDATION_SCRATCH_ROOT` overrides that location.
  The runner sets the child `TMPDIR` to the selected root as well, so the
  courier helper accepts and reuses the same marked `CARGO_TARGET_DIR`. This
  invocation alone owns the target; it removes the directory on exit. The
  focused `validate:run-owned-courier-target` test checks that helper contract.
  Its build directory is inside the target for a measured reason: Cargo keeps
  the compiled test binary in the build directory, so a shared build directory
  keeps a `CARGO_BIN_EXE_*` value
  baked from an earlier run's target path, and three of seven
  `registered_tool_proxy` tests then fail with `executable_not_found` on a
  second run. This is an Oxide dogfood finding (build-directory invalidation of
  an environment-baked binary path); the route keeps Oxide's lease and
  admission while the fixture builds privately.
- `verify-affected-packages.sh` (`package:verify-affected`) archives packages
  and compiles the extracted subset in a run-owned root outside `TMPDIR`.
  `SWALLOWTAIL_VALIDATION_SCRATCH_ROOT` takes precedence, then nonempty
  `NUCLEUS_RUN_SCRATCH`, then the sibling-checkout root. The selected root
  must already be writable; the driver removes only its own directory;
- `verify-source-consumer.sh` (`package:source-consumer`) generates a consumer
  workspace and lock outside this checkout. It also keeps a private
  `CARGO_HOME` in its run-owned root: the consumer fetches this repository back
  through `file://` Git sources, and a shared home would keep a stale copy of
  every snapshot and tagged checkout (Oxide counted seven). The private home
  starts empty and is removed with the root, so each run fetches the registry
  index and crates cold and needs network access; a warm or shared home would
  defeat the isolation, and the proof offers no offline mode;
- `verify-consumers.sh` (`proof:consumers`) clones the real consumers at their
  pinned revisions into a run-owned root and patches them onto this tree.
  Nucleus workers use the disk-backed `NUCLEUS_RUN_SCRATCH` by default; local
  runs use the sibling-checkout root. `SWALLOWTAIL_CONSUMER_PROOF_ROOT`
  overrides either location. The proof keeps its cold builds outside the
  small test temp and Oxide slot scratch. Its two Swallowtail-side nextest
  steps use `ci` and `ci-process`, whose default filters select the intended
  test binaries. Oxide
  classifies `--profile` as a test setting, so both steps lease the shared test
  slot and retain the profiles' 30-second slow timeout, forced termination,
  and `threads-required` overrides;
- `verify-lease-api-fixture.sh` (`check:lease-api-fixture`) compiles the
  released lease API from a temporary external consumer;

Each still takes exactly one `oxide exec --` lease, so the route, admission and
refusal wording are Oxide's; the private build directory is the contract's
named exception for a proof that must build without shared project state.

### Genuine Cargo exceptions

These stay on plain Cargo, and their reasons are durable:

- **Hosted CI.** `.github/workflows` keeps its raw-Cargo commands; hosted
  runners have no `oxide`. The release gates that hosted CI calls stay on
  Effigy selectors, which route as described above.
- **A test whose subject is the Cargo invocation.**
  `validate:format-selectors:test` asserts the exact `cargo fmt` argv of
  `format:package`, so it takes Effigy's one-run escape.
- **Product code and fixtures whose subject is Cargo.** Crate test fixtures
  that run Cargo as their behaviour, and historical research transcripts, keep
  their literal recipes. They are evidence, not entry points.
- **Container/VM guest builds and Tarpaulin with its own target** are named
  exceptions, and this repository has neither.
- **Historical evidence.** `docs/research/` transcripts are frozen, not
  maintained entry points.

A route that changes a test result stays on Cargo and is reported as a dogfood
finding for Oxide, never hidden by changing runtime or test semantics. The
switch is qualified against the installed binary receipt and hash for that run;
the repository records no installation pin of its own.
