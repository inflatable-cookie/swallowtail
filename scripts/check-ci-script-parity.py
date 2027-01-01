#!/usr/bin/env python3
"""Check that the scripts CI calls match the scripts Effigy selectors call.

A script counts as called when a hosted workflow run step or an effigy.toml
task command names its path. Path-filter entries in workflows are not calls.
Every difference must be listed here with a reason, and a listed entry that
no longer differs fails too, so the lists cannot go stale quietly.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = ROOT / ".github" / "workflows"
ACTIONS = ROOT / ".github" / "actions"
MANIFEST = ROOT / "effigy.toml"
SCRIPT_PATH = re.compile(r"scripts/[A-Za-z0-9_./-]+\.(?:sh|py|mjs)\b")
TASK_METADATA = re.compile(r"^\s*(?:description|group|visibility|platform)\s*=")
PATH_FILTER_ITEM = re.compile(r"^\s*-\s*['\"]")

# Scripts only CI calls. Empty today: every hosted script call is also an
# Effigy call.
CI_ONLY: dict[str, str] = {}

# Scripts only Effigy selectors call, with the reason CI does not call them
# directly. Most reach hosted CI through an effigy selector or are local gates.
EFFIGY_ONLY: dict[str, str] = {
    "scripts/canonical_main_authority.py": (
        "compile-only selector; check-research-number-collision.py imports it "
        "and CI runs that script"
    ),
    "scripts/check-editorconfig-format.py": (
        "text-layout check behind check:format:claude-agent-sdk-startup-lookup; "
        "no hosted job runs that format selector"
    ),
    "scripts/check-msrv.sh": (
        "local MSRV toolchain gate (package:msrv); the hosted rust-floor jobs "
        "call cargo +toolchain directly"
    ),
    "scripts/check-nextest-filters.py": (
        "local self-test behind validate:selectors:test; no hosted job runs "
        "Effigy test predicates"
    ),
    "scripts/check-python-format.sh": (
        "local pinned-Ruff format helper behind check:python-format; no hosted "
        "job checks Python format"
    ),
    "scripts/check-release-floor.sh": (
        "local release-floor gate (package:release-floor); the hosted rust-floor "
        "jobs call cargo +toolchain directly"
    ),
    "scripts/check-script-lint.sh": (
        "driver for the lint:* selectors; CI reaches it through effigy lint:scripts"
    ),
    "scripts/claude-agent-sdk-selected-flow.py": (
        "one-off Claude Agent SDK selected-flow harness behind "
        "validate:claude-agent-sdk-selected-flow; no workflow runs it"
    ),
    "scripts/claude-agent-sdk-startup-lookup.mjs": (
        "SDK startup-lookup probe behind check:claude-agent-sdk-startup-lookup; "
        "no workflow runs it"
    ),
    "scripts/claude-agent-sdk-trusted-lease-approval-cases.mjs": (
        "Owned-fake lease approval cases reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-lease-approval.mjs": (
        "Leased-checkout approval fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-lease-cli.mjs": (
        "Leased-checkout fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-lease-host.mjs": (
        "Leased-checkout fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-lease-proof.mjs": (
        "Leased-checkout fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-lease-reference.mjs": (
        "Leased-checkout fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-lease-stdio.mjs": (
        "Leased-checkout fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-lease.py": (
        "Leased-checkout fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/tests/claude-agent-sdk-trusted-lease.py": (
        "Leased-checkout fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-turn-isolation-adverse.mjs": (
        "Owned-fake turn-isolation adverse cases reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-turn-isolation-approval.mjs": (
        "Turn-isolation approval fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-turn-isolation-host.mjs": (
        "Turn-isolation host fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-turn-progress.mjs": (
        "Private display projection reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-turn-isolation-proof.mjs": (
        "Turn-isolation proof driver reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-turn-isolation.py": (
        "Turn-isolation fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/tests/claude-agent-sdk-trusted-turn-isolation.py": (
        "Turn-isolation fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-prompt-provenance-adverse.mjs": (
        "Owned-fake prompt-provenance adverse cases reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-prompt-provenance-approval.mjs": (
        "Prompt-provenance approval fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-prompt-provenance-host.mjs": (
        "Prompt-provenance host fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-prompt-provenance-proof.mjs": (
        "Prompt-provenance proof driver reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-prompt-provenance.py": (
        "Prompt-provenance fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/tests/claude-agent-sdk-trusted-prompt-provenance.py": (
        "Prompt-provenance fixture reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-draft.py": (
        "Trusted draft endpoint reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-draft-proof.mjs": (
        "Trusted draft query reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-draft-fake.mjs": (
        "Trusted draft stand-in reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/tests/claude-agent-sdk-trusted-draft.py": (
        "Trusted draft fixture test reached through validate:claude-agent-sdk-trusted-native."
    ),
    "scripts/claude-agent-sdk-trusted-boundary-fake.mjs": (
        "trusted-boundary fixture reached through validate:claude-agent-sdk-"
        "trusted-native, which the SDK240 workflow calls"
    ),
    "scripts/claude-agent-sdk-trusted-boundary-fixture.mjs": (
        "trusted-boundary fixture reached through validate:claude-agent-sdk-"
        "trusted-native, which the SDK240 workflow calls"
    ),
    "scripts/claude-agent-sdk-trusted-boundary-gate.mjs": (
        "trusted-boundary fixture reached through validate:claude-agent-sdk-"
        "trusted-native, which the SDK240 workflow calls"
    ),
    "scripts/claude-agent-sdk-trusted-boundary-projection.mjs": (
        "trusted-boundary fixture reached through validate:claude-agent-sdk-"
        "trusted-native, which the SDK240 workflow calls"
    ),
    "scripts/claude-agent-sdk-trusted-boundary-proof.mjs": (
        "trusted-boundary fixture reached through validate:claude-agent-sdk-"
        "trusted-native, which the SDK240 workflow calls"
    ),
    "scripts/claude-agent-sdk-trusted-boundary.py": (
        "trusted-boundary fixture reached through validate:claude-agent-sdk-"
        "trusted-native, which the SDK240 workflow calls"
    ),
    "scripts/claude-agent-sdk-trusted-case.mjs": (
        "trusted-native sidecar case reached through validate:claude-agent-sdk-"
        "trusted-native, which the SDK240 workflow calls"
    ),
    "scripts/claude-agent-sdk-trusted-mcp.mjs": (
        "trusted-native MCP sidecar reached through validate:claude-agent-sdk-"
        "trusted-native, which the SDK240 workflow calls"
    ),
    "scripts/claude-agent-sdk-trusted-native.py": (
        "trusted-native driver reached through validate:claude-agent-sdk-"
        "trusted-native, which the SDK240 workflow calls"
    ),
    "scripts/claude-agent-sdk-trusted-policy-fake.mjs": (
        "effective-policy stand-in reached through validate:claude-agent-sdk-trusted-native"
    ),
    "scripts/claude-agent-sdk-trusted-policy-proof.mjs": (
        "effective-policy probe reached through validate:claude-agent-sdk-trusted-native"
    ),
    "scripts/claude-agent-sdk-trusted-policy.py": (
        "effective-policy fixture reached through validate:claude-agent-sdk-trusted-native"
    ),
    "scripts/claude-agent-sdk-trusted-registered-fake.mjs": (
        "registered draft fake reached through validate:claude-agent-sdk-trusted-native"
    ),
    "scripts/claude-agent-sdk-trusted-registered-projection.mjs": (
        "projection builder and verifier reached through validate:claude-agent-sdk-trusted-native"
    ),
    "scripts/claude-agent-sdk-trusted-registered-projection.py": (
        "registered projection fixtures reached through validate:claude-agent-sdk-trusted-native"
    ),
    "scripts/claude-agent-sdk-trusted-registered-wrapper.mjs": (
        "registered draft fixture wrapper reached through validate:claude-agent-sdk-trusted-native"
    ),
    "scripts/claude-agent-sdk-trusted-registered.py": (
        "registered draft fixture reached through validate:claude-agent-sdk-trusted-native"
    ),
    "scripts/claude-agent-sdk-trusted-sidecar.mjs": (
        "trusted-native sidecar reached through validate:claude-agent-sdk-"
        "trusted-native, which the SDK240 workflow calls"
    ),
    "scripts/claude-agent-sdk-trusted-workspace-fake-peer.mjs": (
        "trusted-workspace fake stdio peer reached through validate:claude-"
        "agent-sdk-trusted-native and syntax-checked by check:claude-agent-sdk-"
        "trusted-native"
    ),
    "scripts/claude-agent-sdk-trusted-workspace-fixture.mjs": (
        "trusted-workspace fixture helper reached through validate:claude-"
        "agent-sdk-trusted-native and syntax-checked by check:claude-agent-sdk-"
        "trusted-native"
    ),
    "scripts/claude-agent-sdk-trusted-workspace-proof.mjs": (
        "trusted-workspace proof module reached through validate:claude-agent-"
        "sdk-trusted-native and syntax-checked by check:claude-agent-sdk-"
        "trusted-native"
    ),
    "scripts/claude-agent-sdk-trusted-workspace-wrapper.mjs": (
        "trusted-workspace wrapper verifier reached through validate:claude-"
        "agent-sdk-trusted-native and syntax-checked by check:claude-agent-sdk-"
        "trusted-native"
    ),
    "scripts/ensure-pinned-node.sh": (
        "test-environment wrapper behind test:rust and the Node currentness "
        "selectors; hosted jobs install Node with setup-node"
    ),
    "scripts/ensure-pinned-ruff.sh": (
        "local pinned-Ruff venv provisioner behind lint:python; hosted CI "
        "installs the same pin in its runner venv"
    ),
    "scripts/format-packages.sh": (
        "local per-package format selector (format:package); hosted jobs run "
        "cargo fmt --all"
    ),
    "scripts/install-git-hooks.sh": (
        "bootstrap for hooks:install; a local setup step, not a gate"
    ),
    "scripts/oxide-rust.sh": (
        "the Oxide helper every local Cargo selector routes through; hosted "
        "runners use plain Cargo by design"
    ),
    "scripts/qualify-opencode-http-v2.py": (
        "one-off OpenCode HTTP shipped qualification (validate:opencode-http-v2-"
        "shipped); no workflow runs it"
    ),
    "scripts/run-claude-agent-sdk-trusted-native.sh": (
        "local entry for validate:claude-agent-sdk-trusted-native; the SDK240 "
        "workflow calls that selector, not this wrapper"
    ),
    "scripts/run-stress.sh": (
        "fail-closed Nextest stress wrapper behind test:stress; hosted CI "
        "runs whole suites without it"
    ),
    "scripts/tests/claude-agent-sdk-startup-lookup.py": (
        "self-test behind validate:claude-agent-sdk-startup-lookup; no workflow runs it"
    ),
    "scripts/tests/claude-agent-sdk-trusted-boundary-projection.mjs": (
        "trusted-boundary fixture reached through validate:claude-agent-sdk-"
        "trusted-native, which the SDK240 workflow calls"
    ),
    "scripts/tests/claude-agent-sdk-trusted-boundary.py": (
        "trusted-boundary fixture reached through validate:claude-agent-sdk-"
        "trusted-native, which the SDK240 workflow calls"
    ),
    "scripts/tests/claude-agent-sdk-trusted-policy.py": (
        "effective-policy fixture test reached through validate:claude-agent-sdk-trusted-native"
    ),
    "scripts/tests/claude-agent-sdk-trusted-native.py": (
        "compile-checked by check:claude-agent-sdk-trusted-native; no workflow runs it"
    ),
    "scripts/tests/consumer-proof-scratch.sh": (
        "hermetic scratch-default and override fixture behind qa:docs; no workflow "
        "names the fixture directly"
    ),
    "scripts/tests/fixtures/sdk-startup-probes.mjs": (
        "fixture for the SDK startup-lookup self-test; no workflow runs it"
    ),
    "scripts/tests/pinned-ruff.sh": (
        "hermetic pinned-Ruff bootstrap self-test behind validate:selectors:test; "
        "no workflow runs it"
    ),
    "scripts/tests/source-consumer-isolation.sh": (
        "hermetic Cargo-home isolation fixture for the source consumer proof, "
        "behind validate:selectors:test; no workflow runs it"
    ),
    "scripts/tests/provider-route-matrix-vocabulary.py": (
        "route vocabulary regression fixture behind qa:routes; no workflow runs it"
    ),
    "scripts/tests/qualify-opencode-http-v2.py": (
        "hermetic driver test behind validate:opencode-http-v2-driver; no workflow runs it"
    ),
    "scripts/tests/research-number-freshness.py": (
        "freshness self-test behind qa:docs:research:freshness:test; the hosted "
        "research job runs only the collision suite"
    ),
    "scripts/validate-claude-agent-sdk-fixtures.py": (
        "fixture validator behind check:claude-agent-sdk-native-proof-harness; "
        "no workflow runs it"
    ),
    "scripts/validate-focused-packages.sh": (
        "local milestone proof behind validate:focused; hosted jobs run whole "
        "packages without it"
    ),
    "scripts/verify-affected-packages.sh": (
        "local package-archive gate (package:verify-affected)"
    ),
    "scripts/verify-consumers.sh": (
        "local-only consumer proof (proof:consumers) against pinned downstream revisions"
    ),
    "scripts/verify-lease-api-fixture.sh": (
        "local lease API fixture check (check:lease-api-fixture)"
    ),
}


def script_references(lines, skip):
    found = set()
    for line in lines:
        if line.lstrip().startswith("#") or skip(line):
            continue
        found.update(SCRIPT_PATH.findall(line))
    return found


def workflow_references():
    found = set()
    definitions = [*WORKFLOWS.glob("*.yml"), *ACTIONS.glob("*/action.yml")]
    for path in sorted(definitions):
        found |= script_references(
            path.read_text(encoding="utf-8").splitlines(),
            lambda line: bool(PATH_FILTER_ITEM.match(line)),
        )
    return found


def effigy_references():
    return script_references(
        MANIFEST.read_text(encoding="utf-8").splitlines(),
        lambda line: bool(TASK_METADATA.match(line)),
    )


def main() -> int:
    ci = workflow_references()
    effigy = effigy_references()
    problems = []

    missing = sorted(path for path in ci | effigy if not (ROOT / path).is_file())
    if missing:
        problems.append(f"references a script that does not exist: {missing}")

    ci_only = ci - effigy
    effigy_only = effigy - ci
    unlisted_ci = sorted(ci_only - CI_ONLY.keys())
    unlisted_effigy = sorted(effigy_only - EFFIGY_ONLY.keys())
    if unlisted_ci:
        problems.append(
            f"CI calls scripts no Effigy selector calls, unlisted: {unlisted_ci}"
        )
    if unlisted_effigy:
        problems.append(
            "Effigy selectors call scripts CI does not call, unlisted (add a "
            f"reason to EFFIGY_ONLY): {unlisted_effigy}"
        )
    stale = sorted((CI_ONLY.keys() - ci_only) | (EFFIGY_ONLY.keys() - effigy_only))
    if stale:
        problems.append(
            f"listed differences that no longer differ (remove them): {stale}"
        )

    if problems:
        for problem in problems:
            print(f"ci-effigy script parity failed: {problem}", file=sys.stderr)
        return 1

    print(
        "ci-effigy script parity passed: "
        f"{len(ci)} CI scripts, {len(effigy)} Effigy scripts, "
        f"{len(effigy_only)} Effigy-only scripts listed with reasons"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
