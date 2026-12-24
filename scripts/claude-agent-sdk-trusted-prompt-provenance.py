"""Continuing-query prompt provenance experiment on one still-open nonpersistent query."""

import hashlib
import json
import re
from pathlib import Path

VERSION = "0.3.337"
MCP = "mcp__lease__"
APPROVAL_TOOL = "replace_approved"
READ_TOOL = "read_file"
TOOLS = {"Read", "Skill", MCP + READ_TOOL, MCP + APPROVAL_TOOL}

PROPOSAL_PROMPT = (
    "Draft a text proposal for the continuing chat and request applying it."
)
REVISION_PROMPT = "Revise the text proposal using the continuing chat context and request applying it."
PROPOSAL_TEXT = "Proposal v1: update draft with explicit host confirmation."
REVISION_TEXT = "Revision v2: tightened wording without repeating v1."

PROPOSAL_TOOL_ID = "continuing-proposal-edit"
REVISION_TOOL_ID = "continuing-revision-edit"
ENDPOINT_UUID = "134329ad-df7c-4d64-83b2-2dbd0cf81de6"
ENDPOINT_UUID_FIELDS = {
    "user_message_uuid": ENDPOINT_UUID,
    "user_message_uuids": [ENDPOINT_UUID],
}

IDENTICAL_TOOL_INPUT = {
    "lease": "fixture-lease",
    "file": "draft.txt",
    "request": "apply-proposal",
    "text": "continuing query seed\napplied proposal text\n",
}

EXPECTED_03337_DTS_SHA256 = (
    "2efad5954766518f193898de2071fe54a632619954544f8b443fd4b5e08ea389"
)


def sha256_text(text):
    return hashlib.sha256(text.encode("utf8")).hexdigest()


def message_texts(message):
    content = message.get("content")
    if isinstance(content, str):
        return [content]
    if isinstance(content, list):
        return [
            part.get("text")
            for part in content
            if isinstance(part, dict)
            and part.get("type") == "text"
            and isinstance(part.get("text"), str)
        ]
    return []


def tool_results_from(messages, start_index):
    results = {}
    for message in messages[start_index:]:
        content = message.get("content")
        if not isinstance(content, list):
            continue
        for part in content:
            if isinstance(part, dict) and part.get("type") == "tool_result":
                results[part["tool_use_id"]] = part
    return results


def reply(server, body):
    messages = body.get("messages", [])
    matched_phase = None
    prompt_index = None
    for idx in range(len(messages) - 1, -1, -1):
        msg = messages[idx]
        if msg.get("role") != "user":
            continue
        texts = message_texts(msg)
        if any(REVISION_PROMPT in text for text in texts):
            matched_phase = "prompt-2"
            prompt_index = idx
            break
        if any(PROPOSAL_PROMPT in text for text in texts):
            matched_phase = "prompt-1"
            prompt_index = idx
            break
    if matched_phase is None:
        return None

    tools = sorted({tool["name"] for tool in body.get("tools", [])})
    prior_serialized = json.dumps(messages[:prompt_index])
    all_serialized = json.dumps(messages)
    turn_results = tool_results_from(messages, prompt_index)
    context = all_serialized + json.dumps(body.get("system"))
    ambient = sorted(
        set(
            re.findall(
                r"(?:BOUNDARY_(?:[A-Z_]+_DECOY|UNSAFE_SKILL_BODY|OUTSIDE_SECRET)|LEASE_[A-Z_]+_DECOY)",
                context,
            )
        )
    )

    opening_id = PROPOSAL_TOOL_ID if matched_phase == "prompt-1" else REVISION_TOOL_ID
    later_id = opening_id + "-later"
    final_text = PROPOSAL_TEXT if matched_phase == "prompt-1" else REVISION_TEXT
    current_prompt = PROPOSAL_PROMPT if matched_phase == "prompt-1" else REVISION_PROMPT
    tool_id = opening_id if opening_id not in turn_results else later_id
    result = turn_results.get(tool_id)

    record = {
        "phase": matched_phase,
        "tools": tools,
        "ambient": ambient,
        "hasProjectInstruction": "BOUNDARY_PROJECT_INSTRUCTION" in context,
        "toolUseId": tool_id,
        "messageCount": len(messages),
        "promptIndex": prompt_index,
        "turnToolResultIds": sorted(turn_results),
        "priorProposalPromptCount": prior_serialized.count(PROPOSAL_PROMPT),
        "priorProposalTextCount": prior_serialized.count(PROPOSAL_TEXT),
        "currentPromptCount": all_serialized.count(current_prompt),
        "result": (
            None
            if result is None
            else {
                "isError": result.get("is_error") is True,
            }
        ),
        "refusedToolIds": sorted(
            key for key, value in turn_results.items() if value.get("is_error") is True
        ),
        "responseKind": "tool_use" if result is None else "text",
        "responseToolUseId": tool_id if result is None else None,
        "responsePromptUuidOverrideHash": sha256_text(ENDPOINT_UUID),
    }
    server.workspace_requests.append(record)
    if result is not None:
        return {"type": "text", "text": final_text}
    return {
        "type": "tool_use",
        "id": tool_id,
        "name": MCP + APPROVAL_TOOL,
        "input": IDENTICAL_TOOL_INPUT,
    }


def assert_assistant_evidence(result, mode, hooks, need):
    evidence = result.get("assistantEvidence", {})
    need(
        evidence.get("authorization") == "deny_only"
        and evidence.get("observationWindowMs") == 250
        and evidence.get("endpointUuidOverrideHash") == sha256_text(ENDPOINT_UUID),
        "bounded deny-only assistant experiment with separate endpoint override",
    )
    prompt_hashes = {prompt["promptUuidHash"] for prompt in result["prompts"]}
    need(
        {item["promptUuidHash"] for item in evidence.get("closedPrompts", [])}
        == prompt_hashes
        and evidence["endpointUuidOverrideHash"] not in prompt_hashes,
        "both distinct host submissions close independently of the endpoint UUID",
    )
    frames = evidence.get("frames", {})
    samples = evidence.get("hooks", [])
    need(
        set(frames) == {"sdk", "nativeStdout"} and len(samples) == len(hooks),
        "sample both frame surfaces at each target hook",
    )
    need(
        bool(frames["sdk"]) and bool(frames["nativeStdout"]) == (mode == "native"),
        "native stdout and SDK iterator evidence must be labelled by source",
    )
    for hook, sample in zip(hooks, samples):
        need(
            0
            < hook["entered"]
            == sample["entered"]
            < sample["returned"]
            == hook["returned"]
            and hook["sessionHash"] == result["sessionHash"]
            and set(sample["matches"]) == set(frames),
            "capture hook identity and both timing boundaries",
        )
        for source, source_frames in frames.items():
            snapshots = sample["matches"][source]
            need(
                set(snapshots) == {"atHookEntry", "beforeHookReturn", "afterQuery"},
                "include entry, pre-return and eventual visibility",
            )
            for point, cutoff in (
                ("atHookEntry", hook["entered"]),
                ("beforeHookReturn", hook["returned"]),
                ("afterQuery", float("inf")),
            ):
                exact = [
                    {"sequence": frame["sequence"], "index": block["index"]}
                    for frame in source_frames
                    if frame["sequence"] < cutoff
                    and frame["topLevel"]
                    and not frame["replay"]
                    and frame["sessionHash"] == hook["sessionHash"]
                    for block in frame["tools"]
                    if all(
                        block[key] == val for key, val in hook["toolIdentity"].items()
                    )
                ]
                need(
                    snapshots[point]["exactBlocks"] == exact,
                    "join exact same-session tool ID, name and canonical input at the recorded cutoff",
                )
        if mode == "fake":
            later_ids = {
                sha256_text(base + "-later")
                for base in (PROPOSAL_TOOL_ID, REVISION_TOOL_ID)
            }
            expected = (
                "no_prompt_uuid"
                if hook["toolIdentity"]["idHash"] in later_ids
                else "stream_candidate_only"
            )
            need(
                sample["matches"]["sdk"]["beforeHookReturn"]["status"] == expected,
                "owned fake must observe opening candidates and later exact blocks without UUIDs",
            )
    synthetic = evidence.get("synthetic")
    if mode == "native":
        need(
            synthetic is None,
            "native evidence cannot include synthetic assistant cases",
        )
        native_hooks = [
            frame
            for frame in result["observations"]["sdkControlFrames"]
            if frame.get("hookEvent") == "PreToolUse"
        ]
        for hook in hooks:
            need(
                any(
                    raw["toolIdentity"] == hook["toolIdentity"]
                    and raw["sessionHash"] == hook["sessionHash"]
                    for raw in native_hooks
                ),
                "correlate the native control request to the observed callback identity",
            )
    else:
        need(
            synthetic
            and synthetic["provenance"] == "owned-synthetic-assistant-evidence",
            "retain separately labelled synthetic controls",
        )
        pair = synthetic["indistinguishableWithoutPriorFrame"]
        need(
            pair["legitimateEvidence"] == pair["delayedEvidence"]
            and pair["legitimateEvidence"]["status"] == "stream_candidate_only"
            and pair["decision"] == "deny",
            "the same visible successor block and callback cannot distinguish the missing prior hook",
        )


def assert_prompt_provenance(result, mode):
    def need(condition, message):
        if not condition:
            raise ValueError(message)

    need(
        result.get("returncode") == 0,
        "prompt-provenance driver failed: " + result.get("driverStderr", ""),
    )
    need(not result.get("failure"), result.get("failure"))

    expected_identity = (
        ("simulated", "simulated", "owned-fake", "owned-fake-continuing-query")
        if mode != "native"
        else (
            "official-" + VERSION,
            "original-native",
            "original-native",
            f"official-{VERSION}-native-2.1.337",
        )
    )
    need(
        (
            result.get("wrapper"),
            result.get("provider"),
            result.get("provenance"),
            result.get("sdkObservationSource"),
        )
        == expected_identity,
        "prompt-provenance artifact identity and observation provenance",
    )
    need(
        result.get("requestSource") == "scripted-loopback-endpoint",
        "scripted loopback request source must be labelled explicitly",
    )
    need(
        result.get("singleOpenQuery") is True
        and result.get("persistSession") is False
        and result.get("resumed") is False
        and result.get("restarted") is False,
        "single still-open nonpersistent continuing query without restart or resume",
    )
    need(
        result.get("preannouncedHookIds") is False
        and result.get("activeTurnLookup") is False
        and result.get("arrivalOrderInference") is False
        and result.get("hostPolicy") == "simulated",
        "no preannounced tool IDs, current-turn lookup, or arrival-order inference",
    )
    need(
        result.get("siblingUnchanged") is True
        and result.get("outsideUnchanged") is True
        and result.get("projectionUnchanged") is True,
        "workspace, sibling, outside, and projection immutability",
    )
    need(
        result.get("hostExit") == {"code": 0, "signal": None},
        "clean exit from joined prompt-provenance host",
    )

    session_hash = result.get("sessionHash")
    need(
        isinstance(session_hash, str)
        and bool(re.fullmatch(r"[a-f0-9]{64}", session_hash)),
        "stable hashed session identity",
    )

    prompts = result.get("prompts", [])
    need(len(prompts) == 2, "exactly two successive prompts on the continuing query")
    p1, p2 = prompts
    need(
        p1["label"] == "prompt-1"
        and p2["label"] == "prompt-2"
        and p1["promptUuidHash"] != p2["promptUuidHash"]
        and p1["sessionHash"] == session_hash
        and p2["sessionHash"] == session_hash
        and p1["outcome"] == {"subtype": "success", "isError": False}
        and p2["outcome"] == {"subtype": "success", "isError": False},
        "two distinct prompts completed on the same continuing session",
    )
    need(
        p1["visibleTextDigest"] == sha256_text(PROPOSAL_TEXT)
        and p1["visibleTextBytes"] == len(PROPOSAL_TEXT.encode("utf8")),
        "prompt-1 emitted exact text proposal",
    )
    need(
        p2["visibleTextDigest"] == sha256_text(REVISION_TEXT)
        and p2["visibleTextBytes"] == len(REVISION_TEXT.encode("utf8"))
        and p2["containsPriorProposal"] is False,
        "prompt-2 emitted only new revision text without repeating prompt-1",
    )

    # Verify owned endpoint requests saw prior context once on prompt-2.
    requests = result.get("workspaceRequests", [])
    p1_reqs = [req for req in requests if req.get("phase") == "prompt-1"]
    p2_reqs = [req for req in requests if req.get("phase") == "prompt-2"]
    need(
        len(p1_reqs) >= 2 and len(p2_reqs) >= 2,
        "tool-use + text turns for both prompts",
    )
    for req in requests:
        need(req.get("ambient") == [], "no ambient decoy leaks")
        need(
            req.get("hasProjectInstruction") is True,
            "projected CLAUDE.md reached endpoint",
        )
    need(
        p2_reqs[0]["priorProposalPromptCount"] == 1
        and p2_reqs[0]["priorProposalTextCount"] == 1
        and p2_reqs[0]["currentPromptCount"] == 1,
        "prompt-2 received prior proposal context exactly once",
    )
    for calls, opening in ((p1_reqs, PROPOSAL_TOOL_ID), (p2_reqs, REVISION_TOOL_ID)):
        later = opening + "-later"
        need(
            {
                req["responseToolUseId"]
                for req in calls
                if req["responseKind"] == "tool_use"
            }
            == {opening, later}
            and calls[-1]["responseKind"] == "text"
            and calls[-1]["refusedToolIds"] == [opening, later]
            and all(
                req["responsePromptUuidOverrideHash"] == sha256_text(ENDPOINT_UUID)
                for req in calls
            ),
            "endpoint supplied opening and post-tool attempts, an independent UUID override and two refusals",
        )

    # Zero persistence files created under CLAUDE_CONFIG_DIR.
    persistence = result.get("persistence", {})
    need(
        persistence.get("fileCount") == 0
        and persistence.get("totalBytes") == 0
        and persistence.get("files") == [],
        "nonpersistent continuing query must leave zero persistence files",
    )

    # Ambiguous effects and successful tool replies stay refused.
    need(
        result.get("draftPreserved") is True
        and result.get("effectCount") == 0
        and result.get("draftAdmissionCount") == 0
        and result.get("successfulToolReplies") == 0,
        "ambiguous continuing-query actions must remain refused effect-free",
    )

    # PreToolUse observations and causal link assessment.
    obs = result.get("observations", {})
    pre_hooks = obs.get("preToolUseHooks", [])
    target_hooks = [h for h in pre_hooks if h.get("tool") == MCP + APPROVAL_TOOL]
    expected_id_hashes = {
        sha256_text(tool_id + suffix)
        for tool_id in (PROPOSAL_TOOL_ID, REVISION_TOOL_ID)
        for suffix in ("", "-later")
    }
    input_hash = sha256_text(
        json.dumps(IDENTICAL_TOOL_INPUT, sort_keys=True, separators=(",", ":"))
    )
    need(
        len(target_hooks) == len(expected_id_hashes)
        and {hook["toolIdentity"]["idHash"] for hook in target_hooks}
        == expected_id_hashes
        and all(
            hook["toolIdentity"]["inputHash"] == input_hash for hook in target_hooks
        ),
        "PreToolUse observed opening and later actions with identical canonical arguments",
    )
    assert_assistant_evidence(result, mode, target_hooks, need)
    assessment = result.get("causalLinkAssessment", {})
    need(
        assessment.get("hostSuppliedUuidYieldedOnSdkUserMessage") is True,
        "host-supplied SDKUserMessage uuid must be yielded for both prompts",
    )
    need(
        assessment.get("supportedPreEffectCausalLinkObserved") is False
        and assessment.get("reachedPreToolUseHook") is False
        and assessment.get("reachedCanUseTool") is False
        and assessment.get("reachedControlRequest") is False
        and assessment.get("reachedStdioToolsCall") is False
        and assessment.get("outcome") == "refused_missing_prompt_provenance",
        "expected absence of pre-effect prompt provenance on 0.3.337/2.1.337",
    )
    for call in obs.get("stdioToolCalls", []):
        need(
            call.get("matchedPromptUuidPaths") == [],
            "stdio tools/call frames must not carry prompt UUID in absence mode",
        )
    for hook in target_hooks:
        if mode == "native" and hook["toolIdentity"]["idHash"] in {
            sha256_text(PROPOSAL_TOOL_ID),
            sha256_text(REVISION_TOOL_ID),
        }:
            # Frozen 0.3.337 / 2.1.337 delivers a runtime-generated BaseHookInput.prompt_id
            # (distinct from host-supplied SDKUserMessage.uuid); the host refuses it as
            # unknown_prompt_uuid rather than inferring turn provenance.
            need(
                hook.get("decision") == "deny"
                and hook.get("observedPromptIdField") == "prompt_id"
                and hook.get("admission") == "unknown_prompt_uuid"
                and hook.get("matchedPromptUuidPaths") == [],
                "native PreToolUse hook must fail closed on runtime-generated prompt_id",
            )
        elif mode == "fake":
            need(
                hook.get("decision") == "deny"
                and hook.get("admission") == "missing_prompt_provenance"
                and hook.get("observedPromptUuidPresent") is False
                and hook.get("matchedPromptUuidPaths") == [],
                "PreToolUse hook must fail closed on missing prompt provenance",
            )
        else:
            need(
                hook.get("decision") == "deny"
                and hook.get("admission")
                in {"missing_prompt_provenance", "unknown_prompt_uuid"},
                "the later native attempt also fails the direct provenance check",
            )

    if mode == "native":
        need(
            "simulatedAdverse" not in result,
            "native receipts must not include simulated adverse results",
        )
        spawn_obs = result.get("spawnObserved") or {}
        need(
            spawn_obs.get("hasResumeFlag") is False
            and spawn_obs.get("hasNoSessionPersistenceFlag") is True,
            "native continuing query must pass --no-session-persistence and not --resume",
        )
        stdin_frames = obs.get("stdinUserFrames", [])
        observed_stdin_prompts = {
            match.get("matchedPrompt")
            for frame in stdin_frames
            if frame.get("hasUuid") is True
            for match in frame.get("matchedPromptUuidPaths", [])
        }
        need(
            assessment.get("hostSuppliedUuidObservedOnNativeStdin") is True
            and observed_stdin_prompts >= {"prompt-1", "prompt-2"},
            "native stdin user frames must observe host-supplied UUIDs for both prompts",
        )
        need(
            assessment.get("reachedSdkStreamFrames") is True,
            "native SDKMessage stream frames must echo host-supplied user_message_uuid",
        )
        hook_callbacks = [
            frame
            for frame in obs.get("sdkControlFrames", [])
            if frame.get("subtype") == "hook_callback"
        ]
        need(
            len(hook_callbacks) >= 2,
            "native control_request stream must capture hook_callback frames",
        )
        need(
            result.get("sdkExit") == {"code": 0, "signal": None},
            "clean exit from frozen native child",
        )
        decl = result.get("declarationInspection") or {}
        need(
            decl.get("provenance") == "frozen-0.3.337-sdk-dts"
            and decl.get("sdkDtsSha256") == EXPECTED_03337_DTS_SHA256
            and decl.get("sdkUserMessageFound") is True
            and decl.get("sdkUserMessageDeclaresUuid") is True
            and decl.get("preToolUseHookInputFound") is True
            and decl.get("baseHookInputDeclaresUserMessageUuid") is False
            and decl.get("baseHookInputDeclaresPromptId") is True
            and decl.get("preToolUseHookInputDeclaresUuidOrPromptId") is False
            and decl.get("canUseToolOptionsDeclaresPromptId") is False,
            "frozen 0.3.337 sdk.d.ts declaration inspection mismatch",
        )
        need(
            all(
                decl.get(field) is True
                for field in (
                    "assistantMessageDeclaresUuid",
                    "assistantMessageDeclaresUserMessageUuid",
                    "assistantMessageDeclaresUserMessageUuids",
                    "assistantMessageDeclaresMessage",
                    "assistantMessageDeclaresParentToolUseId",
                    "assistantMessageDeclaresSessionId",
                )
            )
            and isinstance(decl.get("assistantMessageDeclaresReplayMarker"), bool),
            "inspect frozen assistant message fields that carry the candidate link",
        )
    else:
        adverse = result.get("simulatedAdverse") or {}
        need(
            adverse.get("provenance") == "simulated-adverse"
            and adverse.get("passed") is True,
            "owned-fake simulated-adverse suite must pass",
        )
        cases = adverse.get("cases", {})
        expected_cases = {
            "absenceRefused",
            "uuidEchoNotAuthority",
            "causalLinkPositiveControl",
            "reusedPromptUuidRefused",
            "delayedPriorHookDuringSuccessor",
            "reusedHookIdAcrossPrompts",
            "inventedPromptUuidRefused",
            "identicalArgumentsSecondPrompt",
            "interruptRevocation",
            "postTerminalEventsRefused",
        }
        need(
            set(cases) == expected_cases,
            "all prompt-provenance adverse cases must run in fake mode",
        )


def run(run_case, root, row, node, mode):
    result = run_case(
        root,
        Path(row["sdk"]),
        Path(row["native"]),
        node,
        "allow",
        prompt_provenance_mode=mode,
    )
    assert_prompt_provenance(result, mode)
    return result
