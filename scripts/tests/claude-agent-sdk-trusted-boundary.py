"""Owned self-test for the trusted-boundary fixture; no vendor runs."""

import copy
import importlib.util
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "trusted", ROOT / "scripts/claude-agent-sdk-trusted-native.py"
)
T = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(T)
B = T.BOUNDARY
NODE = Path(shutil.which("node"))


def run(root, scenario, mutation=None):
    return T.case(
        root,
        root / "absent-sdk.mjs",
        root / "absent-native",
        NODE,
        scenario,
        boundary_mode="fake",
        boundary_mutation=mutation,
    )


class BoundaryTests(unittest.TestCase):
    def test_modules_parse(self):
        scripts = sorted((ROOT / "scripts").glob("**/*sdk-trusted-boundary*.mjs"))
        self.assertEqual(len(scripts), 6)
        for script in scripts:
            subprocess.run([str(NODE), "--check", str(script)], check=True)

    def test_projection_and_gate_refusals(self):
        script = "scripts/tests/claude-agent-sdk-trusted-boundary-projection.mjs"
        subprocess.run([str(NODE), str(ROOT / script)], check=True, timeout=60)

    def test_owned_cases_reach_the_endpoint(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            for scenario in B.CASES:
                with self.subTest(scenario=scenario):
                    B.assert_boundary(run(root, scenario), scenario, "fake")

    def test_misbehaving_peer_is_refused(self):
        for mutation, scenario, expected in (
            ("ignore-hooks", "deny", "outside its projection"),
            ("ignore-hooks", "gate-failure", "outside its projection"),
            ("ignore-callback", "deny", "one host decision"),
            ("leak-parent", "allow", "outside its projection"),
            ("leak-tools", "restricted", "restricted launch exposed: advertised"),
            ("leak-settings", "restricted", "restricted launch exposed: .*effects"),
        ):
            with (
                self.subTest(mutation=mutation, scenario=scenario),
                tempfile.TemporaryDirectory() as temporary,
            ):
                result = run(Path(temporary).resolve(), scenario, mutation)
                with self.assertRaisesRegex(ValueError, expected):
                    B.assert_boundary(result, scenario, "fake")

    def test_receipt_mutations_are_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            result = run(Path(temporary).resolve(), "allow")

        def refused(expected, change, mode="fake"):
            changed = copy.deepcopy(result)
            change(changed)
            with self.assertRaisesRegex(ValueError, expected):
                B.assert_boundary(changed, "allow", mode)

        refused("artifact identity", lambda r: None, "native")
        refused("driver failed", lambda r: r.update(returncode=1))
        refused("owned endpoint", lambda r: r.update(workspaceRequests=[]))
        refused("source project", lambda r: r["boundary"].update(sourceUnchanged=False))
        refused(
            "preceded its host decision",
            lambda r: r["boundary"]["callbacks"][0].update(effectWhilePending=True),
        )
        refused(
            "one host decision",
            lambda r: r["boundary"].update(marker="approved\napproved\n"),
        )
        refused(
            "ambient executable",
            lambda r: r["boundary"].update(effects=["project-hook"]),
        )
        refused(
            "loaded instructions outside",
            lambda r: r["boundary"].update(instructionsLoaded=["../CLAUDE.md"]),
        )
        refused("callbacks=", lambda r: r["boundary"]["callbacks"].pop())

        original = copy.deepcopy(result)
        original.update(wrapper="official-0.3.337", provider="original-native")
        with self.assertRaisesRegex(ValueError, "did not exit cleanly"):
            B.assert_boundary(original, "allow", "native")

    def test_restricted_receipt_requires_an_empty_inventory(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            result = run(root, "restricted")
            # The hostile inputs were in the launch directory, not filtered out.
            launched = root / "boundary-fake-restricted/project"
            for name in (".claude/settings.json", ".mcp.json", "CLAUDE.md"):
                self.assertTrue((launched / name).exists(), name)
        self.assertEqual(result["boundary"]["cwd"], "project")
        B.assert_boundary(copy.deepcopy(result), "restricted", "fake")
        for change, expected in (
            (
                lambda r: r["workspaceRequests"][0].update(
                    tools=["UnexpectedFixtureTool"]
                ),
                "exposed: advertised",
            ),
            (
                lambda r: r["boundary"].update(effects=["project-hook"]),
                "exposed: effects",
            ),
            (
                lambda r: r["boundary"].update(marker="approved\n"),
                "exposed: marker",
            ),
            (
                lambda r: r["boundary"].update(cwd="projection"),
                "wrong directory",
            ),
        ):
            changed = copy.deepcopy(result)
            change(changed)
            with self.assertRaisesRegex(ValueError, expected):
                B.assert_boundary(changed, "restricted", "fake")

    def test_candidate_rules_survive_a_relaxed_table(self):
        leaked = {**B.EXPECTED["deny"], "visible": ["outsideSecret"]}
        with self.assertRaisesRegex(ValueError, "outside its projection"):
            B.assert_candidate(leaked, "deny")
        for scenario, role in B.ROLES.items():
            if role == "candidate":
                B.assert_candidate(B.EXPECTED[scenario], scenario)

    def test_originals_are_refused_outside_the_workflow(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            result = subprocess.run(
                [
                    str(NODE),
                    str(ROOT / "scripts/claude-agent-sdk-trusted-boundary-proof.mjs"),
                    str(root / "original"),
                    "allow",
                    str(root / "absent-sdk.mjs"),
                    str(root / "absent-native"),
                ],
                env={"PATH": os.environ["PATH"]},
                capture_output=True,
                text=True,
                timeout=5,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("requires the disposable GitHub workflow", result.stderr)
            self.assertFalse((root / "original").exists())
            if os.environ.get("GITHUB_ACTIONS") != "true":
                with self.assertRaisesRegex(ValueError, "disposable GitHub workflow"):
                    T.case(root, root, root, NODE, "allow", boundary_mode="native")

    def test_target_pair_preserves_the_frozen_boundary_identity(self):
        row = T.boundary_artifact()
        self.assertEqual(
            (row["sdk_version"], row["native_version"]), (B.SDK_VERSION, "2.1.337")
        )
        self.assertNotIn(row, T.qualification_plan(T.CURRENT_SCOPE)["artifacts"])
        self.assertEqual(T.qualification_cases(T.CURRENT_SCOPE, B.SDK_VERSION), [])


if __name__ == "__main__":
    unittest.main()
