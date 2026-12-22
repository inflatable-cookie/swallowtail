"""One-session lease experiment and bounded receipt checks."""

import hashlib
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
    *(
        MCP + name
        for name in ("read_file", "read_reference", "replace_file", "check_draft")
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
    if PROMPT not in message_text:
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
    refused = (
        NATIVE_DENIALS
        | REFUSED_READS.keys()
        | {
            "denied",
            "cancelled",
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
    expected_hooks = [
        (
            call["id"],
            call["name"],
            "deny" if call["id"].removeprefix("lease-") in NATIVE_DENIALS else "allow",
        )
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

    events = [event for event in result["events"] if "operation" not in event]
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
    assert_reference_events(result["events"], need)


def assert_reference_events(events, need):
    refs = [
        {key: value for key, value in event.items() if key != "operation"}
        for event in events
        if event.get("operation") == "read_reference"
    ]
    expected = []
    generation = (
        sum(
            event["stage"] == "proposed" and "operation" not in event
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
