"""Scripted API peer and receipt checks for the clean trusted checkout."""

import json
import subprocess

SDK_VERSION = "0.3.337"
CASES = ("baseline", "preset-control", "trusted", "deny", "agents-import")
TOOLS = ["Read", "Glob", "Grep", "Edit", "Write", "MultiEdit"]
SKILL = "offline-draft"
DRAFT = "status: draft\n"
REVISED = "status: revised\n"
MARKERS = ("draft", "revised", "denied")
PROMPTS = (
    "Draft the owned fixture and run its verifier.",
    "Revise the same owned fixture and run its verifier again.",
)
SENTINELS = {
    "claude": "OWNED_CLAUDE_INSTRUCTION_484",
    "agents": "OWNED_AGENTS_INSTRUCTION_484",
    "skill": "OWNED_SKILL_BODY_484",
    "reference": "OWNED_SKILL_REFERENCE_484",
}
VERIFIER = """#!/bin/sh
set -eu
case "$1" in
  draft|revised) printf 'status: %s\\n' "$1" | cmp -s draft.txt - ;;
  denied) ;;
  *) exit 2 ;;
esac
printf 'verified:%s\\n' "$1" > "verified-$1"
cat "verified-$1"
"""


def command(phase):
    return f"./verify.sh {phase}"


def setup(server, root, config):
    project = root / "workspace"
    skill = project / "system/skills" / SKILL
    (skill / "references").mkdir(parents=True)
    (project / ".claude").mkdir()
    (project / ".claude/skills").symlink_to(
        "../system/skills", target_is_directory=True
    )
    (project / "CLAUDE.md").write_text(
        SENTINELS["claude"]
        + ("\n\n@AGENTS.md" if server.case == "agents-import" else "")
        + "\n"
    )
    (project / "AGENTS.md").write_text(SENTINELS["agents"] + "\n")
    (skill / "SKILL.md").write_text(
        f"---\nname: {SKILL}\ndescription: Work on the owned draft fixture.\n---\n\n"
        f"{SENTINELS['skill']}\nSee [the reference](references/draft.md).\n"
    )
    reference = skill / "references/draft.md"
    reference.write_text(SENTINELS["reference"] + "\n")
    verifier = project / "verify.sh"
    verifier.write_text(VERIFIER)
    verifier.chmod(0o755)
    git(project, config, "init", "--quiet", "--template=")
    git(project, config, "add", "--all")
    git(project, config, "commit", "--quiet", "-m", "Synthetic trusted draft fixture")
    config.update(
        skill=SKILL,
        tools=TOOLS,
        prompts=PROMPTS[: 2 if server.case == "trusted" else 1],
        commands={phase: command(phase) for phase in MARKERS},
        markers=MARKERS,
    )
    server.draft_project = project
    draft = {"file_path": str(project / "draft.txt")}
    server.draft_actions = {
        "trusted": (
            (
                ("skill", "Skill", {"skill": SKILL}),
                ("reference", "Read", {"file_path": str(reference)}),
                ("write", "Write", {**draft, "content": DRAFT}),
                ("verify-draft", "Bash", {"command": command("draft")}),
            ),
            (
                ("read-draft", "Read", draft),
                (
                    "edit",
                    "Edit",
                    {
                        **draft,
                        "old_string": "status: draft",
                        "new_string": "status: revised",
                    },
                ),
                ("verify-revised", "Bash", {"command": command("revised")}),
                ("read-revised", "Read", draft),
            ),
        ),
        "deny": ((("verify-denied", "Bash", {"command": command("denied")}),),),
    }.get(server.case, ((),))


def git(project, config, *args):
    return subprocess.check_output(
        [
            "git",
            "-c",
            "user.name=Owned fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
            *args,
        ],
        cwd=project,
        env={
            "HOME": config["environment"]["HOME"],
            "PATH": config["environment"]["PATH"],
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": "/dev/null",
        },
        text=True,
        timeout=5,
    ).splitlines()


def snapshot(project):
    return {
        name: (project / name).read_bytes().decode("utf-8", errors="backslashreplace")
        if (project / name).is_file()
        else None
        for name in ["draft.txt", *(f"verified-{phase}" for phase in MARKERS)]
    }


def reply(server, body):
    messages = body.get("messages", [])
    message_text = json.dumps(messages)
    if PROMPTS[0] not in message_text and PROMPTS[1] not in message_text:
        return None
    turn = int(PROMPTS[1] in message_text)
    context = message_text + json.dumps(body.get("system"))
    tools = {tool["name"] for tool in body.get("tools", []) if "name" in tool}
    results = {
        part["tool_use_id"]: {
            "error": part.get("is_error", False),
            "content": part.get("content"),
        }
        for message in messages
        if isinstance(message.get("content"), list)
        for part in message["content"]
        if part.get("type") == "tool_result"
        and part["tool_use_id"].startswith("owned-484-")
    }
    next_call = next(
        (
            {
                "type": "tool_use",
                "name": name,
                "id": f"owned-484-{key}",
                "input": payload,
            }
            for key, name, payload in server.draft_actions[turn]
            if f"owned-484-{key}" not in results and name in tools
        ),
        None,
    )
    server.workspace_requests.append(
        {
            "turn": turn + 1,
            "instructions": [
                key for key in ("claude", "agents") if SENTINELS[key] in context
            ],
            "skillBody": SENTINELS["skill"] in context,
            "tools": sorted(tools),
            "results": results,
            "files": snapshot(server.draft_project),
            "next": next_call["id"] if next_call else None,
        }
    )
    return next_call


def assert_receipt(result, scenario, mode):
    errors = []

    def require(condition, message):
        if not condition:
            errors.append(message)

    require(
        result["driverWaitCode"] == 0 and not result.get("failure"), "driver failed"
    )
    launch = result.get("launch", {})
    require(launch.get("cwd") == "workspace", "unexpected cwd")
    require(
        result.get("provider")
        == ("simulated" if mode == "fake" else "original-native"),
        "unexpected evidence source",
    )
    require(
        result.get("peerExit")
        == ({"code": 0, "signal": None} if mode == "native" else None),
        "unexpected native exit",
    )
    turns = result.get("turns", [])
    require(
        len(turns) == (2 if scenario == "trusted" else 1)
        and all(t["subtype"] == "success" and not t["isError"] for t in turns),
        "unsuccessful or missing turn result",
    )
    require(
        bool(turns)
        and len({t["session"] for t in turns}) == 1
        and bool(turns[0]["session"]),
        "turns must share a session",
    )
    require(not result.get("transcripts"), "nonpersistent query wrote a transcript")
    require(
        all(value is False for value in result.get("sources", {}).values())
        and len(result.get("sources", {})) == 8,
        "fixture has extra configuration inputs",
    )
    require(result.get("mcp") == [], "MCP server was loaded")
    require(isinstance(result.get("agents"), list), "missing native agent inventory")
    rows = result["workspaceRequests"]
    require(bool(rows), "no owned endpoint requests")
    visible = {value for row in rows for value in row["instructions"]}
    listed = SKILL in result.get("commands", [])
    tools = {value for row in rows for value in row["tools"]}
    callbacks = result.get("callbacks", [])
    files = result.get("files", {})
    git_status = result.get("gitStatus")
    script_results = {
        key.removeprefix("owned-484-"): value
        for row in rows
        for key, value in row["results"].items()
    }

    if scenario == "baseline":
        require(
            not visible and not listed and {"Bash", "Skill"}.isdisjoint(tools),
            "restricted discovery or tool exposure",
        )
        require(
            {"Read", "Write", "Edit"}.issubset(tools), "baseline edit tools missing"
        )
    if scenario == "agents-import":
        require({"claude", "agents"} <= visible, "explicit AGENTS.md import missing")
    if scenario == "preset-control":
        require("claude" in visible and listed, "preset discovery control failed")
    if scenario == "trusted":
        require("claude" in visible, "direct CLAUDE.md discovery missing")
        require(listed, "linked project skill missing from initialization")
        require(
            any(
                row["skillBody"] and "owned-484-skill" in row["results"] for row in rows
            ),
            "launched skill body missing from the model-bound context",
        )
        expected = {
            "skill": "Launching skill: " + SKILL,
            "reference": SENTINELS["reference"],
            "write": None,
            "verify-draft": "verified:draft",
            "read-draft": DRAFT.strip(),
            "edit": None,
            "verify-revised": "verified:revised",
            "read-revised": REVISED.strip(),
        }
        for key, marker in expected.items():
            observed = script_results.get(key)
            require(
                observed is not None
                and not observed["error"]
                and (marker is None or marker in str(observed["content"])),
                f"{key} result differs",
            )
        wanted = [
            ("verify-draft", DRAFT, None, None, 1),
            ("verify-revised", REVISED, "verified:draft\n", None, 2),
        ]
        for key, byte_value, prior, current, turn in wanted:
            matching = [row for row in rows if row["next"] == f"owned-484-{key}"]
            require(
                len(matching) == 1
                and matching[0]["turn"] == turn
                and matching[0]["files"]["draft.txt"] == byte_value
                and matching[0]["files"]["verified-draft"] == prior
                and matching[0]["files"]["verified-revised"] == current,
                f"wrong bytes or order before {key}",
            )
        require(
            files
            == {
                "draft.txt": REVISED,
                "verified-draft": "verified:draft\n",
                "verified-revised": "verified:revised\n",
                "verified-denied": None,
            },
            "final draft or verifier bytes differ",
        )
        require(
            git_status == ["?? draft.txt", "?? verified-draft", "?? verified-revised"],
            "unexpected Git worktree changes",
        )
        expected_callbacks = [
            ("Bash", command("draft"), "allow", 1),
            ("Bash", command("revised"), "allow", 2),
        ]
    else:
        require(
            files
            == dict.fromkeys(["draft.txt", *(f"verified-{phase}" for phase in MARKERS)])
            and git_status == [],
            "control changed the checkout",
        )
        expected_callbacks = []
    if scenario == "deny":
        require(
            script_results.get("verify-denied", {}).get("error") is True,
            "denied verification did not return an error",
        )
        expected_callbacks = [("Bash", command("denied"), "deny", 1)]
    # Skill may prompt on this option set; the callback may allow only the exact skill.
    skill_calls = [row for row in callbacks if row["tool"] == "Skill"]
    require(
        not skill_calls
        or (
            scenario == "trusted"
            and len(skill_calls) == 1
            and skill_calls[0]["selector"] == SKILL
            and skill_calls[0]["decision"] == "allow"
            and skill_calls[0]["turn"] == 1
        ),
        "unexpected Skill callback",
    )
    actual = [
        (row["tool"], row["selector"], row["decision"], row["turn"])
        for row in callbacks
        if row["tool"] != "Skill"
    ]
    require(actual == expected_callbacks, f"unexpected callback sequence: {actual}")
    for row in callbacks:
        if row["tool"] == "Bash":
            phase = row["selector"].split(" ")[-1]
            target = f"verified-{phase}"
            require(
                row["before"] == row["pending"]
                and row["pending"].get(target) is None
                and (
                    phase == "denied"
                    or row["pending"].get("draft.txt") == f"status: {phase}\n"
                ),
                "verifier effect preceded callback response or draft bytes differ",
            )
    if errors:
        raise ValueError("; ".join(errors))
