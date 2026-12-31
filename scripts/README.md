# Scripts

Keep repository automation small and explicit. Prefer Effigy tasks for normal
routing. Add scripts only when a task needs reusable logic that does not belong
in application code.

Normal validation scripts:

- `check-integration-guide-coverage.py` — Contract 052 production-route,
  feature-header, canonical-guide, index, coverage-state, and compiling-example
  traceability behind `effigy qa:guides`
- `check-consumer-front-door.py` — source-install TOML, canonical Git identity,
  release package and route inventories, and support-policy presence behind
  `effigy qa:consumer-docs`. Current tag and inventories come from
  `workspace.package.version` and the matching baseline directories; prepare
  does not repoint this script. Before release prepare writes the current
  release note, the README pins the previous tag. A release note lists its
  package and route inventories in full; the unchanged-set shorthand is not
  accepted.
- `check-script-lint.sh` — the pinned shellcheck, Ruff and actionlint gates
  behind `effigy lint:scripts`, and the `bash -n` syntax pass behind
  `effigy check:oxide-routing`. Its one shell glob is the only list of
  maintained shell scripts and hooks; Python lint rules live in `ruff.toml`.
  Versions come from `config/pins.env`.
- `ensure-pinned-ruff.sh` — supplies the pinned Ruff to `lint:python` from a
  matching host install or a cached local venv.
- `check-editorconfig-format.py` — the utf-8, lf, no-trailing-whitespace,
  final-newline and two-space-indent rules the SDK startup-lookup format check
  owns. It runs on the python3 every checkout already has, replacing an
  unpinned `eclint` step. Behind
  `effigy check:format:claude-agent-sdk-startup-lookup`. Hermetic tests:
  `effigy validate:editorconfig-format:test`
- `check-ci-script-parity.py` — the scripts CI calls and the scripts Effigy
  selectors call must be the same set. Each difference is listed in the script
  with its reason, and a listed entry that stops differing fails. Behind
  `effigy validate:oxide-routing` and the CI route contracts.
- `check-research-number-collision.py` — unique numbered research records
  in the working tree, after fetching the advertised canonical
  `https://github.com/inflatable-cookie/swallowtail.git` `main` commit into an
  isolated Git store (`canonical_main_authority.py`: sanitized config, no
  user-repo destination ref, tags, or `FETCH_HEAD`). A number already assigned
  to a slug on that commit cannot appear with another slug. Behind
  `effigy qa:docs:research:numbers` and CI `research-numbers`. Hermetic
  mutation tests: `effigy qa:docs:research:numbers:test`. A pass is a
  point-in-time proof; it does not reserve a number or bind the result to a
  later merge base. Research 442 records the merge-freshness evidence and the
  bounded fake: `effigy qa:docs:research:freshness:test`
- `check-docs-links.py` — front-door Markdown links plus `docs/releases`,
  `docs/knowledge`, `docs/guides` and `docs/research` bodies behind
  `effigy qa:docs:links`. Quiet by default: the resolved-path list only
  prints with `--verbose`, and a failure finishes with a short per-link
  summary
- `validate-focused-packages.sh` — one nextest invocation and one
  warnings-denied all-target clippy invocation for one to four explicit
  workspace packages
- `verify-affected-packages.sh` — independently assemble and inspect one to
  four explicit package archives, then compile them through one shared
  extracted target
- `verify-lease-api-fixture.sh` — compile the seven registered-tool lease
  methods released in `v0.5.4` from one temporary external consumer workspace,
  then require each released signature in the generated current-version
  semantic API dump
- `run-with-isolated-home.sh` — run one command under an isolated `HOME` and
  named provider-home variables, restoring the host environment on exit
- `validation/package-scope.sh` — shared exact package argument validation
- `validation/path.sh` — canonical path resolution for macOS `/var` aliases
- `validation/archive.sh` — shared archive member, manifest, and content audit
- `tests/validation-selectors.sh` — filter guard fixtures, plan and argument
  failure coverage for the focused selectors
- `tests/consumer-proof-scratch.sh` — default and explicit-root selection for
  the consumer proof scratch helper behind `effigy qa:docs`
- `tests/provider-route-matrix-vocabulary.py` — mutation fixture through the
  cross-classification entry point for per-feature value validation
- `check-nextest-filters.py` — check Effigy test predicates against their
  selected nextest binaries
- `security:dependencies` — RustSec advisory, allowed-license, allowed-source,
  and bans policy through the repository `deny.toml`. Duplicate versions warn;
  wildcard version requirements are denied

The source-tag lane, cheap-then-hosted gate order, and tag-request template:
[docs/knowledge/contracts/release.md](../docs/knowledge/contracts/release.md).
Contract 036 hosted-gate delegation is the authority.

Release-preparation scripts:

- `release-version-identity.sh` — current version from
  `workspace.package.version`; previous is the greatest tagged `public-api-*`
  directory strictly older than current. Sourced or executed by the four gate
  scripts and the consumer front door. Prepare does not repoint those scripts.
  Hermetic fixtures: `bash scripts/tests/release-version-identity.sh`
- `release_removals.py` — reviewed removal list
  (`release-baselines/removals-<current>.txt`) shared by the route matrix,
  consumer front door, and public-API gates: a patch drops nothing; a new minor
  drops exactly the listed routes and packages.
  Hermetic tests: `python3 scripts/tests/release-removals.py`
- `check-package-metadata.sh` — Contract 036 metadata, package set, MSRV, and
  dependency topology against `public-api-<current>` and
  `internal-dependencies-<current>.tsv`
- `check-release-floor.sh` — lockfile-read-only, warnings-denied Clippy and full
  tests for the unified Rust 1.97.1 package floor; accepted Effigy release sync
  owns package-aware workspace-member lock updates before gates
- `verify-source-consumer.sh` — isolated external Cargo consumer against exact
  repository `HEAD` when the worktree is clean; dirty pre-commit simulations
  use an explicitly reported synthetic Git snapshot. Every Cargo subprocess
  runs with its own target, build directory and `CARGO_HOME` under the
  run-owned temp root, so the `file://` Git fetches never reach the shared
  Cargo Git cache; the whole root is removed on success and failure. The home
  starts empty (no config, credentials or cache is copied in), so each run
  downloads the registry index and crates again. Hermetic fixtures:
  `bash scripts/tests/source-consumer-isolation.sh`, behind
  `effigy validate:selectors:test`
- `generate-public-api-baseline.sh` — generate the reviewed semantic Rust API
  inventory with pinned `cargo-public-api` and nightly versions
- `check-public-api.sh` — compare the live API to `public-api-<current>` and
  forbid removals from immutable `public-api-<previous>`. Older baselines are
  recovered from their tags
- `check-provider-route-matrix.sh` — production route, lifecycle, feature,
  per-feature vocabulary, anchored cross-classification, producer-gap plan-lane
  and reason guards,
  evidence-pending question guards, and activity matrices, plus the
  current-release removal guards against the immutable previous inventory.
  Behind `effigy qa:routes`. Frozen v0.5.4 ledger checks are retired.
- `check-msrv.sh` — unified Rust 1.97.1 floor and current stable checks
- `release-package-set.sh` — release package lists sourced by the package
  metadata and affected-package gates

One-off qualification harnesses kept on purpose: no hosted workflow runs them,
but each still backs a current local claim through the selector named. Run them
with that selector; they are not CI gates.

- `qualify-opencode-http-v2.py` (with its driver test
  `tests/qualify-opencode-http-v2.py`) — exact OpenCode 2.4.5 or 2.4.6 Darwin
  arm64 shipped qualification: `effigy validate:opencode-http-v2-shipped`
- `claude-agent-sdk-selected-flow.py` — Claude Agent SDK selected-flow driver:
  `effigy validate:claude-agent-sdk-selected-flow`
- `validate-claude-agent-sdk-fixtures.py` — schema check of every Claude Agent
  SDK proof fixture: `effigy check:claude-agent-sdk-native-proof-harness`
- `claude-agent-sdk-startup-lookup.mjs` with `tests/claude-agent-sdk-startup-lookup.py`
  and `tests/fixtures/sdk-startup-probes.mjs` — SDK startup-lookup probe and its
  self-test: `effigy validate:claude-agent-sdk-startup-lookup`
- `tests/claude-agent-sdk-trusted-native.py` — driver self-test, compile-checked
  by `effigy check:claude-agent-sdk-trusted-native`
- `tests/research-number-freshness.py` — bounded fake for the research freshness
  check: `effigy qa:docs:research:freshness:test`
