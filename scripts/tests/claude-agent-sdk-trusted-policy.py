"""Owned self-test of the effective-policy receipt and its failure checks."""

import copy
import importlib.util
import shutil
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "trusted", ROOT / "scripts/claude-agent-sdk-trusted-native.py"
)
T = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(T)
P = T.POLICY


class PolicyTests(unittest.TestCase):
    def test_owned_cases_and_receipt_mutations(self):
        with tempfile.TemporaryDirectory() as temp:
            base = Path(temp).resolve()
            node = Path(shutil.which("node")).resolve()
            row = {"sdk": base / "absent-sdk.mjs", "native": base / "absent-native"}
            receipts = {}
            for scenario in P.CASES:
                with self.subTest(scenario=scenario):
                    receipt = P.run(T, base, row, node, scenario, "fake")
                    P.assert_receipt(receipt, scenario, "fake")
                    receipts[scenario] = receipt
            for scenario, change, diagnostic in (
                (
                    "admin-absent",
                    lambda r: r["effects"].update({"project-hook": 1}),
                    "effects differ",
                ),
                (
                    "admin-present",
                    lambda r: r["effects"].clear(),
                    "effects differ",
                ),
                (
                    "admin-absent",
                    lambda r: r["callbacks"].append("Skill"),
                    "policy probe",
                ),
                (
                    "admin-absent",
                    lambda r: P.phase(r, "native-hooks").pop("value"),
                    "answer missing",
                ),
                (
                    "first-party-controlled",
                    lambda r: P.phase(r, "native-hooks")["effects"].clear(),
                    "followed the first policy answer",
                ),
                (
                    "admin-late",
                    lambda r: P.phase(r, "late-hooks")["value"]["policy"].update(
                        managedOnly=True
                    ),
                    "later administrator source",
                ),
                (
                    "remote-unreachable",
                    lambda r: P.phase(r, "client-resolver")["value"]["sources"][1][
                        "keys"
                    ].append("hooks"),
                    "client resolver",
                ),
                (
                    "admin-absent",
                    lambda r: r["native"].pop("exit"),
                    "lifetime",
                ),
            ):
                with self.subTest(scenario=scenario, diagnostic=diagnostic):
                    altered = copy.deepcopy(receipts[scenario])
                    change(altered)
                    with self.assertRaisesRegex(ValueError, diagnostic):
                        P.assert_receipt(altered, scenario, "fake")

    def test_original_requires_hosted_workflow_before_any_write(self):
        with tempfile.TemporaryDirectory() as temp:
            base = Path(temp).resolve()
            # The self-test also runs on the hosted runner it must distinguish.
            with (
                mock.patch.dict("os.environ", RUNNER_ENVIRONMENT="self-hosted"),
                self.assertRaisesRegex(ValueError, "disposable GitHub workflow"),
            ):
                P.run(T, base, {}, Path("node"), "admin-present", "native")
            self.assertEqual(list(base.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
