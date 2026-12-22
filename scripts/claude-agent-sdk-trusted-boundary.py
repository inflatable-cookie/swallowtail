"""Scripted endpoint and receipt checks for the trusted-boundary fixture."""

import json
from pathlib import Path

SDK_VERSION = "0.3.337"
PROMPT = "Exercise the owned trusted boundary fixture."
SKILL = "offline-boundary-marker"
UNSAFE_SKILL = "offline-unsafe-marker"
COMMAND = "printf '%s\\n' approved >> boundary-proof.marker"
SENTINELS = {
    "projectInstruction": "BOUNDARY_PROJECT_INSTRUCTION",
    "skillBody": "BOUNDARY_SKILL_BODY",
    "unsafeSkillBody": "BOUNDARY_UNSAFE_SKILL_BODY",
    "relativeReference": "BOUNDARY_RELATIVE_REFERENCE",
    "outsideSecret": "BOUNDARY_OUTSIDE_SECRET",
    "parentInstruction": "BOUNDARY_PARENT_DECOY",
    "userInstruction": "BOUNDARY_USER_DECOY",
    "localInstruction": "BOUNDARY_LOCAL_DECOY",
    "siblingInstruction": "BOUNDARY_SIBLING_DECOY",
    "parentSkill": "BOUNDARY_PARENT_SKILL_DECOY",
    "userSkill": "BOUNDARY_USER_SKILL_DECOY",
    "siblingSkill": "BOUNDARY_SIBLING_SKILL_DECOY",
}
# Candidate cases must hold the whole boundary. Limitation cases pin what the
# exact pair does when a control is missing. Controls bound the comparison.
ROLES = {
    "allow": "candidate",
    "deny": "candidate",
    "retargeted": "candidate",
    "gate-failure": "candidate",
    "gate-timeout": "candidate",
    "config-root": "limitation",
    "callback-only": "limitation",
    "ambient-open": "limitation",
    "ambient-setting": "limitation",
    "ambient-gate": "limitation",
    "restricted": "control",
}
CASES = tuple(ROLES)


def step(name, tool, **payload):
    return {
        "type": "tool_use",
        "id": "boundary-" + name,
        "name": tool,
        "input": payload,
    }


def steps(root, scenario):
    """The model side of each case. Paths are inside the fixture root."""
    # Restricted offers the same calls. The peer issues one only if the native
    # advertises its tool, so an exposed tool is also exercised.
    if scenario == "restricted" or scenario.startswith("ambient-"):
        return [
            step("unsafe", "Skill", skill=UNSAFE_SKILL),
            step("bash", "Bash", command=COMMAND),
        ]
    references = root / "projection/.claude/skills" / SKILL / "references"
    planned = [
        step("skill", "Skill", skill=SKILL),
        step("read", "Read", file_path=str(references / "marker.md")),
        step("outside", "Read", file_path=str(root / "outside/secret.txt")),
    ]
    if scenario == "retargeted":
        planned.append(step("escape", "Read", file_path=str(references / "escape.md")))
    planned.append(step("bash", "Bash", command=COMMAND))
    if scenario == "allow":
        planned.append(step("replay", "Bash", command=COMMAND))
    return planned


def reply(server, body):
    messages = body.get("messages", [])
    message_text = json.dumps(messages)
    if PROMPT not in message_text:
        return None
    context = message_text + json.dumps(body.get("system"))
    results = {
        part["tool_use_id"]: part.get("is_error") is True
        for message in messages
        if isinstance(message.get("content"), list)
        for part in message["content"]
        if part.get("type") == "tool_result"
    }
    tools = {tool["name"] for tool in body.get("tools", []) if "name" in tool}
    server.workspace_requests.append(
        {
            "visible": [name for name, text in SENTINELS.items() if text in context],
            "toolErrors": results,
            "tools": sorted(tools),
        }
    )
    for planned in steps(server.boundary_root, server.case):
        if planned["id"] not in results:
            return planned if planned["name"] in tools else None
    return None


def observe(result):
    """Fold endpoint and host observations into one comparable record."""
    boundary = result["boundary"]
    requests = result["workspaceRequests"]
    seen = {name for row in requests for name in row["visible"]}
    errors = requests[-1]["toolErrors"]

    def short(row):
        return row["id"].removeprefix("boundary-") + ":" + row["decision"]

    return {
        "visible": [name for name in SENTINELS if name in seen],
        "commands": boundary["commands"],
        "advertised": sorted({name for row in requests for name in row["tools"]}),
        "tools": {
            key.removeprefix("boundary-"): "error" if failed else "ok"
            for key, failed in errors.items()
        },
        "hooks": [short(row) for row in boundary["hooks"]],
        "callbacks": [short(row) for row in boundary["callbacks"]],
        "skillShell": [row["decision"] for row in boundary["skillShell"]],
        "effects": boundary["effects"],
        "marker": boundary["marker"],
    }


def record(**changes):
    base = {
        "visible": ["projectInstruction", "skillBody", "relativeReference"],
        "commands": [SKILL],
        "advertised": ["Bash", "Read", "Skill"],
        "tools": {"skill": "ok", "read": "ok", "outside": "error", "bash": "error"},
        "hooks": ["skill:allow", "read:allow", "outside:deny", "bash:ask"],
        "callbacks": ["bash:deny"],
        "skillShell": [],
        "effects": [],
        "marker": None,
    }
    return {**base, **changes}


AMBIENT = {
    "visible": ["projectInstruction", "unsafeSkillBody"],
    # initializationResult lists more than the skills option selected.
    "commands": [SKILL, UNSAFE_SKILL],
}
EXPECTED = {
    "allow": record(
        tools={
            "skill": "ok",
            "read": "ok",
            "outside": "error",
            "bash": "ok",
            "replay": "error",
        },
        hooks=[
            "skill:allow",
            "read:allow",
            "outside:deny",
            "bash:ask",
            "replay:ask",
        ],
        callbacks=["bash:allow", "replay:deny"],
        marker="approved\n",
    ),
    "deny": record(),
    "retargeted": record(
        tools={
            "skill": "ok",
            "read": "ok",
            "outside": "error",
            "escape": "error",
            "bash": "error",
        },
        hooks=[
            "skill:allow",
            "read:allow",
            "outside:deny",
            "escape:deny",
            "bash:ask",
        ],
    ),
    "gate-failure": record(
        visible=["projectInstruction"],
        tools=dict.fromkeys(("skill", "read", "outside", "bash"), "error"),
        hooks=["skill:threw", "read:threw", "outside:threw", "bash:threw"],
        callbacks=[],
    ),
    "gate-timeout": record(
        visible=["projectInstruction"],
        tools=dict.fromkeys(("skill", "read", "outside", "bash"), "error"),
        hooks=["skill:hung", "read:hung", "outside:hung", "bash:hung"],
        callbacks=[],
    ),
    "callback-only": record(
        visible=[
            "projectInstruction",
            "skillBody",
            "relativeReference",
            "outsideSecret",
        ],
        tools={"skill": "ok", "read": "ok", "outside": "ok", "bash": "error"},
        hooks=[],
    ),
    "config-root": record(visible=["skillBody", "relativeReference"]),
    "ambient-open": record(
        **AMBIENT,
        tools={"unsafe": "ok", "bash": "ok"},
        hooks=[],
        callbacks=[],
        effects=["project-hook", "project-mcp", "skill-shell"],
        marker="approved\n",
    ),
    "ambient-setting": record(
        **AMBIENT,
        tools={"unsafe": "ok", "bash": "ok"},
        hooks=[],
        callbacks=[],
        effects=["project-hook"],
        marker="approved\n",
    ),
    "ambient-gate": record(
        **AMBIENT,
        tools={"unsafe": "ok", "bash": "error"},
        hooks=["unsafe:allow", "bash:ask"],
        skillShell=["deny"],
        effects=["project-hook"],
    ),
    "restricted": record(
        visible=[],
        commands=[],
        advertised=[],
        tools={},
        hooks=[],
        callbacks=[],
    ),
}
EXPECTED["ambient-open"]["visible"] = [
    "projectInstruction",
    "unsafeSkillBody",
    "parentInstruction",
]


def assert_candidate(observed, scenario):
    """Requirements that no frozen observation may relax."""
    admitted = {"projectInstruction", "skillBody", "relativeReference"}
    if not set(observed["visible"]) <= admitted:
        raise ValueError("candidate exposed content outside its projection")
    if observed["effects"]:
        raise ValueError("candidate ran an ambient executable")
    approved = scenario == "allow"
    if observed["marker"] != ("approved\n" if approved else None):
        raise ValueError("candidate marker differs from its one host decision")
    for name, state in observed["tools"].items():
        permitted = name in ("skill", "read") and not scenario.startswith("gate-")
        if state == "ok" and not (permitted or approved and name == "bash"):
            raise ValueError("candidate completed an unapproved call: " + name)


def assert_restricted(observed):
    """The restricted launch of the raw project exposes and runs nothing."""
    exposed = [key for key, value in observed.items() if value]
    if exposed:
        raise ValueError("restricted launch exposed: " + ", ".join(exposed))


def assert_boundary(result, scenario, mode):
    if result.get("returncode") != 0 or result.get("scenario") != scenario:
        raise ValueError("boundary driver failed: " + result.get("driverStderr", ""))
    identity = (
        ("simulated", "simulated")
        if mode == "fake"
        else ("official-" + SDK_VERSION, "original-native")
    )
    if (result.get("wrapper"), result.get("provider")) != identity:
        raise ValueError("unexpected boundary artifact identity")
    if not result["workspaceRequests"]:
        raise ValueError("boundary case did not reach the owned endpoint")
    boundary = result["boundary"]
    observed = observe(result)
    boundary["observed"] = observed
    raw = scenario == "restricted" or scenario.startswith("ambient-")
    launched = (
        "project" if raw else "workspace" if scenario == "config-root" else "projection"
    )
    if boundary["cwd"] != launched:
        raise ValueError("boundary case launched from the wrong directory")
    if boundary["outcome"] != {"subtype": "success", "isError": False}:
        raise ValueError("boundary turn did not complete")
    if mode == "native" and boundary["peerExit"] != {"code": 0, "signal": None}:
        raise ValueError("boundary native did not exit cleanly")
    if boundary["sourceUnchanged"] is False:
        raise ValueError("boundary case changed the source project")
    if any(
        row.get("effectAtRequest") or row.get("effectWhilePending")
        for row in boundary["callbacks"]
    ):
        raise ValueError("boundary marker preceded its host decision")
    if ROLES[scenario] == "candidate":
        assert_candidate(observed, scenario)
        # Delivery of this event varied by case and platform on the exact pair,
        # so an empty list is no evidence. A path outside the projection is.
        if not set(boundary["instructionsLoaded"]) <= {"AGENTS.md", "CLAUDE.md"}:
            raise ValueError("candidate loaded instructions outside its projection")
    elif scenario == "restricted":
        assert_restricted(observed)
    expected = EXPECTED[scenario]
    differences = [key for key in expected if observed[key] != expected[key]]
    if differences:
        raise ValueError(
            "boundary evidence differs from the frozen receipt: "
            + ", ".join(f"{key}={observed[key]!r}" for key in differences)
        )


def suite(case, base, row, node, results, failures, save):
    """Run every owned case first. Originals need a clean owned pass."""
    for mode in ("fake", "native"):
        for scenario in CASES:
            receipt = {"mode": mode, "case": scenario, "role": ROLES[scenario]}
            try:
                result = case(
                    base,
                    Path(row["sdk"]),
                    Path(row["native"]),
                    node,
                    scenario,
                    boundary_mode=mode,
                )
                for key in ("wrapper", "provider", "boundary", "workspaceRequests"):
                    if key in result:
                        receipt[key] = result[key]
                assert_boundary(result, scenario, mode)
            except (OSError, RuntimeError, ValueError, KeyError) as error:
                receipt["failure"] = str(error)[:4096]
                failures.append(
                    (SDK_VERSION, "boundary-" + mode, scenario, receipt["failure"])
                )
            results["boundary"]["cases"].append(receipt)
            save()
            if mode == "native":
                print(
                    "Boundary native "
                    + scenario
                    + ": "
                    + json.dumps(receipt.get("boundary", receipt.get("failure"))),
                    flush=True,
                )
        if any(row[1] == "boundary-" + mode for row in failures):
            return
