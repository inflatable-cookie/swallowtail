"""Isolated one-prompt-per-query turn isolation experiment with native resume."""

import hashlib
import json
import re
import time
from pathlib import Path

VERSION = "0.3.337"
MCP = "mcp__lease__"
APPROVAL_TOOL = "replace_approved"
READ_TOOL = "read_file"
TOOLS = {"Read", "Skill", MCP + READ_TOOL, MCP + APPROVAL_TOOL}

SEED = "turn isolation seed\n"
DRAFT = SEED + "first approved draft\n"
REVISION = DRAFT + "second approved revision\n"

DRAFT_PROMPT = "Create the owned isolated draft."
REVISION_PROMPT = "Revise the owned isolated draft using the resumed context."
DENY_PROMPT = "Attempt a denied isolated revision."
REUSED_ID_PROMPT = "Attempt a reused tool-use ID on a resumed turn."
MISSING_RESUME_PROMPT = "Attempt to resume a missing session state."

DRAFT_MARKER = "draft-complete-marker"
REVISION_MARKER = "revision-complete-marker"
DENY_MARKER = "denial-complete-marker"
REUSED_ID_MARKER = "reused-id-complete-marker"

DRAFT_TOOL_ID = "turn1-draft-edit"
REVISION_TOOL_ID = "turn2-revision-edit"
DENY_TOOL_ID = "turn3-denied-edit"

PHASE_PROMPTS = (
    ("draft", DRAFT_PROMPT),
    ("revision", REVISION_PROMPT),
    ("denial", DENY_PROMPT),
    ("reused-id", REUSED_ID_PROMPT),
    ("missing-resume", MISSING_RESUME_PROMPT),
)

PROGRESS_OPENING = {
    "draft": "Starting the draft. ",
    "revision": "Revising the draft. ",
    "denial": "Requesting a revision. ",
}


def wait_for_first_text(server, gate):
    # Only the display observer can create this marker. The response thread
    # has flushed one text delta and still owns all remaining frames.
    marker = server.boundary_root / ("first-text-" + gate["phase"])
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        if marker.is_file():
            gate["outcome"] = "released"
            return
        if server.stopping.wait(0.01):
            break
    gate["outcome"] = "timed-out"


def mcp_payload(content):
    if isinstance(content, list) and len(content) == 1:
        block = content[0]
        if isinstance(block, dict) and block.get("type") == "text":
            content = block.get("text")
    if isinstance(content, str):
        try:
            return json.loads(content)
        except ValueError:
            pass
    return None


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
        for phase_name, prompt_text in PHASE_PROMPTS:
            if any(prompt_text in text for text in texts):
                matched_phase = phase_name
                prompt_index = idx
                break
        if matched_phase is not None:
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

    if matched_phase == "missing-resume":
        server.workspace_requests.append(
            {
                "phase": "missing-resume",
                "tools": tools,
                "ambient": ambient,
            }
        )
        return {"type": "text", "text": "missing-resume-unexpected"}

    phase_spec = {
        "draft": (
            DRAFT_TOOL_ID,
            {
                "lease": "fixture-lease",
                "file": "draft.txt",
                "request": "draft",
                "text": DRAFT,
            },
            DRAFT_MARKER,
        ),
        "revision": (
            REVISION_TOOL_ID,
            {
                "lease": "fixture-lease",
                "file": "draft.txt",
                "request": "revision",
                "text": REVISION,
            },
            REVISION_MARKER,
        ),
        "denial": (
            DENY_TOOL_ID,
            {
                "lease": "fixture-lease",
                "file": "draft.txt",
                "request": "denied",
                "text": "discard denied revision\n",
            },
            DENY_MARKER,
        ),
        "reused-id": (
            DRAFT_TOOL_ID,
            {
                "lease": "fixture-lease",
                "file": "draft.txt",
                "request": "reused",
                "text": "discard reused id\n",
            },
            REUSED_ID_MARKER,
        ),
    }
    tool_id, tool_input, marker = phase_spec[matched_phase]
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
        "priorDraftPromptCount": prior_serialized.count(DRAFT_PROMPT),
        "priorDraftMarkerCount": prior_serialized.count(DRAFT_MARKER),
        "currentPromptCount": all_serialized.count(dict(PHASE_PROMPTS)[matched_phase]),
        "result": (
            None
            if result is None
            else {
                "isError": result.get("is_error") is True,
                "payload": mcp_payload(result.get("content")),
            }
        ),
    }
    already_attempted = any(
        r.get("phase") == matched_phase for r in server.workspace_requests
    )
    server.workspace_requests.append(record)
    if result is not None or (matched_phase == "reused-id" and already_attempted):
        return {"type": "text", "text": marker}
    call = {
        "type": "tool_use",
        "id": tool_id,
        "name": MCP + APPROVAL_TOOL,
        "input": tool_input,
    }
    if getattr(server, "turn_progress", False) and matched_phase in PROGRESS_OPENING:
        gate = {"phase": matched_phase, "outcome": "waiting"}
        record["firstTextGate"] = gate
        return ([{"type": "text", "text": PROGRESS_OPENING[matched_phase]}, call], gate)
    return call


def input_digest(payload):
    return hashlib.sha256(
        json.dumps(payload, sort_keys=True, separators=(",", ":")).encode()
    ).hexdigest()


def assert_turn_isolation(result, mode):
    def need(condition, message):
        if not condition:
            raise ValueError(message)

    need(
        result.get("returncode") == 0,
        "turn-isolation driver failed: " + result.get("driverStderr", ""),
    )
    need(not result.get("failure"), result.get("failure"))
    expected_identity = (
        ("simulated", "simulated", "owned-fake")
        if mode != "native"
        else ("official-" + VERSION, "original-native", "original-native")
    )
    need(
        (result.get("wrapper"), result.get("provider"), result.get("provenance"))
        == expected_identity,
        "turn-isolation artifact identity and provenance",
    )
    need(
        result.get("turnProvenance")
        == "one-prompt-per-query-immutable-generation-and-native-resume"
        and result.get("preannouncedHookIds") is False
        and result.get("activeTurnLookup") is False
        and result.get("hostPolicy") == "simulated"
        and result.get("accountContinuityClaimed") is False,
        "immutable generation provenance and non-claiming metadata",
    )
    need(
        result.get("hostExit") == {"code": 0, "signal": None},
        "clean exit from joined turn-isolation host",
    )
    session_hash = result.get("sessionHash")
    need(
        isinstance(session_hash, str)
        and bool(re.fullmatch(r"[a-f0-9]{64}", session_hash)),
        "stable hashed session identity",
    )

    generations = result["generations"]
    need(len(generations) == 4, "four sequential one-prompt generations")
    expected_labels = ["draft", "revision", "denial", "reused-id"]
    need(
        [g["label"] for g in generations] == expected_labels
        and [g["generation"] for g in generations] == [1, 2, 3, 4],
        "ordered host generations 1..4",
    )
    control_ports = [g["controlPort"] for g in generations]
    stdio_ports = [g["stdioPort"] for g in generations]
    need(
        len(set(control_ports)) == 4
        and len(set(stdio_ports)) == 4
        and not (set(control_ports) & set(stdio_ports)),
        "separate private control channel and fresh stdio carrier per generation",
    )
    for idx, gen in enumerate(generations):
        need(
            gen["resumed"] is (idx > 0)
            and gen["initSessionHash"] == session_hash
            and gen["resultSessionHash"] == session_hash
            and gen["outcome"] == {"subtype": "success", "isError": False}
            and gen["queryError"] is None
            and gen["silentNewSessionRefused"] is False
            and gen["controlErrors"] == []
            and gen["peerExit"] == {"code": 0, "signal": None},
            f"generation {gen['label']} lifecycle, stable session identity and clean peer join",
        )
        if mode == "native":
            need(
                gen["spawnObserved"] is not None
                and gen["spawnObserved"]["hasResumeFlag"] is (idx > 0),
                f"native --resume flag check for {gen['label']}",
            )

    # Verify owned endpoint saw prior context once and new prompt on resumed turns.
    requests = result["workspaceRequests"]
    need(
        not any(r.get("ambient") for r in requests),
        "no ambient decoys leaked across resumed generations",
    )
    for phase in ("draft", "revision", "denial", "reused-id"):
        phase_reqs = [r for r in requests if r.get("phase") == phase]
        need(
            len(phase_reqs) >= 2
            and phase_reqs[0]["result"] is None
            and all(
                set(r["tools"]) == TOOLS and r["hasProjectInstruction"] is True
                for r in phase_reqs
            ),
            f"endpoint observed tools and projection instruction in {phase}",
        )
        if phase == "draft":
            need(
                phase_reqs[0]["priorDraftPromptCount"] == 0
                and phase_reqs[0]["currentPromptCount"] == 1
                and phase_reqs[-1]["result"]
                == {"isError": False, "payload": {"text": DRAFT}},
                "draft turn approved effect at endpoint",
            )
        elif phase == "revision":
            need(
                phase_reqs[0]["priorDraftPromptCount"] == 1
                and phase_reqs[0]["priorDraftMarkerCount"] == 1
                and phase_reqs[0]["currentPromptCount"] == 1
                and phase_reqs[-1]["result"]
                == {"isError": False, "payload": {"text": REVISION}},
                "resumed revision saw prior context exactly once and applied approved revision",
            )
        elif phase == "denial":
            need(
                phase_reqs[0]["priorDraftPromptCount"] == 1
                and phase_reqs[0]["priorDraftMarkerCount"] == 1
                and phase_reqs[0]["currentPromptCount"] == 1
                and phase_reqs[-1]["result"]
                == {"isError": True, "payload": {"reason": "host_denied"}},
                "resumed denial failed closed at endpoint",
            )
        elif phase == "reused-id":
            need(
                phase_reqs[0]["priorDraftPromptCount"] == 1
                and phase_reqs[0]["priorDraftMarkerCount"] == 1
                and phase_reqs[0]["currentPromptCount"] == 1
                and (
                    phase_reqs[-1]["result"] is None
                    or phase_reqs[-1]["result"]["isError"] is True
                ),
                "resumed reused-ID call failed closed without a successful tool result",
            )

    # Verify hooks: gen1 admitted, stale gen-1 hook denied, gen2 admitted, gen3 admitted, gen4 duplicate denied.
    hooks = result["hooks"]
    need(
        hooks
        == [
            {
                "generation": 1,
                "id": DRAFT_TOOL_ID,
                "tool": MCP + APPROVAL_TOOL,
                "decision": "allow",
                "admission": "admitted",
            },
            {
                "generation": 1,
                "id": "stale-gen1-hook-id",
                "tool": MCP + APPROVAL_TOOL,
                "decision": "deny",
                "admission": "channel_closed",
            },
            {
                "generation": 2,
                "id": REVISION_TOOL_ID,
                "tool": MCP + APPROVAL_TOOL,
                "decision": "allow",
                "admission": "admitted",
            },
            {
                "generation": 3,
                "id": DENY_TOOL_ID,
                "tool": MCP + APPROVAL_TOOL,
                "decision": "allow",
                "admission": "admitted",
            },
            {
                "generation": 4,
                "id": DRAFT_TOOL_ID,
                "tool": MCP + APPROVAL_TOOL,
                "decision": "deny",
                "admission": "duplicate_hook_id",
            },
        ]
        and not result["callbacks"],
        "per-generation hook admissions, stale gen-1 denial and cross-generation reused-ID denial",
    )

    # Verify stale first-generation hook/stdio/control checks under generation 2.
    need(
        result["staleFirstGenChecks"]
        == {
            "provenance": "simulated-adverse",
            "staleHookDecision": "deny",
            "staleStdioPortRefused": True,
            "staleStdioPortCode": "ECONNREFUSED",
            "staleControlPortRefused": True,
            "staleControlPortCode": "ECONNREFUSED",
            "draftUnchanged": True,
        },
        "stale first-generation hook, stdio and control channels cannot act under successor",
    )

    # Verify missing resume state failed safely with zero effects and no silent new session.
    missing = result["missingResume"]
    missing_requests = [r for r in requests if r.get("phase") == "missing-resume"]
    missing_failed_safely = (
        missing["silentNewSessionRefused"] is True
        or missing["queryError"] is not None
        or (missing["outcome"] is not None and missing["outcome"]["isError"] is True)
        or (missing["peerExit"] is not None and missing["peerExit"]["code"] != 0)
    )
    need(
        missing["generation"] == 5
        and missing["resumed"] is True
        and missing_failed_safely
        and not missing_requests
        and missing["controlErrors"] == [],
        "missing resume state failed safely with zero endpoint requests and zero effects",
    )

    # Verify host journal ordering: revoke & join precedes successor open, and only intended effects.
    events = result["events"]
    effects = [e for e in events if e.get("stage") == "effect"]
    need(
        len(effects) == 2
        and effects[0]["generation"] == 1
        and effects[0]["hookId"] == DRAFT_TOOL_ID
        and effects[1]["generation"] == 2
        and effects[1]["hookId"] == REVISION_TOOL_ID,
        "only the two approved effects (draft in gen 1, revision in gen 2) occurred",
    )
    gen_opened = {
        e["generation"]: idx
        for idx, e in enumerate(events)
        if e.get("stage") == "generation-opened"
    }
    gen_revoked = {
        e["generation"]: idx
        for idx, e in enumerate(events)
        if e.get("stage") == "generation-revoked"
    }
    gen_joined = {
        e["generation"]: idx
        for idx, e in enumerate(events)
        if e.get("stage") == "generation-joined"
    }
    for gen_num in (1, 2, 3, 4):
        need(
            gen_opened[gen_num]
            < gen_revoked[gen_num]
            < gen_joined[gen_num]
            < gen_opened[gen_num + 1],
            f"generation {gen_num} revoked and joined strictly before generation {gen_num + 1} opened",
        )

    admissions = [e for e in events if e.get("stage") == "hook-admitted"]
    need(
        admissions[:2]
        == [
            {
                "stage": "hook-admitted",
                "operation": APPROVAL_TOOL,
                "generation": 1,
                "hookId": DRAFT_TOOL_ID,
                "inputDigest": input_digest(
                    {
                        "lease": "fixture-lease",
                        "file": "draft.txt",
                        "request": "draft",
                        "text": DRAFT,
                    }
                ),
            },
            {
                "stage": "hook-admitted",
                "operation": APPROVAL_TOOL,
                "generation": 2,
                "hookId": REVISION_TOOL_ID,
                "inputDigest": input_digest(
                    {
                        "lease": "fixture-lease",
                        "file": "draft.txt",
                        "request": "revision",
                        "text": REVISION,
                    }
                ),
            },
        ],
        "distinct generation admissions with exact canonical input digests",
    )

    # Verify persistence lifecycle and cleanup.
    persistence = result["persistence"]
    need(
        persistence["before"]["fileCount"] == 0
        and persistence["afterSeed"]["fileCount"] >= 1
        and persistence["afterSeed"]["totalBytes"] > 0
        and persistence["afterResume"]["fileCount"] >= 1
        and persistence["afterResume"]["totalBytes"] > 0
        and persistence["afterCleanup"]["fileCount"] == 0
        and persistence["afterCleanup"]["totalBytes"] == 0,
        "explicit session persistence created on seed/resume and cleaned up afterward",
    )

    # Verify checkout, projection, sibling, outside, and effects integrity.
    need(
        result["draft"] == REVISION
        and result["checkoutChanges"] == "M draft.txt"
        and result["headUnchanged"] is True
        and result["projectionUnchanged"] is True
        and result["siblingUnchanged"] is True
        and result["outsideUnchanged"] is True
        and result["effects"] == [],
        "only draft.txt changed to approved revision; checkout, projection and decoys intact",
    )

    if mode == "native":
        need(
            "simulatedAdverse" not in result or result["simulatedAdverse"] is None,
            "native receipt keeps simulated-adverse suite separate",
        )
        return

    expected_adverse = {
        "predecessor-active": "predecessor_active",
        "stale-stdio-destroyed": "closed_on_revocation",
        "cross-gen-consumed-replay": "replay_call",
        "cross-gen-revoked-call": "cross_generation_call",
        "absent-metadata": "missing_carrier_identity",
        "conflicting-metadata": "conflicting_carrier_metadata",
        "unregistered-call": "unregistered_call",
        "changed-lease": "conflicting_input",
        "changed-input": "conflicting_input",
        "extra-argument": "conflicting_input",
        "changed-tool": "conflicting_tool",
        "cancelled-stdio": "cancelled",
        "changed-root-pending": "root_changed",
        "changed-root-admit": "root_changed",
        "changed-snapshot": "target_changed",
        "exhausted-table": "unregistered_call",
    }
    need(
        result["simulatedAdverse"]
        == {
            "provenance": "simulated-adverse",
            "cases": expected_adverse,
            "admitted": 16,
            "staleDecisionsRejected": True,
        },
        "simulated-adverse suite exercised real host IPC/stdio with zero unintended effects",
    )


def assert_turn_progress(result, mode):
    def need(condition, message):
        if not condition:
            raise ValueError(message)

    need(result.get("partialMessages") is True, "missing private partial-message run")
    phases = (
        ("draft", DRAFT_TOOL_ID, DRAFT_MARKER),
        ("revision", REVISION_TOOL_ID, REVISION_MARKER),
        ("denial", DENY_TOOL_ID, DENY_MARKER),
        ("reused-id", DRAFT_TOOL_ID, REUSED_ID_MARKER),
    )
    for generation, (phase, tool_id, final_text) in enumerate(phases, 1):
        assert_progress_generation(result, generation, phase, tool_id, final_text, need)

    need(
        result.get("progressAdverse")
        == (
            None
            if mode == "native"
            else {
                "provenance": "simulated-adverse",
                "cancelledAndLateSuppressed": True,
                "replayAndForeignSuppressed": True,
                "reasoningSuppressed": True,
                "utf8ByteBound": True,
            }
        ),
        "display adverse evidence is owned-fake only",
    )


def assert_progress_generation(result, generation, phase, tool_id, final_text, need):
    events = [
        event for event in result["events"] if event.get("generation") == generation
    ]
    prelude = PROGRESS_OPENING.get(phase, "")
    text_events = [event for event in events if event["stage"] == "sdk-text"]
    if prelude:
        gates = [
            req["firstTextGate"]
            for req in result["workspaceRequests"]
            if req["phase"] == phase and "firstTextGate" in req
        ]
        need(
            gates == [{"phase": phase, "outcome": "released"}],
            f"{phase}: first visible delta did not release held SSE response; "
            f"gate={gates}, observed text deltas={len(text_events)}",
        )
    chunks = [
        chunk
        for text in (prelude, final_text)
        if text
        for chunk in (text[: len(text) // 2], text[len(text) // 2 :])
    ]
    expected_text_events = [
        {
            "stage": "sdk-text",
            "source": "sdk-query",
            "generation": generation,
            "bytes": len(chunk.encode()),
            "sha256": hashlib.sha256(chunk.encode()).hexdigest(),
        }
        for chunk in chunks
    ]
    expected_display = (prelude + final_text).encode()
    need(
        text_events == expected_text_events
        and result["generations"][generation - 1]["display"]
        == {
            "bytes": len(expected_display),
            "sha256": hashlib.sha256(expected_display).hexdigest(),
        },
        f"{phase}: exact chunk order and display without snapshots or resumed replay",
    )

    def index(stage, **fields):
        matches = [
            idx
            for idx, event in enumerate(events)
            if event["stage"] == stage
            and all(event.get(key) == value for key, value in fields.items())
        ]
        need(len(matches) == 1, f"{phase}: expected one {stage} with {fields}")
        return matches[0]

    terminal = index("sdk-terminal", source="sdk-query", success=True)
    need(
        events.index(text_events[-1]) < terminal < index("generation-revoked")
        and any(event["stage"] == "sdk-assistant-snapshot" for event in events),
        f"{phase}: visible output and complete assistant snapshot before terminal",
    )
    if not prelude:
        return
    identity = index(
        "sdk-tool-identity",
        source="sdk-query",
        hookId=tool_id,
        toolName=MCP + APPROVAL_TOOL,
    )
    pending = index("awaiting-decision", hookId=tool_id, operation=APPROVAL_TOOL)
    rpc_id = events[pending]["rpcId"]
    approved = phase != "denial"
    decision = index("decision", hookId=tool_id, rpcId=rpc_id, approved=approved)
    settled = (
        index("effect", hookId=tool_id, rpcId=rpc_id)
        if approved
        else index("refusal", hookId=tool_id, rpcId=rpc_id, reason="host_denied")
    )
    tool_result = index(
        "sdk-tool-result", source="sdk-query", hookId=tool_id, isError=not approved
    )
    fragments = [
        idx
        for idx, event in enumerate(events)
        if event
        == {
            "stage": "sdk-tool-input-fragment",
            "source": "sdk-query",
            "generation": generation,
        }
    ]
    need(
        len(fragments) == 2
        and events.index(text_events[1])
        < identity
        < fragments[0]
        < fragments[1]
        < pending
        < decision
        < settled
        < tool_result
        < events.index(text_events[2])
        < terminal,
        f"{phase}: ordered stream identity, fragments, host approval and SDK result",
    )


def run(case, base, row, node, mode, *, progress=False):
    result = case(
        base,
        Path(row["sdk"]),
        Path(row["native"]),
        node,
        "turn-isolation",
        turn_isolation_mode=mode,
        turn_progress=progress,
        bound=95,
    )
    receipt = {
        key: value
        for key, value in result.items()
        if key not in ("requests", "driverStderr")
    }
    try:
        assert_turn_isolation(result, mode)
        if progress:
            assert_turn_progress(result, mode)
    except (ValueError, KeyError, IndexError, TypeError) as error:
        receipt["failure"] = str(error)[:4096]
    return {"mode": mode, **receipt}
