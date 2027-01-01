"""Owned self-test of the clean-checkout receipt and its failure checks."""

import copy
import importlib.util
import json
import shutil
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "trusted", ROOT / "scripts/claude-agent-sdk-trusted-native.py"
)
T = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(T)
D = T.DRAFT


class DraftTests(unittest.TestCase):
    def test_prepared_owned_cases_and_receipt_mutations(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            node = Path(shutil.which("node")).resolve()
            sdk = root / "sdk.mjs"
            fake = ROOT / "scripts/claude-agent-sdk-trusted-draft-fake.mjs"
            sdk.write_text(f"export {{ query }} from {json.dumps(fake.as_uri())};\n")
            (root / "package.json").write_text(
                json.dumps(
                    {"name": "@anthropic-ai/claude-agent-sdk", "version": D.SDK_VERSION}
                )
            )
            (root / "manifest.json").write_text('{"version":"2.1.337"}')
            for scenario in D.PREPARED_CASES:
                receipt = T.case(
                    root,
                    sdk,
                    node,
                    node,
                    scenario,
                    owned_fake=True,
                    version=D.SDK_VERSION,
                    draft_mode="prepared-fake",
                    prepared=True,
                )
                D.assert_prepared(receipt, scenario, "fake")
            for change, diagnostic in (
                (lambda r: r["layoutAfter"].pop("CLAUDE.md"), "link layout"),
                (
                    lambda r: r["workspaceRequests"][0].update(
                        decoySentinels=["AGENTS"]
                    ),
                    "decoy",
                ),
                (
                    lambda r: r.update(
                        scriptedReadPath="/workspace/.claude/fixture.json"
                    ),
                    "canonical",
                ),
                (lambda r: r["nextTurn"]["callbacks"].clear(), "callback sequence"),
                (
                    lambda r: r["files"].update(
                        {"verified-draft": "verified:draft\n" * 2}
                    ),
                    "effect counts",
                ),
                (lambda r: r["transcripts"].append("replay.jsonl"), "prompt replay"),
            ):
                with self.subTest(diagnostic=diagnostic):
                    altered = copy.deepcopy(receipt)
                    change(altered)
                    with self.assertRaisesRegex(ValueError, diagnostic):
                        D.assert_prepared(altered, "trusted-draft", "fake")

    def test_registered_prepared_cases(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            node = Path(shutil.which("node")).resolve()
            sdk = root / "sdk.mjs"
            (root / "manifest.json").write_text('{"version":"2.1.337"}')
            receipts = {}
            for scenario in T.REGISTERED.CASES:
                with self.subTest(scenario=scenario):
                    receipt = T.case(
                        root,
                        sdk,
                        node,
                        node,
                        scenario,
                        owned_fake=True,
                        version=D.SDK_VERSION,
                        draft_mode="registered-fake",
                        prepared=True,
                    )
                    T.REGISTERED.assert_receipt(receipt, scenario, "fake")
                    receipts[scenario] = receipt
            for change, diagnostic in (
                (
                    lambda r: r["workspaceRequests"][0]["tools"].append("Write"),
                    "inventory",
                ),
                (
                    lambda r: r["callbacks"][1].update(dispatchesPending=2),
                    "denied call",
                ),
                (
                    lambda r: r["files"].update({"owned-514-skill-hook": "observed\n"}),
                    "executable configuration",
                ),
            ):
                with self.subTest(diagnostic=diagnostic):
                    altered = copy.deepcopy(receipts["registered-controls"])
                    change(altered)
                    with self.assertRaisesRegex(ValueError, diagnostic):
                        T.REGISTERED.assert_receipt(
                            altered, "registered-controls", "fake"
                        )

    def test_registered_projection_cases(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            node = Path(shutil.which("node")).resolve()
            (root / "manifest.json").write_text('{"version":"2.1.337"}')
            for scenario in T.PROJECTION.CASES:
                with self.subTest(scenario=scenario):
                    receipt = T.case(
                        root,
                        root / "sdk.mjs",
                        node,
                        node,
                        scenario,
                        owned_fake=True,
                        version=D.SDK_VERSION,
                        draft_mode="registered-fake",
                        prepared=True,
                    )
                    self.assertEqual(
                        receipt["driverWaitCode"], 0, receipt["driverStderr"]
                    )
                    T.PROJECTION.assert_receipt(receipt, scenario, "fake", T.REGISTERED)

    def test_registered_receipt_classifies_only_reserved_server_logs(self):
        server = T.REGISTERED.SERVER
        cache = [
            f".cache/claude-cli-nodejs/owned/mcp-logs-{server}/owned.jsonl",
            f"Library/Caches/claude-cli-nodejs/owned/mcp-logs-{server}/owned.jsonl",
        ]
        other = [
            ".claude/projects/owned/session.jsonl",
            ".cache/claude-cli-nodejs/owned/mcp-logs-decoy/owned.jsonl",
        ]
        self.assertEqual(T.REGISTERED.classify_jsonl(cache + other), (other, cache))

    def test_deadline_preserves_partial_evidence(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            result = T.case(
                root,
                root / "absent-sdk.mjs",
                root / "absent-native",
                Path(shutil.which("node")).resolve(),
                "trusted",
                owned_fake=True,
                version=D.SDK_VERSION,
                draft_mode="fake",
                bound=0.001,
            )
            self.assertIn("case deadline", result["failure"])
            self.assertIn("workspaceRequests", result)
            self.assertIsNone(result["files"]["draft.txt"])

    def test_owned_cases_and_receipt_mutations(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            receipts = {}
            for scenario in D.CASES:
                with self.subTest(scenario=scenario):
                    receipt = T.case(
                        root,
                        root / "absent-sdk.mjs",
                        root / "absent-native",
                        Path(shutil.which("node")).resolve(),
                        scenario,
                        owned_fake=True,
                        version=D.SDK_VERSION,
                        draft_mode="fake",
                    )
                    D.assert_receipt(receipt, scenario, "fake")
                    receipts[scenario] = receipt
            for scenario, change, diagnostic in (
                (
                    "trusted",
                    lambda r: [
                        row.update(skillBody=False) for row in r["workspaceRequests"]
                    ],
                    "skill body missing",
                ),
                ("trusted", lambda r: r["callbacks"].pop(), "callback sequence"),
                (
                    "trusted",
                    lambda r: r["turns"][1].update(session="other"),
                    "share a session",
                ),
                (
                    "trusted",
                    lambda r: r["files"].update({"draft.txt": "wrong"}),
                    "bytes differ",
                ),
                (
                    "deny",
                    lambda r: r["callbacks"][0]["pending"].update(
                        {"verified-denied": "early"}
                    ),
                    "preceded callback",
                ),
                (
                    "baseline",
                    lambda r: r["workspaceRequests"][0]["tools"].append("Bash"),
                    "tool exposure",
                ),
            ):
                with self.subTest(scenario=scenario, diagnostic=diagnostic):
                    if scenario in receipts:
                        altered = copy.deepcopy(receipts[scenario])
                        change(altered)
                        with self.assertRaisesRegex(ValueError, diagnostic):
                            D.assert_receipt(altered, scenario, "fake")


if __name__ == "__main__":
    unittest.main()
