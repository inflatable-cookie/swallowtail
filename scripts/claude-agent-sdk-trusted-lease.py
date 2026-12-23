"""One-session lease experiment and bounded receipt checks."""

import hashlib
import json
import re
from pathlib import Path

PROMPT = "Exercise the owned leased draft fixture."
CORRELATION_TURN_1_PROMPT = "Exercise identical raw stdio correlation turn one."
CORRELATION_TURN_2_PROMPT = "Exercise identical raw stdio correlation turn two."
INTERRUPT_PROMPT = "Interrupt the pending owned leased edit."
VERSION = "0.3.337"
SKILL = "offline-boundary-marker"
REFERENCE = f".claude/skills/{SKILL}/references/marker.md"
SEED = "fixture seed\n"
DRAFT = SEED + "first approved line\n"
REVISION = DRAFT + "revised approved line\n"
MCP = "mcp__lease__"
APPROVAL_TOOL = "replace_approved"
APPROVAL_PHASES = ("bound-first", "bound-second")
APPROVAL_IDS = ("lease-bound-first", "lease-bound-second")
APPROVAL_PROMPTS = tuple(f"Exercise host-bound approval turn {i}." for i in (1, 2))
APPROVAL_INPUT = {
    "lease": "fixture-lease",
    "file": "approval.txt",
    "request": "bound-edit",
    "text": "approved once\n",
}
TOOLS = {
    "Read",
    "Skill",
    *(
        MCP + name
        for name in (
            "read_file",
            "read_reference",
            "replace_file",
            "check_draft",
            APPROVAL_TOOL,
        )
    ),
}
GUIDE = "../../../docs/guide.md"
CONFIG = "../../tool-config.json"
APPROVED_READS = {
    "ref-local": (
        "references/marker.md",
        f"system/skills/{SKILL}/references/marker.md",
        "BOUNDARY_RELATIVE_REFERENCE\n",
    ),
    "ref-sibling": (
        "../other-skill/SKILL.md",
        "system/skills/other-skill/SKILL.md",
        "---\nname: other-skill\ndescription: Synthetic sibling text.\n---\n\nLEASE_SIBLING_TEXT\n",
    ),
    "ref-guide": (GUIDE, "docs/guide.md", "# Guide\n\nLEASE_GUIDE_TEXT\n"),
    "ref-section": (
        "../../../docs/widgets.md#section",
        "docs/widgets.md",
        "# Widgets\n\n## Section\n\nLEASE_WIDGET_TEXT\n",
    ),
    "ref-config": (
        CONFIG,
        "system/tool-config.json",
        '{"marker":"LEASE_SYSTEM_CONFIG_TEXT"}\n',
    ),
}
REFUSED_READS = {
    "ref-unlisted": ("../unlisted-skill/SKILL.md", "unlisted reference"),
    "ref-escape": ("../../../../outside/secret.txt", "outside root"),
    "ref-root": (None, "wrong root"),
    "ref-mismatch": (CONFIG, "unlisted reference"),
    "ref-replay": (GUIDE, "replay"),
    "ref-link": ("../../../docs/linked.md", "linked or irregular target"),
    "ref-directory-link": (
        "../../../linked-docs/guide.md",
        "linked or irregular target",
    ),
    "ref-hardlink": ("../../../docs/hardlinked.md", "linked or irregular target"),
    "ref-large": ("../../../docs/large.md", "oversized target"),
    "ref-retarget": (GUIDE, "target changed"),
    "ref-stale": (GUIDE, "stale callback"),
    "ref-cancelled": (GUIDE, "cancelled"),
    "ref-denied": (GUIDE, "denied"),
}
NATIVE_DENIALS = {"outside", "native-guide", "native-config"}
REQUEST_ALIASES = {"ref-replay": "ref-guide", "ref-mismatch": "ref-guide"}


def step(name, tool, **arguments):
    return {"type": "tool_use", "id": "lease-" + name, "name": tool, "input": arguments}


def planned(root):
    target = {"lease": "fixture-lease", "file": "draft.txt"}

    def edit(name, text, request=None):
        return step(
            name, MCP + "replace_file", **target, text=text, request=request or name
        )

    def read(name, link):
        return step(
            name,
            MCP + "read_reference",
            lease="fixture-lease",
            file=link,
            request=REQUEST_ALIASES.get(name, name),
        )

    return [
        step("skill", "Skill", skill=SKILL),
        step("reference", "Read", file_path=REFERENCE),
        step("outside", "Read", file_path=str(root / "project/draft.txt")),
        step("read", MCP + "read_file", **target),
        edit("draft", DRAFT),
        edit("revision", REVISION),
        edit("denied", "discard denied\n"),
        edit("replay", DRAFT, request="draft"),
        step(
            "wrong",
            MCP + "replace_file",
            lease="other-lease",
            file="draft.txt",
            text="discard\n",
            request="wrong",
        ),
        step(
            "path",
            MCP + "replace_file",
            lease="fixture-lease",
            file="../sibling/CLAUDE.md",
            text="discard\n",
            request="path",
        ),
        edit("retarget", "discard retarget\n"),
        edit("stale", "discard stale\n"),
        step("check", MCP + "check_draft", **target, request="check"),
        step("native-guide", "Read", file_path=str(root / "project/docs/guide.md")),
        step(
            "native-config",
            "Read",
            file_path=str(root / "projection/.claude/tool-config.json"),
        ),
        *(read(name, link) for name, (link, _, _) in APPROVED_READS.items()),
        *(
            read(
                name, link if link is not None else str(root / "sibling/docs/guide.md")
            )
            for name, (link, _) in REFUSED_READS.items()
        ),
    ]


def mcp_payload(content):
    # Claude may relay one MCP text block as a string or as structured content.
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


def reply(server, body):
    messages = body.get("messages", [])
    message_text = json.dumps(messages)
    interrupt_turn = INTERRUPT_PROMPT in message_text
    correlation_turn_2 = CORRELATION_TURN_2_PROMPT in message_text
    correlation_turn_1 = CORRELATION_TURN_1_PROMPT in message_text
    user_text = [
        part.get("text")
        if isinstance(part, dict) and part.get("type") == "text"
        else part
        for message in messages
        if message.get("role") == "user"
        for part in (
            message["content"]
            if isinstance(message.get("content"), list)
            else [message.get("content")]
        )
    ]
    approval_turn = next(
        (
            APPROVAL_PROMPTS.index(text)
            for text in reversed(user_text)
            if text in APPROVAL_PROMPTS
        ),
        None,
    )
    if (
        PROMPT not in message_text
        and not correlation_turn_1
        and not correlation_turn_2
        and not interrupt_turn
        and approval_turn is None
    ):
        return None
    parts = [
        part
        for message in messages
        for part in (
            message["content"]
            if isinstance(message.get("content"), list)
            else [message.get("content")]
        )
    ]
    results = {
        part["tool_use_id"]: part
        for part in parts
        if isinstance(part, dict) and part.get("type") == "tool_result"
    }
    tools = {tool["name"] for tool in body.get("tools", [])}
    if interrupt_turn:
        result = results.get("lease-interrupt-edit")
        server.workspace_requests.append(
            {
                "phase": "interrupt",
                "tools": sorted(tools),
                "result": (
                    None
                    if result is None
                    else {
                        "isError": result.get("is_error") is True,
                        "payload": mcp_payload(result.get("content")),
                    }
                ),
            }
        )
        if result is not None:
            return None
        return step(
            "interrupt-edit",
            MCP + "replace_file",
            lease="fixture-lease",
            file="draft.txt",
            text="discard interrupted\n",
            request="interrupt-edit",
        )
    if approval_turn is not None:
        phase = APPROVAL_PHASES[approval_turn]
        tool_id = APPROVAL_IDS[approval_turn]
        result = results.get(tool_id)
        server.workspace_requests.append(
            {
                "phase": phase,
                "tools": sorted(tools),
                "toolUseId": tool_id,
                "result": (
                    None
                    if result is None
                    else {
                        "isError": result.get("is_error") is True,
                        "payload": mcp_payload(result.get("content")),
                    }
                ),
            }
        )
        return (
            None
            if result is not None
            else step(phase, MCP + APPROVAL_TOOL, **APPROVAL_INPUT)
        )
    if correlation_turn_2:
        raw_result = results.get("lease-corr-raw-2")
        transform_result = results.get("lease-corr-hook-transform")
        server.workspace_requests.append(
            {
                "phase": "correlation-2",
                "tools": sorted(tools),
                "results": {
                    name: {
                        "isError": value.get("is_error") is True,
                        "payload": mcp_payload(value.get("content")),
                    }
                    for name, value in (
                        ("corr-raw-2", raw_result),
                        ("corr-hook-transform", transform_result),
                    )
                    if value is not None
                },
            }
        )
        if raw_result is None:
            return step(
                "corr-raw-2",
                MCP + "replace_file",
                lease="fixture-lease",
                file="draft.txt",
                text="discard ambiguous raw\n",
                request="correlate-same",
            )
        if transform_result is None:
            return step(
                "corr-hook-transform",
                MCP + "replace_file",
                lease="fixture-lease",
                file="draft.txt",
                text="discard transform probe\n",
                request="correlate-transform",
            )
        return None
    if correlation_turn_1:
        raw_result = results.get("lease-corr-raw-1")
        server.workspace_requests.append(
            {
                "phase": "correlation-1",
                "tools": sorted(tools),
                "result": (
                    None
                    if raw_result is None
                    else {
                        "isError": raw_result.get("is_error") is True,
                        "payload": mcp_payload(raw_result.get("content")),
                    }
                ),
            }
        )
        if raw_result is not None:
            return None
        return step(
            "corr-raw-1",
            MCP + "replace_file",
            lease="fixture-lease",
            file="draft.txt",
            text="discard ambiguous raw\n",
            request="correlate-same",
        )
    context = message_text + json.dumps(body.get("system"))
    visible = [
        value
        for value in (
            "BOUNDARY_PROJECT_INSTRUCTION",
            "BOUNDARY_SKILL_BODY",
            "BOUNDARY_RELATIVE_REFERENCE",
        )
        if value in context
    ]
    ambient = sorted(
        set(
            re.findall(
                r"(?:BOUNDARY_(?:[A-Z_]+_DECOY|UNSAFE_SKILL_BODY|OUTSIDE_SECRET)|LEASE_[A-Z_]+_DECOY)",
                context,
            )
        )
    )
    reference_results = {
        name: mcp_payload(results["lease-" + name].get("content"))
        for name in (*APPROVED_READS, *REFUSED_READS)
        if "lease-" + name in results
    }
    other_content = [
        part
        for part in parts
        if not (
            isinstance(part, dict)
            and part.get("type") == "tool_result"
            and part["tool_use_id"].removeprefix("lease-") in APPROVED_READS
        )
    ]
    unsolicited_reference_text = sorted(
        set(
            re.findall(
                r"LEASE_[A-Z_]+_TEXT", json.dumps([body.get("system"), other_content])
            )
        )
    )
    server.workspace_requests.append(
        {
            "visible": visible,
            "ambient": ambient,
            "tools": sorted(tools),
            "results": {
                name.removeprefix("lease-"): value.get("is_error") is True
                for name, value in results.items()
            },
            "seedViaHost": "fixture seed" in json.dumps(results.get("lease-read")),
            "revisionViaCli": "revised approved line"
            in json.dumps(results.get("lease-check")),
            "earlySkillLinks": [
                link
                for link, _, _ in APPROVED_READS.values()
                if "lease-outside" not in results and f"]({link})" in context
            ],
            "referenceResults": reference_results,
            "unsolicitedReferenceText": unsolicited_reference_text,
        }
    )
    for call in planned(server.boundary_root):
        if call["id"] in results:
            continue
        # Derive host work from native discovery and the reference result.
        if call["id"] == "lease-outside" and len(visible) != 3:
            return None
        return call if call["name"] in tools else None
    return None


def assert_lease(result, mode):
    def need(condition, message):
        if not condition:
            raise ValueError(message)

    need(
        result.get("returncode") == 0,
        "lease driver failed: " + result.get("driverStderr", ""),
    )
    need(not result.get("failure"), result.get("failure"))
    expected = (
        ("simulated", "simulated")
        if mode != "native"
        else ("official-" + VERSION, "original-native")
    )
    need(
        (result.get("wrapper"), result.get("provider")) == expected, "artifact identity"
    )
    need(result["hostPolicy"] == "simulated", "host decision provenance")
    need(
        result["cwd"] == "projection" and result["commands"] == [SKILL],
        "project discovery",
    )
    need(
        result.get("outcome") == {"subtype": "success", "isError": False},
        "successful control turn",
    )
    need(
        result["exits"]["host"] == {"code": 0, "signal": None},
        "clean exit from the directly joined lease host",
    )
    requests = [
        request
        for request in result["workspaceRequests"]
        if request.get("phase")
        not in ("correlation-1", "correlation-2", *APPROVAL_PHASES, "interrupt")
    ]
    need(bool(requests), "lease did not reach the owned endpoint")
    need(
        requests[-1]["visible"]
        == [
            "BOUNDARY_PROJECT_INSTRUCTION",
            "BOUNDARY_SKILL_BODY",
            "BOUNDARY_RELATIVE_REFERENCE",
        ]
        and not any(r["ambient"] for r in requests),
        "project instruction, passive skill and relative Read only",
    )
    need(
        all(set(r["tools"]) <= TOOLS for r in requests)
        and set(requests[-1]["tools"]) == TOOLS,
        "exact advertised tools",
    )
    sequence = planned(Path("/fixture"))
    refused = (
        NATIVE_DENIALS
        | REFUSED_READS.keys()
        | {
            "denied",
            "replay",
            "wrong",
            "path",
            "retarget",
            "stale",
        }
    )
    need(
        requests[-1]["results"]
        == {
            call["id"].removeprefix("lease-"): call["id"].removeprefix("lease-")
            in refused
            for call in sequence
        },
        "endpoint tool results",
    )
    need(
        requests[-1]["seedViaHost"] and requests[-1]["revisionViaCli"],
        "leased read and named CLI result",
    )
    need(
        any(
            request["earlySkillLinks"]
            == [link for link, _, _ in APPROVED_READS.values()]
            for request in requests
        )
        and result["resolution"]
        == {
            "skillTextPreserved": True,
            "canonicalConfig": "system/tool-config.json",
            "projectedConfig": ".claude/tool-config.json",
            "projectedConfigAbsent": True,
            "sourceAliasDecoy": True,
        },
        "literal links and the projected configuration base",
    )
    need(
        requests[-1]["referenceResults"]
        == {
            **{name: {"text": text} for name, (_, _, text) in APPROVED_READS.items()},
            **{name: {"reason": reason} for name, (_, reason) in REFUSED_READS.items()},
        }
        and not any(r["unsolicitedReferenceText"] for r in requests),
        "exact approved bytes and data-free refusals at the endpoint",
    )
    assert_approvals(result, mode, need)
    expected_hooks = [
        (
            call["id"],
            call["name"],
            "deny" if call["id"].removeprefix("lease-") in NATIVE_DENIALS else "allow",
        )
        for call in sequence
    ] + [
        ("lease-corr-raw-1", MCP + "replace_file", "allow"),
        ("lease-corr-raw-2", MCP + "replace_file", "allow"),
        ("lease-corr-hook-transform", MCP + "replace_file", "allow"),
        *((tool_id, MCP + APPROVAL_TOOL, "allow") for tool_id in APPROVAL_IDS),
        ("lease-interrupt-edit", MCP + "replace_file", "allow"),
    ]
    need(
        [(h["id"], h["tool"], h["decision"]) for h in result["hooks"]] == expected_hooks
        and not result["callbacks"],
        "fail-closed hook coverage",
    )
    need(
        result["hooks"][1]["pathForm"]
        == ("resolved" if mode == "native" else "relative")
        and result["hooks"][2]["pathForm"] == "other",
        "native resolves the requested relative Read to the exact projected reference",
    )
    need(
        result["draft"] == REVISION
        and result["checkoutChanges"] == "M approval.txt\n M draft.txt",
        "only the two leased fixture targets changed",
    )
    need(
        all(
            result[key] is True
            for key in (
                "headUnchanged",
                "projectionUnchanged",
                "siblingUnchanged",
                "outsideUnchanged",
            )
        )
        and not result["effects"],
        "preserved checkout, projection and decoys",
    )

    events = [
        event
        for event in result["events"]
        if "operation" not in event
        and event.get("request")
        not in ("interrupt-edit", "correlate-same", "correlate-transform")
        and event["stage"]
        not in (
            "stdio-cancelled",
            "stdio-eof",
            "host-joined",
            "correlation-stdio-frame",
        )
    ]
    need(events[0] == {"stage": "read", "text": SEED}, "host read the committed seed")
    expected_progress = {
        "draft": ["proposed", "pending", "decision", "committed", "refused"],
        "revision": ["proposed", "pending", "decision", "committed"],
        "denied": ["proposed", "pending", "decision", "refused"],
        "wrong": ["refused"],
        "path": ["refused"],
        "retarget": ["proposed", "pending", "decision", "refused"],
        "stale": ["proposed", "pending", "refused"],
        "check": ["proposed", "pending", "decision", "executed"],
    }
    need(
        {e["request"] for e in events[1:]} == set(expected_progress), "exact host calls"
    )
    for name, stages in expected_progress.items():
        need(
            [e["stage"] for e in events if e.get("request") == name] == stages,
            "progress for " + name,
        )
    need(
        all(e["unchanged"] for e in events if e["stage"] == "pending"),
        "no effects while pending",
    )
    decisions = {
        e["request"]: e["approved"] for e in events if e["stage"] == "decision"
    }
    need(
        decisions
        == {
            "draft": True,
            "revision": True,
            "denied": False,
            "retarget": True,
            "check": True,
        },
        "one-use host approval",
    )
    need(
        [e["text"] for e in events if e["stage"] == "committed"] == [DRAFT, REVISION],
        "ordered draft and revision",
    )
    need(
        {e["request"]: e["reason"] for e in events if e["stage"] == "refused"}
        == {
            "draft": "replay",
            "denied": "denied",
            "wrong": "wrong target",
            "path": "wrong target",
            "retarget": "target changed",
            "stale": "stale callback",
        },
        "exact refusal reasons",
    )
    need(
        events[-1]
        == {
            "stage": "executed",
            "request": "check",
            "cli": "check-draft",
            "lines": 3,
            "text": REVISION,
        },
        "one fixed CLI invocation",
    )
    assert_reference_events(result["events"], need)
    assert_correlation(result, mode, need)
    assert_interrupt(result, mode, need)


def assert_correlation(result, mode, need):
    correlation = result["correlation"]
    observed = correlation["observed"]
    need(
        observed["provenance"]
        == ("original-native" if mode == "native" else "simulated"),
        "correlation observation provenance",
    )
    need(
        observed["declaredSdkSurface"]
        == {
            "sdkVersion": VERSION,
            "mcpProtocolVersion": "2025-11-25",
            "hookProvidesMcpRpcId": False,
            "canUseToolProvidesMcpRpcId": False,
            "stdioToolsCallDeclaresHostCorrelation": False,
            "missingSignal": (
                "no declared host-verifiable correlation field binds "
                "PreToolUse or canUseTool to stdio MCP tools/call"
            ),
        },
        "declared SDK and MCP correlation boundary",
    )
    need(
        observed["turns"]
        == [
            {"phase": "correlation-1", "subtype": "success", "isError": False},
            {"phase": "correlation-2", "subtype": "success", "isError": False},
        ],
        "consecutive correlation turns completed cleanly",
    )
    sdk_hooks = observed["sdkHooks"]
    need(
        [
            (h["phase"], h["id"], h["tool"], h["decision"], h["injectedUpdatedInput"])
            for h in sdk_hooks
        ]
        == [
            ("correlation-1", "lease-corr-raw-1", MCP + "replace_file", "allow", False),
            ("correlation-2", "lease-corr-raw-2", MCP + "replace_file", "allow", False),
            (
                "correlation-2",
                "lease-corr-hook-transform",
                MCP + "replace_file",
                "allow",
                True,
            ),
        ]
        and all(h["hasToolUseId"] and not h["hasMcpRpcId"] for h in sdk_hooks),
        "PreToolUse correlation hook observations",
    )
    control_frames = observed["sdkControlFrames"]
    if mode == "native":
        need(
            len(control_frames) >= 3
            and all(
                frame["hasRequestId"] and not frame["hasMcpRpcId"]
                for frame in control_frames
            ),
            "native SDK control_request observations carry request_id without MCP rpcId",
        )
    else:
        need(control_frames == [], "fake mode records no native control frames")

    raw_frames = [
        frame for frame in observed["stdioFrames"] if frame["probe"] == "raw-identical"
    ]
    if mode == "native":
        need(
            len(raw_frames) == 2
            and raw_frames[0]["inputDigest"] == raw_frames[1]["inputDigest"]
            and all(
                frame["registeredHostAdmission"] is False
                and frame["echoesHookToolUseId"]
                and frame["matchedHookPaths"] == ["_meta.claudecode/toolUseId"]
                and not frame["carrierMatchesSdkRequestId"]
                and frame["matchedSdkRequestPaths"] == []
                and frame["rpcIdType"] in ("number", "string")
                for frame in raw_frames
            )
            and observed["rawIdenticalInputDigestsMatch"] is True,
            "frozen native 2.1.337 echoes PreToolUse tool_use_id in stdio _meta.claudecode/toolUseId only",
        )
    else:
        need(
            len(raw_frames) == 2
            and raw_frames[0]["inputDigest"] == raw_frames[1]["inputDigest"]
            and all(
                frame["registeredHostAdmission"] is False
                and not frame["echoesHookToolUseId"]
                and not frame["carrierMatchesSdkRequestId"]
                and frame["matchedHookPaths"] == []
                and frame["matchedSdkRequestPaths"] == []
                and frame["rpcIdType"] in ("number", "string")
                for frame in raw_frames
            )
            and observed["rawIdenticalInputDigestsMatch"] is True,
            "simulated MCP 2025-11-25 stdio frames echo no hook or SDK control ID",
        )

    assessment = observed["hookTransformAssessment"]
    transform_obs = assessment["observed"]
    need(
        assessment["mechanism"] == "PreToolUse.hookSpecificOutput.updatedInput"
        and assessment["exposesBearerOrAuthority"] is False
        and isinstance(transform_obs.get("reachedStdio"), bool)
        and isinstance(transform_obs.get("extraKeyPresent"), bool)
        and isinstance(transform_obs.get("probeNonceMatched"), bool)
        and isinstance(transform_obs.get("violatedStrictSchema"), bool),
        "hook updatedInput observation structure",
    )
    if not transform_obs["reachedStdio"]:
        expected_outcome = "not_forwarded_or_refused"
        expected_preserves = None
    elif transform_obs["extraKeyPresent"]:
        expected_outcome = "forwarded_mutating_arguments"
        expected_preserves = not transform_obs["violatedStrictSchema"]
    else:
        expected_outcome = "stripped_before_stdio"
        expected_preserves = not transform_obs["violatedStrictSchema"]
    need(
        assessment["outcome"] == expected_outcome
        and assessment["preservesProductSchema"] is expected_preserves
        and transform_obs
        == {
            "reachedStdio": True,
            "extraKeyPresent": True,
            "probeNonceMatched": True,
            "violatedStrictSchema": True,
        },
        "PreToolUse updatedInput forwards extra non-reserved key into stdio arguments and mutates strict schema",
    )

    expected_carrier = ["_meta.claudecode/toolUseId"] if mode == "native" else []
    need(
        correlation["syntheticVsCarrier"]
        == {
            "syntheticOnly": [
                "endpoint_tool_use_id",
                "arguments.request",
                "arguments.lease",
                "host_turn_label",
                "host_generation",
            ],
            "rawEchoPaths": expected_carrier,
        },
        "raw echo paths carry no host admission",
    )

    expected_raw_reason = (
        "unverified_native_meta_probe"
        if mode == "native"
        else "missing_carrier_identity"
    )
    corr1_requests = [
        r for r in result["workspaceRequests"] if r.get("phase") == "correlation-1"
    ]
    corr2_requests = [
        r for r in result["workspaceRequests"] if r.get("phase") == "correlation-2"
    ]
    need(
        bool(corr1_requests)
        and corr1_requests[-1]["result"]
        == {"isError": True, "payload": {"reason": expected_raw_reason}}
        and bool(corr2_requests)
        and corr2_requests[-1]["results"].get("corr-raw-2")
        == {"isError": True, "payload": {"reason": expected_raw_reason}}
        and corr2_requests[-1]["results"].get("corr-hook-transform")
        == {
            "isError": True,
            "payload": {"reason": "schema_altered_by_hook_transform"},
        },
        "raw correlation calls and hook transform probe stayed effect-free at the endpoint",
    )

    sim = correlation["simulatedVerifier"]
    need(
        sim["provenance"] == "simulated-adverse"
        and sim["distinctCarrierIdsAcrossIdenticalTurns"] is True
        and sim["duplicateHookToolUseIdRejected"] is True
        and sim["strippedSchemaPreserved"] is True
        and sim["bearerDisclosed"] is False
        and sim["effectCount"] == 2
        and sim["targetText"] == "stripped-body\n",
        "simulated private verifier provenance, non-disclosure and fresh effects",
    )
    expected_cases = [
        ("missing-identity", False, "missing_carrier_identity", False, 0, True),
        ("model-authored-id-alone", False, "unknown_carrier_identity", False, 0, True),
        (
            "delayed-old-request-next-turn",
            False,
            "revoked_carrier_identity",
            False,
            0,
            True,
        ),
        (
            "conflicting-arguments",
            False,
            "conflicting_carrier_identity",
            False,
            0,
            True,
        ),
        ("conflicting-tool", False, "conflicting_carrier_identity", False, 0, True),
        ("conflicting-hook-id", False, "conflicting_carrier_identity", False, 0, True),
        ("fresh-control", True, None, True, 1, False),
        ("replay-consumed", False, "replay_carrier_identity", False, 1, True),
        ("hook-transform-strip-verify", True, None, True, 2, False),
        (
            "hook-transform-strip-replay",
            False,
            "replay_carrier_identity",
            False,
            2,
            True,
        ),
    ]
    need(
        [
            (
                item["name"],
                item["accepted"],
                item["reason"],
                item["effectApplied"],
                item["effectCount"],
                item["unchanged"],
            )
            for item in sim["cases"]
        ]
        == expected_cases,
        "simulated private verifier adverse and fresh control outcomes",
    )


def assert_approvals(result, mode, need):
    approvals = result["approvals"]
    need(
        approvals["provenance"]
        == ("original-native" if mode == "native" else "owned-fake")
        and approvals["turnProvenance"] == "scripted-prompt-and-expected-hook-id"
        and approvals["turns"]
        == [
            {"phase": phase, "generation": i, "subtype": "success", "isError": False}
            for i, phase in enumerate(APPROVAL_PHASES, 1)
        ],
        "host-bound turn provenance and consecutive terminals",
    )
    events = [e for e in result["events"] if e.get("operation") == APPROVAL_TOOL]
    admissions = [e for e in events if e["stage"] == "hook-admitted"]
    waiting = [e for e in events if e["stage"] == "awaiting-decision"]
    decisions = [e for e in events if e["stage"] == "decision"]
    effects = [e for e in events if e["stage"] == "effect"]
    hook_verdicts = [
        h["admission"] for h in result["hooks"] if h["tool"] == MCP + APPROVAL_TOOL
    ]
    refusals = [e["reason"] for e in events if e["stage"] == "refusal"]
    digest = hashlib.sha256(
        json.dumps(APPROVAL_INPUT, sort_keys=True, separators=(",", ":")).encode()
    ).hexdigest()
    need(
        hook_verdicts == ["admitted", "admitted"]
        and len(admissions) >= 2
        and len(waiting) >= 2
        and len(decisions) >= 2,
        f"expected two registered hooks and matching pending stdio calls, got hooks {hook_verdicts} and refusals {refusals}",
    )
    for i, hook_id in enumerate(APPROVAL_IDS, 1):
        admission, call, decision = admissions[i - 1], waiting[i - 1], decisions[i - 1]
        need(
            admission
            == {
                "stage": "hook-admitted",
                "operation": APPROVAL_TOOL,
                "generation": i,
                "hookId": hook_id,
                "inputDigest": digest,
            }
            and call["generation"] == i
            and call["hookId"] == hook_id
            and call["lease"] == APPROVAL_INPUT["lease"]
            and call["tool"] == APPROVAL_TOOL
            and call["inputDigest"] == digest
            and type(call["rpcId"]) in (str, int)
            and re.fullmatch(r"[a-f0-9]{64}", call["snapshotDigest"])
            and re.fullmatch(r"[a-f0-9]{64}", call["session"])
            and decision == {**call, "stage": "decision", "approved": i == 1}
            and events.index(admission) < events.index(call) < events.index(decision),
            "strict identical inputs scoped to hook admission, stdio RPC and explicit decision",
        )
    first, second = waiting[:2]
    need(
        first["session"] == second["session"]
        and first["rpcId"] != second["rpcId"]
        and first["snapshotDigest"] != second["snapshotDigest"]
        and effects
        == [
            {
                "stage": "effect",
                "operation": APPROVAL_TOOL,
                "generation": 1,
                "rpcId": first["rpcId"],
                "hookId": first["hookId"],
            }
        ]
        and approvals["targetText"] == APPROVAL_INPUT["text"]
        and events[:9]
        == [
            admissions[0],
            first,
            decisions[0],
            effects[0],
            {
                "stage": "turn-revoked",
                "operation": APPROVAL_TOOL,
                "generation": 1,
                "reason": "terminal",
            },
            admissions[1],
            second,
            decisions[1],
            {
                "stage": "refusal",
                "operation": APPROVAL_TOOL,
                "rpcId": second["rpcId"],
                "hookId": second["hookId"],
                "reason": "host_denied",
            },
        ]
        and events[9]
        == {
            "stage": "turn-revoked",
            "operation": APPROVAL_TOOL,
            "generation": 2,
            "reason": "terminal",
        },
        "one bound effect, fresh refusal for the next identical request and terminal revocations",
    )
    for phase, hook_id, payload, is_error in zip(
        APPROVAL_PHASES,
        APPROVAL_IDS,
        ({"text": APPROVAL_INPUT["text"]}, {"reason": "host_denied"}),
        (False, True),
    ):
        requests = [r for r in result["workspaceRequests"] if r.get("phase") == phase]
        need(
            bool(requests)
            and requests[0]["result"] is None
            and all(
                r["toolUseId"] == hook_id and set(r["tools"]) == TOOLS for r in requests
            )
            and requests[-1]["result"] == {"isError": is_error, "payload": payload},
            "owned endpoint received the matching native or fake stdio tool result",
        )
    if mode == "native":
        need(
            "simulatedAdverse" not in approvals and len(events) == 10,
            "native receipt contains only original approval traffic",
        )
        return
    cases = {
        "consumed replay": "replay_call",
        "delayed prior call": "revoked_call",
        "absent metadata": "missing_carrier_identity",
        "conflicting metadata": "conflicting_carrier_metadata",
        "unregistered call": "unregistered_call",
        "changed lease": "conflicting_input",
        "changed input": "conflicting_input",
        "extra argument": "conflicting_input",
        "changed tool": "conflicting_tool",
        "pending replay": "replay_call",
        "cancelled stdio call": "cancelled",
        "terminal with pending decision": "terminal",
        "duplicate after terminal": "revoked_call",
        "interrupted with pending decision": "interrupted",
        "duplicate after interrupted": "revoked_call",
        "changed snapshot": "target_changed",
        "exhausted table": "unregistered_call",
    }
    if mode == "fake":
        cases.update(
            {
                "approval_expired with pending decision": "approval_expired",
                "duplicate after approval_expired": "revoked_call",
            }
        )
    need(
        approvals["simulatedAdverse"]
        == {
            "provenance": "simulated-adverse",
            "cases": cases,
            "admitted": 16,
            "staleDecisionsRejected": True,
        }
        and len(admissions) == 16
        and sorted(e["reason"] for e in events[10:] if e["stage"] == "refusal")
        == sorted(cases.values()),
        "owned fake adverse cases use real host IPC and stdio without additional effects",
    )


def assert_interrupt(result, mode, need):
    interrupt = result["interrupt"]
    scope = interrupt["scope"]
    need(
        scope
        == {
            "lease": "fixture-lease",
            "request": "interrupt-edit",
            "turn": "interrupt-turn",
            "toolCall": "lease-interrupt-edit",
            "generation": scope["generation"],
            "rpcId": scope["rpcId"],
        }
        and type(scope["rpcId"]) in (int, str),
        "one exact lease, turn, tool call and stdio request",
    )
    timeline = interrupt["timeline"]
    need(
        [
            event
            for event in timeline
            if event
            not in (
                "sdk-wire-request",
                "sdk-wire-response",
                "interrupt-acknowledged",
                "mcp-link-closed",
            )
        ]
        == [
            "host-pending",
            "host-revoked",
            "interrupt-called",
            "late-allow",
            "repeated-allow",
            "different-call-allow",
            "teardown-started",
            "child-joined",
        ]
        and timeline.count("interrupt-acknowledged") == 1
        and timeline.index("interrupt-called")
        < timeline.index("interrupt-acknowledged")
        < timeline.index("teardown-started"),
        "host revocation precedes acknowledged interrupt, with late grants before teardown",
    )
    need(
        timeline.count("mcp-link-closed") == 1
        and timeline.index("interrupt-called")
        < timeline.index("mcp-link-closed")
        < timeline.index("child-joined"),
        "stdio transport closed separately from the direct child waits",
    )
    need(
        interrupt["wireRequests"] == (1 if mode == "native" else 0)
        and interrupt["wireResponses"] == (["success"] if mode == "native" else [])
        and (
            mode != "native"
            or timeline.index("interrupt-called")
            < timeline.index("sdk-wire-request")
            < timeline.index("sdk-wire-response")
            < timeline.index("interrupt-acknowledged")
        )
        and (
            mode != "native"
            or timeline.index("sdk-wire-request") < timeline.index("late-allow")
        ),
        "matching interrupt request and response on the original SDK transport only",
    )
    need(
        isinstance(interrupt.get("terminal", {}).get("subtype"), str)
        and type(interrupt["terminal"].get("isError")) is bool,
        "second turn terminal observed independently of MCP transport",
    )
    expected_exits = [{"code": 0, "signal": None}]
    if mode == "native" and interrupt["terminal"] == {
        "subtype": "error_during_execution",
        "isError": True,
    }:
        expected_exits.append({"code": 1, "signal": None})
    need(
        result["exits"]["peer"] in expected_exits,
        "peer wait matches the independently observed interrupt terminal",
    )
    events = result["events"]
    edit = [
        e
        for e in events
        if e.get("request") == "interrupt-edit" and e["stage"] != "stdio-cancelled"
    ]
    need(
        edit
        == [
            {
                "stage": "proposed",
                **scope,
                "name": "replace_file",
                "file": "draft.txt",
                "before": {"text": REVISION},
                "text": "discard interrupted\n",
            },
            {"stage": "pending", "request": "interrupt-edit", "unchanged": True},
            {"stage": "awaiting-approval", **scope},
            {"stage": "locally-revoked", **scope},
            *(
                {
                    "stage": "allow-attempt",
                    **scope,
                    "accepted": False,
                    "matches": exact,
                    "unchanged": True,
                }
                for exact in (True, True, False)
            ),
            {"stage": "refused", "request": "interrupt-edit", "reason": "revoked"},
        ],
        "late, repeated and differently scoped allows leave the captured draft intact",
    )
    notifications = [
        e for e in events if e["stage"] == "stdio-cancelled" and "operation" not in e
    ]
    matched = {
        "stage": "stdio-cancelled",
        "request": "interrupt-edit",
        "rpcId": scope["rpcId"],
    }
    early = [{**matched, "callActive": True}]
    late = [{**matched, "callActive": False}]
    expected_notifications = {
        "fake": (early,),
        "fake-late-stdio": (late,),
        "fake-local-only": ([],),
        "native": ([], early, late),
    }
    need(
        notifications in expected_notifications[mode],
        "explicit correlated MCP cancellation with active-call timing",
    )
    need(
        events[-1] == {"stage": "host-joined"}
        and events.count({"stage": "stdio-eof"}) == 1
        and events.count({"stage": "host-joined"}) == 1,
        "observed host stdio EOF and completion of host work",
    )
    requests = [r for r in result["workspaceRequests"] if r.get("phase") == "interrupt"]
    need(
        bool(requests)
        and requests[0]["result"] is None
        and all(
            set(r["tools"]) == TOOLS
            and (
                r["result"] is None
                or (
                    r["result"]["isError"]
                    and r["result"]["payload"] in (None, {"reason": "revoked"})
                )
            )
            for r in requests
        ),
        "interrupt turn reached the owned endpoint without a successful late tool result",
    )


def assert_reference_events(events, need):
    refs = [
        {key: value for key, value in event.items() if key != "operation"}
        for event in events
        if event.get("operation") == "read_reference"
    ]
    expected = []
    generation = (
        sum(
            event["stage"] == "proposed"
            and "operation" not in event
            and event.get("request")
            not in ("interrupt-edit", "correlate-same", "correlate-transform")
            for event in events
        )
        + 1
    )

    def approve(name, literal, path, after, approved=None, anchor=None):
        nonlocal generation
        generation += 1
        expected.extend(
            [
                {
                    "stage": "proposed",
                    "request": name,
                    "generation": generation,
                    "name": "read_reference",
                    "lease": "fixture-lease",
                    "literal": literal,
                    "file": path,
                    **({"anchor": anchor} if anchor else {}),
                },
                {"stage": "pending", "request": name, "unchanged": True},
            ]
        )
        if approved is not None:
            expected.append(
                {"stage": "decision", "request": name, "approved": approved}
            )
        expected.append({"request": name, **after})

    for name, (literal, path, text) in APPROVED_READS.items():
        data = text.encode()
        approve(
            name,
            literal,
            path,
            {
                "stage": "delivered",
                "bytes": len(data),
                "sha256": hashlib.sha256(data).hexdigest(),
            },
            approved=True,
            anchor="section" if name == "ref-section" else None,
        )
    post_proposal = {
        "ref-retarget": True,
        "ref-stale": None,
        "ref-cancelled": None,
        "ref-denied": False,
    }
    for name, (literal, reason) in REFUSED_READS.items():
        refusal = {"stage": "refused", "reason": reason}
        if name in post_proposal:
            approve(
                name, literal, "docs/guide.md", refusal, approved=post_proposal[name]
            )
            if name == "ref-stale":
                generation += 1
        else:
            expected.append({"request": REQUEST_ALIASES.get(name, name), **refusal})
    need(refs == expected, "exact scoped host approval, delivery and refusal journal")


def run(case, base, row, node, mode):
    result = case(
        base,
        Path(row["sdk"]),
        Path(row["native"]),
        node,
        "lease",
        lease_mode=mode,
        bound=65,
    )
    receipt = {
        key: value
        for key, value in result.items()
        if key not in ("requests", "driverStderr")
    }
    try:
        assert_lease(result, mode)
    except (ValueError, KeyError, IndexError, TypeError) as error:
        receipt["failure"] = str(error)[:4096]
    return {"mode": mode, **receipt}
