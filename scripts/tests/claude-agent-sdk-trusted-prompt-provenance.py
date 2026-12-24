"""Test continuing-query prompt provenance with owned fakes and negative mutations."""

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


class PromptProvenanceTests(unittest.TestCase):
    def test_owned_prompt_provenance_and_negative_mutations(self):
        with tempfile.TemporaryDirectory(prefix="trusted-prompt-provenance-") as temp:
            root = Path(temp).resolve()
            row = {
                "sdk": str(root / "absent-sdk"),
                "native": str(root / "absent-native"),
            }
            receipt = T.PROMPT_PROVENANCE.run(
                T.case, root, row, Path(shutil.which("node")), "fake"
            )
            self.assertFalse(receipt.get("failure"), receipt.get("driverStderr"))

        for label, mutate in (
            (
                "duplicated-prior-context",
                lambda r: next(
                    req
                    for req in r["workspaceRequests"]
                    if req.get("phase") == "prompt-2"
                ).__setitem__("priorProposalPromptCount", 2),
            ),
            (
                "missing-prior-context",
                lambda r: next(
                    req
                    for req in r["workspaceRequests"]
                    if req.get("phase") == "prompt-2"
                ).__setitem__("priorProposalTextCount", 0),
            ),
            (
                "repeated-prior-output",
                lambda r: r["prompts"][1].__setitem__("containsPriorProposal", True),
            ),
            (
                "session-drifted",
                lambda r: r["prompts"][1].__setitem__("sessionHash", "0" * 64),
            ),
            (
                "persistence-created",
                lambda r: r["persistence"].__setitem__("fileCount", 1),
            ),
            (
                "preannounced-hook-ids-true",
                lambda r: r.__setitem__("preannouncedHookIds", True),
            ),
            (
                "active-turn-lookup-true",
                lambda r: r.__setitem__("activeTurnLookup", True),
            ),
            (
                "arrival-order-inference-true",
                lambda r: r.__setitem__("arrivalOrderInference", True),
            ),
            (
                "ambiguous-effect-applied",
                lambda r: r.__setitem__("effectCount", 1),
            ),
            (
                "missing-provenance-hook-allowed",
                lambda r: r["observations"]["preToolUseHooks"][0].__setitem__(
                    "decision", "allow"
                ),
            ),
            (
                "stdio-tools-call-carried-uuid",
                lambda r: r["causalLinkAssessment"].__setitem__(
                    "reachedStdioToolsCall", True
                ),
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
                    T.PROMPT_PROVENANCE.assert_prompt_provenance(tampered, "fake")

        native_base = copy.deepcopy(receipt)
        native_base.update(
            wrapper="official-" + T.PROMPT_PROVENANCE.VERSION,
            provider="original-native",
            provenance="original-native",
            sdkObservationSource=f"official-{T.PROMPT_PROVENANCE.VERSION}-native-2.1.337",
            spawnObserved={
                "hasResumeFlag": False,
                "hasNoSessionPersistenceFlag": True,
            },
            sdkExit={"code": 0, "signal": None},
            declarationInspection={
                "provenance": "frozen-0.3.337-sdk-dts",
                "sdkDtsSha256": T.PROMPT_PROVENANCE.EXPECTED_03337_DTS_SHA256,
                "sdkUserMessageFound": True,
                "sdkUserMessageDeclaresUuid": True,
                "baseHookInputFound": True,
                "baseHookInputDeclaresUserMessageUuid": False,
                "baseHookInputDeclaresPromptId": True,
                "preToolUseHookInputFound": True,
                "preToolUseHookInputDeclaresUuidOrPromptId": False,
                "userPromptSubmitHookInputFound": True,
                "userPromptSubmitHookInputDeclaresUuidOrPromptId": False,
                "canUseToolFound": True,
                "canUseToolOptionsDeclaresPromptId": False,
            },
        )
        native_base.pop("simulatedAdverse", None)
        native_base["causalLinkAssessment"]["hostSuppliedUuidObservedOnNativeStdin"] = (
            True
        )
        native_base["causalLinkAssessment"]["reachedSdkStreamFrames"] = True
        for hook in native_base["observations"]["preToolUseHooks"]:
            hook["observedPromptIdField"] = "prompt_id"
            hook["observedPromptUuidPresent"] = True
            hook["admission"] = "unknown_prompt_uuid"
        native_base["observations"]["stdinUserFrames"] = [
            {
                "phase": "prompt-1",
                "keys": ["message", "parent_tool_use_id", "session_id", "type", "uuid"],
                "hasUuid": True,
                "matchedPromptUuidPaths": [
                    {"path": "uuid", "matchedPrompt": "prompt-1"}
                ],
            },
            {
                "phase": "prompt-2",
                "keys": ["message", "parent_tool_use_id", "session_id", "type", "uuid"],
                "hasUuid": True,
                "matchedPromptUuidPaths": [
                    {"path": "uuid", "matchedPrompt": "prompt-2"}
                ],
            },
        ]
        native_base["observations"]["sdkControlFrames"] = [
            {
                "phase": "prompt-1",
                "subtype": "hook_callback",
                "requestKeys": ["callback_id", "input", "subtype", "tool_use_id"],
                "inputKeys": [
                    "hook_event_name",
                    "session_id",
                    "tool_input",
                    "tool_name",
                    "tool_use_id",
                ],
                "matchedPromptUuidPaths": [],
            },
            {
                "phase": "prompt-2",
                "subtype": "hook_callback",
                "requestKeys": ["callback_id", "input", "subtype", "tool_use_id"],
                "inputKeys": [
                    "hook_event_name",
                    "session_id",
                    "tool_input",
                    "tool_name",
                    "tool_use_id",
                ],
                "matchedPromptUuidPaths": [],
            },
        ]
        T.PROMPT_PROVENANCE.assert_prompt_provenance(native_base, "native")

        for label, mutate in (
            (
                "native-contains-simulated-adverse",
                lambda r: r.__setitem__(
                    "simulatedAdverse", {"provenance": "simulated-adverse"}
                ),
            ),
            (
                "native-used-resume-flag",
                lambda r: r["spawnObserved"].__setitem__("hasResumeFlag", True),
            ),
            (
                "native-missing-no-session-persistence-flag",
                lambda r: r["spawnObserved"].__setitem__(
                    "hasNoSessionPersistenceFlag", False
                ),
            ),
            (
                "native-dropped-stdin-uuid",
                lambda r: r["observations"]["stdinUserFrames"][1].__setitem__(
                    "hasUuid", False
                ),
            ),
            (
                "native-missing-stdin-uuid-flag",
                lambda r: r["causalLinkAssessment"].__setitem__(
                    "hostSuppliedUuidObservedOnNativeStdin", False
                ),
            ),
            (
                "native-missing-hook-callback-frames",
                lambda r: r["observations"].__setitem__("sdkControlFrames", []),
            ),
            (
                "native-missing-declaration-inspection",
                lambda r: r["declarationInspection"].__setitem__(
                    "provenance", "not-available-in-fake"
                ),
            ),
        ):
            with self.subTest(native_negative=label):
                tampered = copy.deepcopy(native_base)
                mutate(tampered)
                with self.assertRaises(ValueError):
                    T.PROMPT_PROVENANCE.assert_prompt_provenance(tampered, "native")


if __name__ == "__main__":
    unittest.main()
