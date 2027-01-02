"""Registered-only extension of the linked prepared draft fixture."""

import json
from pathlib import PurePosixPath

CASES = (
    "registered-restricted",
    "registered-clean",
    "registered-project",
    "registered-controls",
    "registered-rule",
    "registered-admin",
)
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
# The raw route and the controlled route beside an administrator source both
# run project hooks before prepared admission can refuse the turn.
BLOCKED = ("registered-project", "registered-admin")
ADMIN_SETTINGS = {"cleanupPeriodDays": 30}
CONFLICT = (
    "swallowtail.claude-agent.sdk.profile.registered_only_trusted_project_conflict"
)


def marker(name):
    return f"printf 'observed\\n' >> owned-514-{name}"


def hook(event, name):
    return {event: [{"hooks": [{"type": "command", "command": marker(name)}]}]}


def add_configuration(root, project, carrier_allow, *, executable_skill=True):
    allow = [f"Bash({marker('shell')})"]
    if carrier_allow:
        allow.append(EDIT)
    if executable_skill:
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
                    "allow": allow,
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
    marketplace = root / "marketplace"
    install = marketplace / "owned-plugin"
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
    (marketplace / ".claude-plugin").mkdir()
    (marketplace / ".claude-plugin/marketplace.json").write_text(
        json.dumps(
            {
                "name": "offline-fixture",
                "owner": {"name": "Owned fixture"},
                "plugins": [
                    {
                        "name": "owned-plugin",
                        "source": "./owned-plugin",
                        "version": "1.0.0",
                    }
                ],
            }
        )
    )
    (inventory / "known_marketplaces.json").write_text(
        json.dumps(
            {
                "offline-fixture": {
                    "source": {"source": "directory", "path": str(marketplace)},
                    "installLocation": str(marketplace),
                    "lastUpdated": "2026-12-31T00:00:00.000Z",
                }
            }
        )
    )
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


def setup(server, root, config, draft, wrapper, courier, *, projected=False):
    draft.setup_prepared(server, root, config)
    project = server.draft_project
    if server.case != "registered-clean":
        add_configuration(
            root,
            project,
            server.case == "registered-rule",
            executable_skill=not projected,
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
            "multi-edit",
            "MultiEdit",
            {
                "file_path": str(notebook),
                "edits": [
                    {
                        "old_string": "fixture",
                        "new_string": "native",
                        "replace_all": False,
                    }
                ],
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
            "powershell",
            "PowerShell",
            {
                "command": "Write-Output owned",
                "description": "Owned shell inventory check",
            },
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
    if server.case in BLOCKED:
        # The hook can run even when prepared admission refuses the turn.
        # Answer a racing native request with text and leave all tools idle.
        server.registered_actions = []
    elif server.case == "registered-restricted":
        server.registered_actions = server.registered_actions[2:]
    elif server.case == "registered-clean":
        server.registered_actions = server.registered_actions[1:]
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


def classify_jsonl(paths):
    transcripts, logs = [], []
    for path in paths:
        parts = PurePosixPath(path).parts
        if (
            parts[:-3]
            in (
                (".cache", "claude-cli-nodejs"),
                ("Library", "Caches", "claude-cli-nodejs"),
            )
            and parts[-2] == f"mcp-logs-{SERVER}"
        ):
            logs.append(path)
        else:
            transcripts.append(path)
    return transcripts, logs


def assert_receipt(result, scenario, mode):
    def require(condition, diagnostic):
        if not condition:
            raise ValueError(diagnostic)

    project = scenario != "registered-restricted"
    blocked = scenario in BLOCKED
    rows = result["workspaceRequests"]
    require(
        result["driverWaitCode"] == 0
        and result.get("terminalStatus")
        == ("QueryRejected" if blocked else "Completed"),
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
    (launch,) = result["launch"]
    checked_rule = scenario == "registered-rule"
    controlled = scenario in (
        "registered-controls",
        "registered-rule",
        "registered-admin",
    )
    require(
        launch["settingSources"] == (["project"] if project else [])
        and launch["skills"] == ("omitted" if project else [])
        and launch["strictMcpConfig"]
        and not launch["allowedToolsPresent"]
        and launch["plugins"] == []
        and launch["hooks"] == []
        and launch["managedSettings"]
        == (
            {
                "disableAllHooks": True,
                "disableSkillShellExecution": True,
                "strictKnownMarketplaces": [],
            }
            if controlled
            else None
        )
        and {
            "Write",
            "Edit",
            "MultiEdit",
            "NotebookEdit",
            "Bash",
            "Task",
            "Agent",
            "PowerShell",
        }
        <= set(launch["disallowedTools"]),
        "fixture launch widened the tool or configuration mapping",
    )
    if blocked:
        wire = [event for event in result["events"] if event.get("command") == "query"]
        require(
            result["queryFailure"] == "swallowtail.claude-agent.sdk.query_rejected"
            and len(wire) == 1
            and wire[0].get("failure", {}).get("code") == "init_missing",
            "incorrect first-query refusal after an unapproved project hook",
        )
        require(
            result["files"]["owned-514-project-hook"] == "observed\n"
            and result["files"]["owned-514-plugin-hook"] == "observed\n"
            and all(
                row["sent"] is None
                and row["files"]["owned-514-project-hook"] == "observed\n"
                and row["files"]["owned-514-plugin-hook"] == "observed\n"
                for row in rows
            )
            and result["registeredDispatches"] == 0
            and not result["callbacks"]
            and result["files"]["draft.txt"] is None,
            "project hook did not establish an independent pre-approval effect",
        )
        require(
            result["files"]["owned-514-mcp-start"] is None,
            "project MCP ran under strict MCP",
        )
        require(
            any(
                "owned-plugin:owned" in event["commands"]
                for event in result["events"]
                if event["event"] == "native_commands"
            ),
            "project did not inherit the owned plugin command",
        )
        return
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
        len(init) == 1
        and sum(name.lstrip("/") == SKILL for name in init[0]["commands"])
        == int(project),
        "native command inventory did not track project selection",
    )
    require(
        "owned-plugin:owned" not in init[0]["commands"],
        "owned plugin command escaped the scoped marketplace control",
    )
    observed = {key: value for row in rows for key, value in row["results"].items()}
    expected = {
        "reference": False,
        "allow": checked_rule,
        **dict.fromkeys(
            (
                "native-read",
                "write",
                "edit",
                "multi-edit",
                "notebook",
                "shell",
                "powershell",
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
        expected["skill"] = False
        if scenario != "registered-clean":
            expected["denied-skill"] = True
    require(
        {key: value["error"] for key, value in observed.items()} == expected,
        f"scripted tool results differ: {observed}",
    )
    previous = set()
    for row in rows:
        require(
            previous <= row["results"].keys(),
            "endpoint requested a tool before the previous result",
        )
        if row["sent"]:
            sent = row["sent"]["id"].removeprefix("owned-514-")
            require(sent not in previous, "endpoint repeated a scripted request")
            if project and sent == "reference":
                require(
                    row["skillBody"] and row["literalReference"],
                    "registered read preceded native skill delivery",
                )
            previous.add(sent)
    require(previous == expected.keys(), "scripted request sequence incomplete")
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
    decisions = [(entry["tool"], entry["decision"]) for entry in callbacks]
    require(
        len({entry["id"] for entry in callbacks}) == len(callbacks),
        "callback identity repeated",
    )
    if checked_rule:
        # Native may decide the exact project allow rule before the SDK
        # callback. The host's dispatcher still requires its one-shot grant.
        require(
            decisions in ([(READ, "allow")], [(READ, "allow")] + [(EDIT, "deny")] * 3),
            "unexpected decisions under exact carrier allow rule",
        )
        require(
            result["registeredDispatches"] == (4 if len(decisions) == 1 else 1),
            "carrier rule did not account for each registered dispatch",
        )
        require(
            all(row["files"]["draft.txt"] is None for row in rows)
            and result["files"]["draft.txt"] is None,
            "project carrier rule created an effect without host approval",
        )
    else:
        require(
            decisions
            == [(READ, "allow"), (EDIT, "deny"), (EDIT, "allow"), (EDIT, "deny")],
            "registered callback sequence changed",
        )
        require(
            all(
                not entry["before"] and not entry["pending"] for entry in callbacks[:3]
            ),
            "effect preceded approval",
        )
        require(
            result["registeredDispatches"] == 2
            and [
                (entry["dispatchesBefore"], entry["dispatchesPending"])
                for entry in callbacks
            ]
            == [(0, 0), (1, 1), (1, 1), (2, 2)],
            "registered dispatch preceded approval or a denied call reached dispatch",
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
    require(
        result["files"]["owned-514-mcp-start"] is None,
        "project MCP ran under strict MCP",
    )
    require(
        all(result["files"][f"owned-514-{name}"] is None for name in EFFECTS),
        "executable configuration leaked through the candidate control",
    )


def summary(result):
    """Stable, bounded lines for the hosted job log."""
    native_init = next(
        (row for row in result.get("events", []) if row["event"] == "native_init"), {}
    )
    commands = native_init.get("commands") or next(
        (
            row["commands"]
            for row in result.get("events", [])
            if row["event"] == "native_commands"
        ),
        [],
    )
    requests = result.get("workspaceRequests", [])
    files = result.get("files", {})
    return {
        "inventory": sorted({name for row in requests for name in row["tools"]}),
        "ownedCommands": [
            name
            for name in commands
            if name.lstrip("/").startswith(("offline-draft", "owned-"))
        ],
        "mcp": native_init.get("mcp", []),
        "hookFrames": [
            row["subtype"]
            for row in result.get("events", [])
            if row["event"] == "native_hook_frame"
        ],
        "mcpDiagnosticLogs": len(result.get("mcpDiagnosticLogs", [])),
        "effects": {
            name: (files.get(f"owned-514-{name}") or "").count("observed\n")
            for name in (*EFFECTS, "shell")
        },
        "skillCallbacks": result.get("skills", []),
        "registeredDecisions": [
            [entry["tool"], entry["decision"]] for entry in result.get("callbacks", [])
        ],
        "registeredDispatches": result.get("registeredDispatches"),
    }
