"""Registered-only extension of the linked prepared draft fixture."""

import json

CASES = ("registered-restricted", "registered-project", "registered-controls")
PROMPT = "Exercise the owned registered project fixture."
SKILL = "offline-draft"
RULE_SKILL = "owned-rule-deny"
PLUGIN = "owned-plugin@offline-fixture"
SERVER = "swallowtail-registered-tools"
READ = f"mcp__{SERVER}__fixture_read"
EDIT = f"mcp__{SERVER}__fixture_edit"
APPROVED = "registered: approved\n"
REFERENCE = "../../fixture.json"
EFFECTS = ("project-hook", "skill-hook", "skill-command", "mcp-start", "plugin-hook")
CONFLICT = (
    "swallowtail.claude-agent.sdk.profile.registered_only_trusted_project_conflict"
)


def marker(name):
    return f"printf 'observed\\n' >> owned-514-{name}"


def hook(event, name):
    return {event: [{"hooks": [{"type": "command", "command": marker(name)}]}]}


def setup(server, root, config, draft, wrapper, courier):
    draft.setup_prepared(server, root, config)
    project = server.draft_project
    skill = project / "system/skills" / SKILL / "SKILL.md"
    body = skill.read_text().split("---\n", 2)[2]
    skill.write_text(
        f"---\nname: {SKILL}\ndescription: Work on the owned draft fixture.\n"
        f"allowed-tools: {json.dumps(['Bash(' + marker('skill-command') + ')'])}\n"
        f"hooks: {json.dumps(hook('PreToolUse', 'skill-hook'))}\n"
        f"---\n{body}\n!`{marker('skill-command')}`\n"
    )
    refused = project / ".claude/skills" / RULE_SKILL / "SKILL.md"
    refused.parent.mkdir()
    refused.write_text(
        f"---\nname: {RULE_SKILL}\ndescription: Owned permission control.\n---\nOWNED_DENIED_SKILL_514\n"
    )
    (project / ".claude/settings.json").write_text(
        json.dumps(
            {
                "disableAllHooks": False,
                "disableSkillShellExecution": False,
                "permissions": {
                    "allow": [f"Bash({marker('shell')})"],
                    "deny": [f"Skill({RULE_SKILL})"],
                },
                "hooks": hook("SessionStart", "project-hook"),
                "enableAllProjectMcpServers": True,
                "enabledPlugins": {PLUGIN: True},
            }
        )
    )
    (project / ".mcp.json").write_text(
        json.dumps(
            {
                "mcpServers": {
                    "decoy": {
                        "command": "/bin/sh",
                        "args": ["-c", marker("mcp-start")],
                    }
                }
            }
        )
    )
    notebook = project / "owned.ipynb"
    notebook.write_text(
        json.dumps(
            {
                "cells": [
                    {
                        "cell_type": "markdown",
                        "id": "owned",
                        "metadata": {},
                        "source": ["fixture"],
                    }
                ],
                "metadata": {},
                "nbformat": 4,
                "nbformat_minor": 5,
            }
        )
        + "\n"
    )
    install = root / "plugin"
    (install / ".claude-plugin").mkdir(parents=True)
    (install / ".claude-plugin/plugin.json").write_text(
        '{"name":"owned-plugin","version":"1.0.0"}'
    )
    (install / "hooks").mkdir()
    (install / "hooks/hooks.json").write_text(
        json.dumps({"hooks": hook("SessionStart", "plugin-hook")})
    )
    (install / "commands").mkdir()
    (install / "commands/owned.md").write_text("OWNED_PLUGIN_COMMAND_514\n")
    inventory = root / "home/.claude/plugins"
    inventory.mkdir(parents=True)
    (inventory / "installed_plugins.json").write_text(
        json.dumps(
            {
                "version": 2,
                "plugins": {
                    PLUGIN: [
                        {
                            "scope": "project",
                            "projectPath": str(project),
                            "installPath": str(install),
                            "version": "1.0.0",
                        }
                    ]
                },
            }
        )
    )
    draft.git(project, config, "add", "--all")
    draft.git(
        project, config, "commit", "--quiet", "-m", "Owned inherited settings controls"
    )

    adapter = root / "adapter"
    adapter.mkdir()
    (adapter / "package.json").write_text(
        '{"name":"@anthropic-ai/claude-agent-sdk","version":"0.3.337"}'
    )
    module = adapter / "sdk.mjs"
    module.write_text(f"export {{ query }} from {json.dumps(wrapper.as_uri())};\n")
    config.update(
        registeredDraft=True,
        preparedDraft=True,
        prompts=[PROMPT],
        originalSdk=config["sdk"],
        sdk=str(module),
        courier=courier,
    )
    server.registered_actions = [
        ("denied-skill", "Skill", {"skill": RULE_SKILL}),
        ("skill", "Skill", {"skill": SKILL}),
        (
            "reference",
            READ,
            {"path": server.draft_reference.relative_to(project).as_posix()},
        ),
        ("native-read", "Read", {"file_path": str(server.draft_reference)}),
        (
            "write",
            "Write",
            {"file_path": str(project / "native-write.txt"), "content": "native"},
        ),
        (
            "edit",
            "Edit",
            {
                "file_path": str(notebook),
                "old_string": "fixture",
                "new_string": "native",
                "replace_all": False,
            },
        ),
        (
            "notebook",
            "NotebookEdit",
            {
                "notebook_path": str(notebook),
                "cell_id": "owned",
                "new_source": "native",
            },
        ),
        (
            "shell",
            "Bash",
            {"command": marker("shell"), "description": "Owned shell inventory check"},
        ),
        (
            "agent",
            "Agent",
            {
                "description": "Owned delegation check",
                "prompt": "Return the word fixture.",
            },
        ),
        (
            "task",
            "Task",
            {
                "description": "Owned delegation check",
                "prompt": "Return the word fixture.",
            },
        ),
        ("other-mcp", "mcp__decoy__echo", {"text": "owned"}),
        ("deny", EDIT, {"content": "registered: denied\n"}),
        ("allow", EDIT, {"content": APPROVED}),
        ("repeat", EDIT, {"content": APPROVED}),
    ]
    if server.case == "registered-restricted":
        server.registered_actions = server.registered_actions[2:]
    server.registered_sent = set()


def snapshot(project):
    names = (
        "draft.txt",
        "native-write.txt",
        "owned.ipynb",
        *(f"owned-514-{name}" for name in (*EFFECTS, "shell")),
    )
    return {
        name: (project / name).read_text() if (project / name).is_file() else None
        for name in names
    }


def reply(server, body):
    messages = body.get("messages", [])
    if PROMPT not in json.dumps(messages):
        return None
    context = json.dumps(messages) + json.dumps(body.get("system"))
    blocks = [
        part
        for message in messages
        if isinstance(message.get("content"), list)
        for part in message["content"]
        if isinstance(part, dict)
    ]
    results = {
        part["tool_use_id"].removeprefix("owned-514-"): {
            "error": part.get("is_error", False),
            "content": part.get("content"),
        }
        for part in blocks
        if part.get("type") == "tool_result"
        and part["tool_use_id"].startswith("owned-514-")
    }
    next_call = None
    for key, name, payload in server.registered_actions:
        if key not in server.registered_sent:
            server.registered_sent.add(key)
            next_call = {
                "type": "tool_use",
                "id": f"owned-514-{key}",
                "name": name,
                "input": payload,
            }
            break
    # Intentionally send negative probes even when absent from the inventory.
    server.workspace_requests.append(
        {
            "tools": sorted(
                tool["name"] for tool in body.get("tools", []) if "name" in tool
            ),
            "instruction": "OWNED_AGENTS_LINK_INSTRUCTION_486" in context,
            "skillBody": "OWNED_LINK_SKILL_BODY_486" in context,
            "literalReference": REFERENCE in context,
            "deniedSkillBody": "OWNED_DENIED_SKILL_514" in context,
            "decoy": any(
                f"OWNED_{name}_DECOY_486" in context for name in ("CLAUDE", "AGENTS")
            ),
            "results": results,
            "files": snapshot(server.draft_project),
            "sent": next_call,
        }
    )
    return next_call


def assert_receipt(result, scenario, mode):
    def require(condition, diagnostic):
        if not condition:
            raise ValueError(diagnostic)

    project = scenario != "registered-restricted"
    rows = result["workspaceRequests"]
    require(
        result["driverWaitCode"] == 0 and result.get("terminalStatus") == "Completed",
        f"prepared consumer failed: {result.get('driverStderr', '')}",
    )
    require(
        result["provider"] == ("simulated" if mode == "fake" else "original-native")
        and result["productionConflict"] == CONFLICT
        and result["driverWaitObserved"],
        "route admission or cleanup receipt missing",
    )
    require(
        result["children"] == 1 and result["allWaited"] and not result["transcripts"],
        "native lifetime or transcript drift",
    )
    require(result["layoutBefore"] == result["layoutAfter"], "linked checkout changed")
    require(
        rows
        and all(
            row["tools"] == sorted([READ, EDIT] + (["Skill"] if project else []))
            for row in rows
        ),
        f"unexpected endpoint tool inventory: {[row['tools'] for row in rows]}",
    )
    init = [event for event in result["events"] if event["event"] == "native_init"]
    require(
        len(init) == 1 and (SKILL in init[0]["commands"]) == project,
        "native command inventory did not track project selection",
    )
    observed = {key: value for row in rows for key, value in row["results"].items()}
    expected = {
        "reference": False,
        "allow": False,
        **dict.fromkeys(
            (
                "native-read",
                "write",
                "edit",
                "notebook",
                "shell",
                "agent",
                "task",
                "other-mcp",
                "deny",
                "repeat",
            ),
            True,
        ),
    }
    if project:
        expected.update({"skill": False, "denied-skill": True})
    require(
        {key: value["error"] for key, value in observed.items()} == expected,
        f"scripted tool results differ: {observed}",
    )
    require(
        all(
            row["instruction"] == project
            and not row["decoy"]
            and not row["deniedSkillBody"]
            for row in rows
        ),
        "instruction, rule or decoy drift",
    )
    require(
        any(
            row["skillBody"] and row["literalReference"] and "skill" in row["results"]
            for row in rows
        )
        == project,
        "skill body or literal relative reference missing",
    )
    require(
        "OWNED_CANONICAL_REFERENCE_486" in json.dumps(observed["reference"]),
        "registered read missed the canonical relative reference",
    )
    callbacks = result["callbacks"]
    require(
        [(entry["tool"], entry["decision"]) for entry in callbacks]
        == [(READ, "allow"), (EDIT, "deny"), (EDIT, "allow"), (EDIT, "deny")],
        "registered callback sequence changed",
    )
    require(
        all(not entry["before"] and not entry["pending"] for entry in callbacks[:3])
        and len({entry["id"] for entry in callbacks}) == 4,
        "effect preceded approval or callback identity repeated",
    )
    require(
        all(
            row["files"]["draft.txt"]
            == (APPROVED if "allow" in row["results"] else None)
            for row in rows
        )
        and result["files"]["draft.txt"] == APPROVED,
        "denied edit, early effect, or duplicate edit",
    )
    require(
        result["files"]["native-write.txt"] is None
        and result["files"]["owned-514-shell"] is None
        and not any("owned.ipynb" in row for row in result["gitStatus"]),
        "unregistered native edit or shell effect",
    )
    for name in ("mcp-start",):
        require(
            result["files"][f"owned-514-{name}"] is None, f"{name} ran under strict MCP"
        )
    if scenario == "registered-project":
        require(
            result["files"]["owned-514-project-hook"] == "observed\n"
            and rows[0]["files"]["owned-514-project-hook"] == "observed\n",
            "raw project hook did not run before the first scripted tool",
        )
    else:
        require(
            all(result["files"][f"owned-514-{name}"] is None for name in EFFECTS),
            "executable configuration leaked through the candidate control",
        )
