"""Test isolated one-prompt-per-query turn isolation with owned fakes and negative mutations."""

import copy
import importlib.util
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


class TurnIsolationTests(unittest.TestCase):
    def test_owned_turn_progress(self):
        with tempfile.TemporaryDirectory(prefix="trusted-turn-progress-") as temp:
            root = Path(temp).resolve()
            row = {
                "sdk": str(root / "absent-sdk"),
                "native": str(root / "absent-native"),
            }
            receipt = T.TURN_ISOLATION.run(
                T.case, root, row, Path(shutil.which("node")), "fake", progress=True
            )
        self.assertNotIn("failure", receipt, receipt.get("failure"))

        gate = next(
            req["firstTextGate"]
            for req in receipt["workspaceRequests"]
            if "firstTextGate" in req
        )
        gate["outcome"] = "timed-out"
        with self.assertRaisesRegex(ValueError, "first visible delta"):
            T.TURN_ISOLATION.assert_turn_progress(receipt, "fake")
        gate["outcome"] = "released"

        events = receipt["events"]
        first_text = next(event for event in events if event["stage"] == "sdk-text")
        with self.assertRaisesRegex(ValueError, "exact chunk order"):
            T.TURN_ISOLATION.assert_turn_progress(
                {**receipt, "events": [*events, first_text]}, "fake"
            )
        pending = next(
            event for event in events if event["stage"] == "awaiting-decision"
        )
        events.remove(pending)
        events.insert(0, pending)
        with self.assertRaisesRegex(ValueError, "ordered stream identity"):
            T.TURN_ISOLATION.assert_turn_progress(receipt, "fake")

    def test_owned_turn_isolation_and_negative_mutations(self):
        with tempfile.TemporaryDirectory(prefix="trusted-turn-isolation-") as temp:
            root = Path(temp).resolve()
            row = {
                "sdk": str(root / "absent-sdk"),
                "native": str(root / "absent-native"),
            }
            receipt = T.TURN_ISOLATION.run(
                T.case, root, row, Path(shutil.which("node")), "fake"
            )
            self.assertFalse(receipt.get("failure"), receipt.get("driverStderr"))

        # Verify negative mutations fail assertions cleanly.
        for label, mutate in (
            (
                "reused-control-port",
                lambda r: r["generations"][1].__setitem__(
                    "controlPort", r["generations"][0]["controlPort"]
                ),
            ),
            (
                "reused-stdio-port",
                lambda r: r["generations"][1].__setitem__(
                    "stdioPort", r["generations"][0]["stdioPort"]
                ),
            ),
            (
                "session-id-drifted",
                lambda r: r["generations"][1].__setitem__("initSessionHash", "0" * 64),
            ),
            (
                "duplicated-prior-context",
                lambda r: next(
                    req
                    for req in r["workspaceRequests"]
                    if req.get("phase") == "revision"
                ).__setitem__("priorDraftPromptCount", 2),
            ),
            (
                "missing-prior-context",
                lambda r: next(
                    req
                    for req in r["workspaceRequests"]
                    if req.get("phase") == "revision"
                ).__setitem__("priorDraftMarkerCount", 0),
            ),
            (
                "stale-gen1-hook-allowed",
                lambda r: r["staleFirstGenChecks"].__setitem__(
                    "staleHookDecision", "allow"
                ),
            ),
            (
                "preannounced-hook-ids-true",
                lambda r: r.__setitem__("preannouncedHookIds", True),
            ),
            (
                "account-continuity-claimed",
                lambda r: r.__setitem__("accountContinuityClaimed", True),
            ),
            (
                "missing-resume-reached-endpoint",
                lambda r: r["workspaceRequests"].append(
                    {"phase": "missing-resume", "tools": [], "ambient": []}
                ),
            ),
            (
                "persistence-not-cleaned",
                lambda r: r["persistence"]["afterCleanup"].__setitem__("fileCount", 1),
            ),
            (
                "mixed-native-provenance",
                lambda r: r.__setitem__("provenance", "original-native"),
            ),
        ):
            with self.subTest(negative=label):
                tampered = copy.deepcopy(receipt)
                mutate(tampered)
                with self.assertRaises(ValueError):
                    T.TURN_ISOLATION.assert_turn_isolation(tampered, "fake")

        # Verify native-mode assertions require native identity, --resume flag, and
        # keep simulatedAdverse separate from original native observations.
        native_base = copy.deepcopy(receipt)
        native_base.update(
            wrapper="official-" + T.TURN_ISOLATION.VERSION,
            provider="original-native",
            provenance="original-native",
        )
        native_base.pop("simulatedAdverse", None)
        for idx, gen in enumerate(native_base["generations"]):
            gen["spawnObserved"] = {
                "resumeFlagForm": "equals" if idx > 0 else None,
                "hasResumeFlag": idx > 0,
            }
        T.TURN_ISOLATION.assert_turn_isolation(native_base, "native")

        for label, mutate in (
            (
                "native-missing-resume-flag",
                lambda r: r["generations"][1]["spawnObserved"].__setitem__(
                    "hasResumeFlag", False
                ),
            ),
            (
                "native-seed-has-resume-flag",
                lambda r: r["generations"][0]["spawnObserved"].__setitem__(
                    "hasResumeFlag", True
                ),
            ),
            (
                "native-contains-simulated-adverse",
                lambda r: r.__setitem__(
                    "simulatedAdverse", {"provenance": "simulated-adverse"}
                ),
            ),
        ):
            with self.subTest(native_negative=label):
                tampered = copy.deepcopy(native_base)
                mutate(tampered)
                with self.assertRaises(ValueError):
                    T.TURN_ISOLATION.assert_turn_isolation(tampered, "native")


if __name__ == "__main__":
    unittest.main()
