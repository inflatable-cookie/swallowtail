"""Scripted API peer and receipt checks for the clean trusted checkout."""

import json
import re
import subprocess
from pathlib import Path

SDK_VERSION = "0.3.337"
CASES = ("baseline", "preset-control", "trusted", "deny", "agents-import")
PREPARED_CASES = ("restricted-draft", "trusted-draft")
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


def prepared_verifier(phase):
    return {"command": command(phase), "description": f"Run the owned {phase} verifier"}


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


def prepared_layout(project):
    base = f"system/skills/{SKILL}"
    return {
        name: {
            "target": (project / name).readlink().as_posix(),
            "resolved": (project / name)
            .resolve(strict=True)
            .relative_to(project)
            .as_posix(),
        }
        for name in ("CLAUDE.md", f".claude/skills/{SKILL}", f".agents/skills/{SKILL}")
    }, base


def setup_prepared(server, root, config):
    project = root / "workspace"
    skill = project / "system/skills" / SKILL
    skill.mkdir(parents=True)
    for directory in (".claude", ".agents"):
        aliases = project / directory / "skills"
        aliases.mkdir(parents=True)
        (aliases / SKILL).symlink_to(
            f"../../system/skills/{SKILL}", target_is_directory=True
        )
        (aliases.parent / "fixture.json").write_text(
            json.dumps({"fixture": f"OWNED_{directory[1:].upper()}_DECOY_486"}) + "\n"
        )
    (project / "CLAUDE.md").symlink_to("AGENTS.md")
    (project / "AGENTS.md").write_text("OWNED_AGENTS_LINK_INSTRUCTION_486\n")
    (skill / "SKILL.md").write_text(
        f"---\nname: {SKILL}\ndescription: Work on the owned draft fixture.\n---\n\n"
        "OWNED_LINK_SKILL_BODY_486\nRead the reference at ../../fixture.json.\n"
    )
    reference = (skill.resolve(strict=True) / "../../fixture.json").resolve()
    reference.write_text('{"fixture":"OWNED_CANONICAL_REFERENCE_486"}\n')
    verifier = project / "verify.sh"
    verifier.write_text(VERIFIER.replace(' > "verified-$1"', ' >> "verified-$1"'))
    verifier.chmod(0o755)
    git(project, config, "init", "--quiet", "--template=")
    git(project, config, "add", "--all")
    git(project, config, "commit", "--quiet", "-m", "Synthetic prepared draft fixture")
    config.update(prompts=PROMPTS, preparedDraft=True)
    server.draft_project = project
    server.draft_reference = reference
    server.draft_sent = set()
    file = {"file_path": str(project / "draft.txt")}
    server.draft_actions = (
        (
            (
                ("skill", "Skill", {"skill": SKILL}),
                ("reference", "Read", {"file_path": str(reference)}),
                ("write", "Write", {**file, "content": DRAFT}),
                ("deny", "Bash", prepared_verifier("denied")),
                ("verify-draft", "Bash", prepared_verifier("draft")),
            ),
            (
                ("read-draft", "Read", file),
                (
                    "edit",
                    "Edit",
                    {
                        **file,
                        "old_string": "status: draft",
                        "new_string": "status: revised",
                        "replace_all": False,
                    },
                ),
                ("verify-revised", "Bash", prepared_verifier("revised")),
                ("read-revised", "Read", file),
            ),
        )
        if server.case == "trusted-draft"
        else ((), ())
    )


def prepared_reply(server, body):
    messages = body.get("messages", [])
    message_text = json.dumps(messages)
    if not any(prompt in message_text for prompt in PROMPTS):
        return None
    turn = int(PROMPTS[1] in message_text)
    context = message_text + json.dumps(body.get("system"))
    tools = sorted(tool["name"] for tool in body.get("tools", []) if "name" in tool)
    blocks = [
        part
        for message in messages
        if isinstance(message.get("content"), list)
        for part in message["content"]
        if isinstance(part, dict)
    ]
    results = {
        part["tool_use_id"]: {
            "error": part.get("is_error", False),
            "content": part.get("content"),
        }
        for part in blocks
        if part.get("type") == "tool_result"
        and part["tool_use_id"].startswith("owned-486-")
    }
    calls = {
        part["id"]: {"name": part["name"], "input": part["input"]}
        for part in blocks
        if part.get("type") == "tool_use" and part["id"].startswith("owned-486-")
    }
    next_call = None
    for key, name, payload in server.draft_actions[turn]:
        identity = f"owned-486-{key}"
        if identity not in server.draft_sent and name in tools:
            server.draft_sent.add(identity)
            next_call = {
                "type": "tool_use",
                "id": identity,
                "name": name,
                "input": payload,
            }
            break
    # Record Native's reported base separately. The scripted path always uses
    # the fixture's canonical skill base, including when Native reports an alias.
    skill_bases = sorted(
        set(re.findall(r"Base directory for this skill: ([^\s\"\\]+)", context))
    )
    server.workspace_requests.append(
        {
            "turn": turn + 1,
            "instruction": "OWNED_AGENTS_LINK_INSTRUCTION_486" in context,
            "skillBody": "OWNED_LINK_SKILL_BODY_486" in context,
            "literalReference": "../../fixture.json" in context,
            "skillBases": skill_bases,
            "canonicalSentinel": "OWNED_CANONICAL_REFERENCE_486" in context,
            "decoySentinels": [
                name
                for name in ("CLAUDE", "AGENTS")
                if f"OWNED_{name}_DECOY_486" in context
            ],
            "tools": tools,
            "results": results,
            "calls": calls,
            "files": snapshot(server.draft_project),
            "sent": next_call,
        }
    )
    return next_call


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


def assert_prepared(receipt, scenario, mode):
    """Check each layer of the same run, retaining all discrepancies."""
    trusted = scenario == "trusted-draft"
    errors = []

    def require(condition, message):
        if not condition:
            errors.append(message)

    require(
        receipt.get("driverWaitCode") == 0 and not receipt.get("failure"),
        f"prepared driver failed: {receipt.get('driverStderr')}",
    )
    require(
        receipt.get("provider")
        == ("simulated" if mode == "fake" else "original-native"),
        "unexpected evidence source",
    )
    events = receipt.get("events", [])
    require(0 < len(events) <= 128, "wire observation bound")

    def of(name):
        return [event for event in events if event.get("event") == name]

    spawn = of("spawn")
    require(
        len(spawn) == receipt.get("children") == 1 and receipt.get("allWaited"),
        "expected one joined native child",
    )
    require(
        [(row["code"], row["signal"]) for row in of("native_exit")] == [(0, None)]
        and receipt.get("driverWaitObserved"),
        "native and prepared waits",
    )
    args = spawn[0]["args"] if spawn else []

    def flag(name):
        for index, arg in enumerate(args):
            key, separator, value = arg.partition("=")
            if key == name:
                if separator:
                    return value
                return args[index + 1] if index + 1 < len(args) else None
        return None

    explicit = {*TOOLS, "Bash", "Skill"} if trusted else set(TOOLS)
    require(set((flag("--tools") or "").split(",")) == explicit, "exact selected tools")
    require(
        flag("--setting-sources") == ("project" if trusted else "")
        and flag("--permission-mode") == "acceptEdits"
        and flag("--permission-prompt-tool") == "stdio",
        "native launch policy",
    )
    require(
        "--no-session-persistence" in args
        and not any(
            arg.split("=")[0]
            in {
                "--resume",
                "--continue",
                "--allowedTools",
                "--allowed-tools",
                "--dangerously-skip-permissions",
                "--allow-dangerously-skip-permissions",
                "--system-prompt",
                "--append-system-prompt",
                "--add-dir",
            }
            for arg in args
        ),
        "unexpected launch grant, prompt, or replay",
    )
    opens = [
        event.get("data", {}) for event in events if event.get("command") == "open"
    ]
    require(
        len(opens) == 1
        and opens[0].get("trustedProject")
        == ("claude-agent.sdk.trusted-project-v1" if trusted else None)
        and opens[0].get("persistSession") is False,
        "prepared selection receipt",
    )
    mcp = flag("--mcp-config")
    require(
        not of("native_mcp_status")
        and (not mcp or json.loads(mcp) == {"mcpServers": {}}),
        "unexpected native MCP configuration",
    )

    layout = {
        "CLAUDE.md": {"target": "AGENTS.md", "resolved": "AGENTS.md"},
        **{
            f".{source}/skills/{SKILL}": {
                "target": f"../../system/skills/{SKILL}",
                "resolved": f"system/skills/{SKILL}",
            }
            for source in ("claude", "agents")
        },
    }
    require(
        layout == receipt.get("layoutBefore") == receipt.get("layoutAfter"),
        "link layout or resolved identity drift",
    )
    cwd = Path(spawn[0]["cwd"]) if spawn else Path("/")
    canonical = cwd / f"system/skills/{SKILL}"
    require(
        receipt.get("canonicalSkillBase") == f"system/skills/{SKILL}"
        and receipt.get("scriptedReadPath")
        == str(canonical.parent.parent / "fixture.json"),
        "scripted Read must use the canonical skill base",
    )
    commands = of("native_commands") or of("native_init")
    require(
        bool(commands)
        and all(
            sum(name.lstrip("/") == SKILL for name in row["commands"]) == int(trusted)
            for row in commands
        ),
        "expected exactly one skill discovery with project selection and none without",
    )
    results = of("native_result")
    sessions = {row.get("session") for row in results + of("native_init")}
    turn_count = 2 if trusted else 1
    require(
        len(results) == turn_count
        and len(sessions) == 1
        and all(sessions)
        and all(
            row["subtype"] == "success" and row["isError"] is False for row in results
        ),
        "expected successful native results from one session",
    )
    prompts = [row.get("prompt") for row in of("native_user_frame")]
    require(
        len(prompts) == turn_count
        and all(
            prompt in json.dumps(frame)
            and not any(
                other in json.dumps(frame) for other in PROMPTS if other != prompt
            )
            for prompt, frame in zip(PROMPTS, prompts)
        )
        and receipt.get("transcripts") == [],
        "unexpected transcript persistence or prompt replay",
    )

    turns = [receipt, receipt.get("nextTurn", {})] if trusted else [receipt]
    callbacks = []
    for turn in turns:
        runtime = turn.get("runtimeEvents", [])
        sequences = [event["sequence"] for event in runtime]
        require(
            turn.get("terminalStatus") == "Completed"
            and turn.get("output") == "continued"
            and 0 < len(runtime) <= 64
            and runtime[0]["kind"] == "Started"
            and sequences == sorted(set(sequences)),
            "bounded ordered public turn events",
        )
        callbacks.extend(turn.get("callbacks", []))
    expected = (
        [
            ("turn", "denied", "deny"),
            ("turn", "draft", "allow"),
            ("next", "revised", "allow"),
        ]
        if trusted
        else []
    )
    require(
        [
            (row["turn"], row["payload"].get("command"), row["decision"])
            for row in callbacks
        ]
        == [(turn, command(phase), decision) for turn, phase, decision in expected],
        f"unexpected public callback sequence: {callbacks}",
    )
    require(
        len({row["id"] for row in callbacks}) == len(callbacks),
        "callback identity reused",
    )
    wire_callbacks = [event for event in events if event.get("type") == "callback"]
    require(
        len(wire_callbacks) == len(callbacks), "wire and consumer callback count differ"
    )
    for row, (_, phase, _) in zip(callbacks, expected):
        payload, pending = row["payload"], row["pending"]
        require(
            payload.get("toolName") == "Bash"
            and payload.get("truncated") is False
            and payload.get("commandByteLength") == len(command(phase))
            and row["before"] == pending
            and pending.get(f"verified-{phase}") is None
            and pending.get("verified-denied") is None
            and pending.get("draft.txt") == (REVISED if phase == "revised" else DRAFT),
            f"unexpected pending state for {phase}",
        )

    rows = receipt.get("workspaceRequests", [])
    require(
        0 < len(rows) <= 16 and all(row["instruction"] == trusted for row in rows),
        "native model-bound instruction sentinel",
    )
    require(
        all(not row["decoySentinels"] for row in rows), "alias reference decoy escaped"
    )
    require(
        all(set(row["tools"]) in (explicit, explicit - {"MultiEdit"}) for row in rows),
        "model-bound tool set",
    )
    sent = [row["sent"] for row in rows if row["sent"]]
    returned = {key: value for row in rows for key, value in row["results"].items()}
    seen_calls = {key: value for row in rows for key, value in row["calls"].items()}
    if trusted:
        keys = [
            "skill",
            "reference",
            "write",
            "deny",
            "verify-draft",
            "read-draft",
            "edit",
            "verify-revised",
            "read-revised",
        ]
        require(
            [call["id"] for call in sent] == [f"owned-486-{key}" for key in keys]
            and set(returned) == {call["id"] for call in sent}
            and seen_calls
            == {
                call["id"]: {"name": call["name"], "input": call["input"]}
                for call in sent
            },
            "scripted requests and correlated native results",
        )
        started = [event.get("toolCallId") for event in of("tool_started")]
        ended = [event.get("toolCallId") for event in of("tool_ended")]
        require(
            started == ended == [call["id"] for call in sent],
            "sidecar tool activity correlation",
        )
        require(
            sum(
                event["kind"].startswith("Activity:")
                for turn in turns
                for event in turn.get("runtimeEvents", [])
            )
            >= 2 * len(keys),
            "public activity projection",
        )
        require(
            [row["turn"] for row in rows if row["sent"]] == [1] * 5 + [2] * 4
            and all(
                row["skillBody"] and row["literalReference"]
                for row in rows
                if "owned-486-skill" in row["results"]
            )
            and all(
                not row["skillBody"]
                for row in rows
                if "owned-486-skill" not in row["results"]
            ),
            "skill body must follow Skill invocation in the continuing context",
        )
        reference_call = seen_calls.get("owned-486-reference", {})
        require(
            reference_call
            == {"name": "Read", "input": {"file_path": receipt.get("scriptedReadPath")}}
            and any(row["canonicalSentinel"] for row in rows)
            and all(
                row["canonicalSentinel"] == ("owned-486-reference" in row["results"])
                for row in rows
            ),
            "canonical reference request or model-bound evidence",
        )
        for key, content in {
            "skill": f"Launching skill: {SKILL}",
            "reference": "OWNED_CANONICAL_REFERENCE_486",
            "deny": "host denied tool use",
            "verify-draft": "verified:draft",
            "read-draft": DRAFT.rstrip(),
            "verify-revised": "verified:revised",
            "read-revised": REVISED.rstrip(),
        }.items():
            result = returned.get(f"owned-486-{key}", {})
            require(
                result.get("error") == (key == "deny")
                and content in json.dumps(result.get("content")),
                f"unexpected native result for {key}",
            )
        for key in ("write", "edit"):
            require(
                returned.get(f"owned-486-{key}", {}).get("error") is False,
                f"native {key} did not succeed",
            )
        require(
            receipt.get("files")
            == {
                "draft.txt": REVISED,
                "verified-draft": "verified:draft\n",
                "verified-revised": "verified:revised\n",
                "verified-denied": None,
            }
            and receipt.get("gitStatus")
            == ["?? draft.txt", "?? verified-draft", "?? verified-revised"],
            "final checkout bytes and exact effect counts",
        )
    else:
        require(
            not sent
            and not returned
            and all(
                not row["skillBody"] and not row["canonicalSentinel"] for row in rows
            )
            and receipt.get("files")
            == dict.fromkeys(["draft.txt", *(f"verified-{phase}" for phase in MARKERS)])
            and receipt.get("gitStatus") == [],
            "restricted checkout changed or discovered project content",
        )
    if errors:
        raise ValueError("; ".join(errors))
