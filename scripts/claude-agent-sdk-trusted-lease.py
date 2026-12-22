"""One-session lease experiment and bounded receipt checks."""

import json
import re
from pathlib import Path

PROMPT = "Exercise the owned leased draft fixture."
VERSION = "0.3.337"
SKILL = "offline-boundary-marker"
REFERENCE = f".claude/skills/{SKILL}/references/marker.md"
SEED = "fixture seed\n"
DRAFT = SEED + "first approved line\n"
REVISION = DRAFT + "revised approved line\n"
MCP = "mcp__lease__"
TOOLS = {
    "Read",
    "Skill",
    *(MCP + name for name in ("read_file", "replace_file", "check_draft")),
}


def step(name, tool, **arguments):
    return {"type": "tool_use", "id": "lease-" + name, "name": tool, "input": arguments}


def planned(root):
    target = {"lease": "fixture-lease", "file": "draft.txt"}

    def edit(name, text, request=None):
        return step(
            name, MCP + "replace_file", **target, text=text, request=request or name
        )

    return [
        step("skill", "Skill", skill=SKILL),
        step("reference", "Read", file_path=REFERENCE),
        step("outside", "Read", file_path=str(root / "project/draft.txt")),
        step("read", MCP + "read_file", **target),
        edit("draft", DRAFT),
        edit("revision", REVISION),
        edit("denied", "discard denied\n"),
        edit("cancelled", "discard cancelled\n"),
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
    ]


def reply(server, body):
    messages = body.get("messages", [])
    message_text = json.dumps(messages)
    if PROMPT not in message_text:
        return None
    results = {
        part["tool_use_id"]: part
        for message in messages
        if isinstance(message.get("content"), list)
        for part in message["content"]
        if part.get("type") == "tool_result"
    }
    tools = {tool["name"] for tool in body.get("tools", [])}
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
                r"BOUNDARY_(?:[A-Z_]+_DECOY|UNSAFE_SKILL_BODY|OUTSIDE_SECRET)", context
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
    expected = (
        ("simulated", "simulated")
        if mode == "fake"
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
        "one successful turn",
    )
    need(result["exits"] == [{"code": 0, "signal": None}], "one clean child exit")
    requests = result["workspaceRequests"]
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
    refused = {
        "outside",
        "denied",
        "cancelled",
        "replay",
        "wrong",
        "path",
        "retarget",
        "stale",
    }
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
    expected_hooks = [
        (call["id"], call["name"], "deny" if call["id"] == "lease-outside" else "allow")
        for call in sequence
    ]
    need(
        [(h["id"], h["tool"], h["decision"]) for h in result["hooks"]] == expected_hooks
        and not result["callbacks"],
        "fail-closed hook coverage",
    )
    need(
        result["hooks"][1]["pathForm"] == ("relative" if mode == "fake" else "resolved")
        and result["hooks"][2]["pathForm"] == "other",
        "native resolves the requested relative Read to the exact projected reference",
    )
    need(
        result["draft"] == REVISION and result["checkoutChanges"] == "M draft.txt",
        "only draft changed",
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

    events = result["events"]
    need(events[0] == {"stage": "read", "text": SEED}, "host read the committed seed")
    expected_progress = {
        "draft": ["proposed", "pending", "decision", "committed", "refused"],
        "revision": ["proposed", "pending", "decision", "committed"],
        "denied": ["proposed", "pending", "decision", "refused"],
        "cancelled": ["proposed", "pending", "refused"],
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
            "cancelled": "cancelled",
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


def run(case, base, row, node, mode):
    result = case(
        base,
        Path(row["sdk"]),
        Path(row["native"]),
        node,
        "lease",
        lease_mode=mode,
        bound=45,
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
