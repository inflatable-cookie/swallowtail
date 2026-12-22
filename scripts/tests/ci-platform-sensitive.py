#!/usr/bin/env python3
"""Exercise platform classification and the hosted shell steps without runners."""

import os
import re
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CLASSIFIER = ROOT / "scripts/ci-platform-sensitive.py"
WORKFLOW = ROOT / ".github/workflows/ci.yml"
ACTION = ROOT / ".github/actions/process-nextest/action.yml"


def run(*argv, cwd=None, env=None, check=True):
    return subprocess.run(
        argv, cwd=cwd, env=env, check=check, capture_output=True, text=True
    )


def shell_step(definition, name):
    # Read the actual run block so argument and gate tests follow the hosted
    # scripts. Keep the shell under test independent of a local YAML package.
    step = re.search(
        rf"(?m)^( +)- name: {re.escape(name)}\n"
        r"(?:\1  (?!run:).+\n|\1    .+\n)*"
        r"\1  run: \|\n((?:\1    .*\n)+)",
        definition.read_text(),
    )
    if step is None:
        raise AssertionError(f"Cannot find shell step {name!r} in {definition}")
    script = textwrap.dedent(step[2])
    run("bash", "-n", "-c", script)
    return script


class ClassificationTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="ci-platform-diff-")
        self.addCleanup(scratch.cleanup)
        self.repo = Path(scratch.name) / "repo"
        self.repo.mkdir()
        self.git("init", "-q", "-b", "base")
        self.git("config", "user.email", "ci-platform@example.invalid")
        self.git("config", "user.name", "CI platform fixture")
        self.git("config", "core.hooksPath", "/dev/null")
        self.put("README.md")
        self.base = self.commit()
        self.git("switch", "-q", "-c", "fork-head")

    def git(self, *args):
        return run("git", *args, cwd=self.repo).stdout.strip()

    def put(self, name, content="fixture\n"):
        file = self.repo / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(content)

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-qm", "Test fixture")
        return self.git("rev-parse", "HEAD")

    def detect(self, base, head, cwd=None):
        return run(sys.executable, str(CLASSIFIER), base, head, cwd=cwd or self.repo)

    def classification(self, name, expected, content="fixture\n"):
        self.git("reset", "--hard", self.base)
        self.put(name, content)
        self.assertEqual(self.detect(self.base, self.commit()).stdout.strip(), expected)

    def test_platform_paths(self):
        for name in (
            ".github/workflows/ci.yml",
            ".github/actions/process-nextest/action.yml",
            ".cargo/config.toml",
            ".config/nextest.toml",
            "config/pins.env",
            "Cargo.lock",
            "rust-toolchain.toml",
            "effigy.toml",
            "scripts/run-with-owned-cargo-target.sh",
            "crates/swallowtail-core/Cargo.toml",
            "crates/swallowtail-core/build.rs",
            "crates/swallowtail-host-local/src/trusted_runtime.rs",
            "crates/swallowtail-runtime/src/bounded_teardown.rs",
            "crates/swallowtail-runtime/src/reap_guardian/test_support.rs",
            "crates/swallowtail-runtime/src/session_cleanup.rs",
            "crates/swallowtail-adapter-opencode/src/managed/prepared.rs",
            "crates/swallowtail-adapter-codex/src/process_close.rs",
            "crates/swallowtail-adapter-claude-agent/src/sdk/guardian/cleanup.rs",
            "crates/swallowtail-adapter-claude-agent/sidecar/claude-agent-sdk-sidecar.mjs",
            "crates/swallowtail-adapter-claude-agent/tests/sidecar_asset_support/fake-sdk.mjs",
            "crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-v1/registered-tool-mcp.jsonl",
            "crates/swallowtail-adapter-pi/tests/sidecar_driver/node_wire.rs",
            "crates/swallowtail-adapter-pi/tests/fixtures/pi-sdk-sidecar-v2/sdk.mjs",
            "crates/swallowtail-adapter-codex/tests/fixtures/test helper.dylib",
        ):
            with self.subTest(name=name):
                self.classification(name, "true")

    def test_routine_paths(self):
        for name in (
            "docs/guides/validation-tiers.md",
            "docs/knowledge/contracts/release.md",
            "scripts/README.md",
            "crates/swallowtail-host-local/README.md",
            "crates/swallowtail-adapter-codex/tests/compatibility_corpus/thread.rs",
            "crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-acp-0.113.0/dependencies.json",
            "crates/swallowtail-adapter-pi/tests/integration/main.rs",
            "crates/swallowtail-runtime/src/activity/model.rs",
        ):
            with self.subTest(name=name):
                self.classification(name, "false")

    def test_generic_source_paths_look_at_both_snapshots(self):
        name = "crates/swallowtail-core/src/odd\nname.rs"
        self.put(name, '#[cfg(target_os = "macos")]\nfn marker() {}\n')
        base = self.commit()
        self.put(name, "fn portable() {}\n")
        head = self.commit()
        self.assertEqual(self.detect(base, head).stdout.strip(), "true")
        self.assertEqual(self.detect(self.base, base).stdout.strip(), "true")

    def test_renames_toward_or_away_from_sensitive_paths_and_deletions(self):
        sensitive = self.repo / "crates/swallowtail-host-local/src/fixture.txt"
        routine = self.repo / "routine file.txt"
        self.put(str(sensitive.relative_to(self.repo)))
        original = self.commit()
        sensitive.rename(routine)
        renamed = self.commit()
        self.assertEqual(self.detect(original, renamed).stdout.strip(), "true")
        routine.rename(sensitive)
        restored = self.commit()
        self.assertEqual(self.detect(renamed, restored).stdout.strip(), "true")
        sensitive.unlink()
        self.assertEqual(self.detect(restored, self.commit()).stdout.strip(), "true")

    def test_diverged_base_does_not_add_base_only_paths(self):
        self.put("docs/guide.md")
        fork_head = self.commit()
        self.git("switch", "-q", "base")
        self.put("Cargo.lock")
        new_base = self.commit()
        self.assertEqual(self.detect(new_base, fork_head).stdout.strip(), "false")

    def test_missing_invalid_unrelated_and_shallow_histories_require_macos(self):
        for head in ("f" * 40, "--help", ""):
            self.assertEqual(self.detect(self.base, head).stdout.strip(), "true")
        self.git("switch", "-q", "--orphan", "unrelated")
        self.put("docs/unrelated.md")
        unrelated = self.commit()
        self.assertEqual(self.detect(self.base, unrelated).stdout.strip(), "true")

        clone = self.repo.parent / "shallow"
        run("git", "clone", "-q", "--depth=1", self.repo.as_uri(), str(clone))
        result = self.detect(unrelated, unrelated, cwd=clone)
        self.assertEqual(result.stdout.strip(), "true")
        self.assertIn("incomplete", result.stderr)


class HostedShellTests(unittest.TestCase):
    def test_linux_shards_and_unpartitioned_macos_use_the_same_profile(self):
        shell_step(ACTION, "Build process-spawning test archive")
        script = shell_step(ACTION, "Process-spawning tests")
        with tempfile.TemporaryDirectory(prefix="ci-process-route-") as scratch:
            fixture = Path(scratch)
            (fixture / "scripts").mkdir()
            (fixture / "scripts/run-with-owned-cargo-target.sh").write_text(
                'printf "%s\\n" "$@"\n'
            )
            runner_temp = str(fixture / "runner temp")
            expected = [
                "cargo",
                "nextest",
                "run",
                "--archive-file",
                f"{runner_temp}/process-tests.tar.zst",
                "--profile",
                "ci-process",
            ]
            for shard, partition in (
                ("1", ["--partition", "count:1/2"]),
                ("2", ["--partition", "count:2/2"]),
                ("", []),
            ):
                with self.subTest(shard=shard):
                    result = run(
                        "bash",
                        "-eo",
                        "pipefail",
                        "-c",
                        script,
                        cwd=fixture,
                        env={
                            **os.environ,
                            "RUNNER_TEMP": runner_temp,
                            "PROCESS_SHARD": shard,
                        },
                    )
                    self.assertEqual(result.stdout.splitlines(), expected + partition)

    def test_gate_requires_classification_and_the_expected_result(self):
        shell_step(WORKFLOW, "Classify the PR diff")
        script = shell_step(WORKFLOW, "Require the process test results")
        for event, detector, required, linux, macos, passes in (
            ("pull_request", "success", "false", "success", "skipped", True),
            ("pull_request", "success", "true", "success", "success", True),
            ("pull_request", "success", "true", "success", "skipped", False),
            ("pull_request", "success", "true", "success", "failure", False),
            ("pull_request", "success", "true", "success", "cancelled", False),
            ("pull_request", "success", "false", "success", "success", False),
            ("pull_request", "failure", "false", "success", "success", False),
            ("pull_request", "skipped", "", "success", "success", False),
            ("pull_request", "success", "", "success", "skipped", False),
            ("pull_request", "success", "false", "failure", "skipped", False),
            ("push", "skipped", "", "success", "success", True),
            ("push", "skipped", "", "success", "skipped", False),
            ("workflow_dispatch", "skipped", "", "success", "success", True),
        ):
            with self.subTest(
                event=event,
                detector=detector,
                required=required,
                linux=linux,
                macos=macos,
            ):
                result = run(
                    "bash",
                    "-eo",
                    "pipefail",
                    "-c",
                    script,
                    check=False,
                    env={
                        **os.environ,
                        "EVENT_NAME": event,
                        "DETECTION_RESULT": detector,
                        "MACOS_REQUIRED": required,
                        "LINUX_RESULT": linux,
                        "MACOS_RESULT": macos,
                    },
                )
                self.assertEqual(result.returncode == 0, passes, result.stdout)


if __name__ == "__main__":
    unittest.main()
