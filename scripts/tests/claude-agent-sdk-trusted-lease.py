"""Test the owned endpoint, gate and stdio host before original jobs."""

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


class LeaseTests(unittest.TestCase):
    def test_owned_projected_session(self):
        last_receipt = None
        for mode in ("fake", "fake-late-stdio", "fake-local-only"):
            with (
                self.subTest(mode=mode),
                tempfile.TemporaryDirectory(prefix="trusted-lease-") as temp,
            ):
                root = Path(temp).resolve()
                row = {
                    "sdk": str(root / "absent-sdk"),
                    "native": str(root / "absent-native"),
                }
                receipt = T.LEASE.run(
                    T.case, root, row, Path(shutil.which("node")), mode
                )
                self.assertNotIn("failure", receipt, receipt)
                last_receipt = receipt

        self.assertIsNotNone(last_receipt)
        for label, mutate in (
            (
                "bearer-disclosed",
                lambda r: r["correlation"]["simulatedVerifier"].__setitem__(
                    "bearerDisclosed", True
                ),
            ),
            (
                "ambiguous-effect",
                lambda r: r["correlation"]["simulatedVerifier"]["cases"][2].__setitem__(
                    "accepted", True
                ),
            ),
            (
                "mixed-provenance",
                lambda r: r["correlation"]["observed"].__setitem__(
                    "provenance", "original-native"
                ),
            ),
            (
                "echoed-hook-id",
                lambda r: r["correlation"]["observed"]["stdioFrames"][0].update(
                    {
                        "carrierMatchesHookToolUseId": True,
                        "matchedHookPaths": ["_meta.toolUseId"],
                        "hasHostVerifiableCarrierIdentity": True,
                    }
                ),
            ),
            (
                "carrier-list-non-empty",
                lambda r: r["correlation"]["syntheticVsCarrier"].__setitem__(
                    "independentlyVerifiedCarrier", ["_meta.requestId"]
                ),
            ),
            (
                "inconsistent-hook-transform",
                lambda r: r["correlation"]["observed"][
                    "hookTransformAssessment"
                ].update(
                    {
                        "outcome": "not_forwarded_or_refused",
                        "preservesProductSchema": False,
                        "observed": {
                            "reachedStdio": False,
                            "extraKeyPresent": False,
                            "probeNonceMatched": False,
                            "violatedStrictSchema": False,
                        },
                    }
                ),
            ),
        ):
            with self.subTest(negative=label):
                tampered = copy.deepcopy(last_receipt)
                mutate(tampered)
                with self.assertRaises(ValueError):
                    T.LEASE.assert_lease(tampered, "fake")

        # Verify native-mode correlation assertions pin observed 2.1.337
        # _meta.claudecode/toolUseId and updatedInput behavior and remain falsifiable.
        native_base = copy.deepcopy(last_receipt)
        native_base["correlation"]["observed"]["provenance"] = "original-native"
        native_base["correlation"]["observed"]["rawIdenticalTurnsAmbiguous"] = False
        native_base["correlation"]["syntheticVsCarrier"][
            "independentlyVerifiedCarrier"
        ] = ["_meta.claudecode/toolUseId"]
        for frame in native_base["correlation"]["observed"]["stdioFrames"]:
            frame.update(
                {
                    "carrierMatchesHookToolUseId": True,
                    "matchedHookPaths": ["_meta.claudecode/toolUseId"],
                    "hasHostVerifiableCarrierIdentity": True,
                }
            )
        for request in native_base["workspaceRequests"]:
            if request.get("phase") == "correlation-1" and request.get("result"):
                request["result"]["payload"] = {
                    "reason": "unverified_native_meta_probe"
                }
            if request.get("phase") == "correlation-2" and "corr-raw-2" in request.get(
                "results", {}
            ):
                request["results"]["corr-raw-2"]["payload"] = {
                    "reason": "unverified_native_meta_probe"
                }
        native_base["correlation"]["observed"]["sdkControlFrames"] = [
            {
                "phase": "correlation-1",
                "subtype": "hook_callback",
                "hasRequestId": True,
                "requestKeys": ["callback_id", "input", "subtype", "tool_use_id"],
                "hasMcpRpcId": False,
            },
            {
                "phase": "correlation-2",
                "subtype": "hook_callback",
                "hasRequestId": True,
                "requestKeys": ["callback_id", "input", "subtype", "tool_use_id"],
                "hasMcpRpcId": False,
            },
            {
                "phase": "correlation-2",
                "subtype": "hook_callback",
                "hasRequestId": True,
                "requestKeys": ["callback_id", "input", "subtype", "tool_use_id"],
                "hasMcpRpcId": False,
            },
        ]

        def need(condition, message):
            if not condition:
                raise ValueError(message)

        T.LEASE.assert_correlation(native_base, "native", need)

        for label, mutate in (
            (
                "native-missing-meta-tool-use-id",
                lambda r: r["correlation"]["observed"]["stdioFrames"][0].update(
                    {
                        "carrierMatchesHookToolUseId": False,
                        "matchedHookPaths": [],
                        "hasHostVerifiableCarrierIdentity": False,
                    }
                ),
            ),
            (
                "native-wrong-meta-key",
                lambda r: r["correlation"]["observed"]["stdioFrames"][0].__setitem__(
                    "matchedHookPaths", ["_meta.otherKey"]
                ),
            ),
            (
                "native-echoed-sdk-request-id",
                lambda r: r["correlation"]["observed"]["stdioFrames"][0].update(
                    {
                        "carrierMatchesSdkRequestId": True,
                        "matchedSdkRequestPaths": ["_meta.requestId"],
                    }
                ),
            ),
            (
                "native-dropped-updated-input",
                lambda r: r["correlation"]["observed"][
                    "hookTransformAssessment"
                ].update(
                    {
                        "outcome": "not_forwarded_or_refused",
                        "preservesProductSchema": None,
                        "observed": {
                            "reachedStdio": False,
                            "extraKeyPresent": False,
                            "probeNonceMatched": False,
                            "violatedStrictSchema": False,
                        },
                    }
                ),
            ),
        ):
            with self.subTest(native_negative=label):
                tampered = copy.deepcopy(native_base)
                mutate(tampered)
                with self.assertRaises(ValueError):
                    T.LEASE.assert_correlation(tampered, "native", need)


if __name__ == "__main__":
    unittest.main()
