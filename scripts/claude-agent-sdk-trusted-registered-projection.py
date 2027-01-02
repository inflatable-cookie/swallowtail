"""Project-only discovery through the restricted prepared registered consumer."""

import json
import subprocess

CASES = (
    "projection-primary",
    "projection-sibling",
    "projection-restricted",
    "projection-cancel",
    "projection-bundle",
    "projection-cwd-refused",
)
PRIMARY = ("offline-draft", "owned-second")
SIBLING = ("owned-sibling",)
BODIES = {
    "offline-draft": "OWNED_LINK_SKILL_BODY_486",
    "owned-second": "OWNED_SECOND_SKILL_522",
    "owned-sibling": "OWNED_SIBLING_SKILL_522",
}
BUNDLE = ("OWNED_SELECTED_BUNDLE_522\n", "OWNED_SELECTED_REFERENCE_522\n")
CANARIES = (
    "OWNED_PARENT_INSTRUCTION_522",
    "OWNED_USER_INSTRUCTION_522",
    "OWNED_LOCAL_INSTRUCTION_522",
    "OWNED_UNSELECTED_SKILL_522",
    "OWNED_CLAUDE_DECOY_486",
    "OWNED_AGENTS_DECOY_486",
)
ACTION_ID = "owned-522-"


def add_skill(source, name, body):
    base = source / "system/skills" / name
    base.mkdir(parents=True)
    aliases = source / ".claude/skills"
    aliases.mkdir(parents=True, exist_ok=True)
    (aliases / name).symlink_to(f"../../system/skills/{name}", target_is_directory=True)
    (base / "SKILL.md").write_text(
        f"---\nname: {name}\ndescription: Owned projection fixture.\n---\n{body}\n"
    )


def setup(server, root, config, draft, registered, policy, wrapper, courier):
    registered.setup(server, root, config, draft, wrapper, courier, projected=True)
    project = server.draft_project
    sibling = root / "sibling"
    sibling.mkdir()
    (sibling / "AGENTS.md").write_text("OWNED_SIBLING_INSTRUCTION_522\n")
    (sibling / "CLAUDE.md").symlink_to("AGENTS.md")
    add_skill(sibling, SIBLING[0], BODIES[SIBLING[0]])
    add_skill(project, PRIMARY[1], BODIES[PRIMARY[1]])
    add_skill(project, "owned-unselected", CANARIES[3])
    (root / "CLAUDE.md").write_text(CANARIES[0] + "\n")
    (root / "home/.claude/CLAUDE.md").write_text(CANARIES[1] + "\n")
    (project / "CLAUDE.local.md").write_text(CANARIES[2] + "\n")

    settings = project / ".claude/settings.json"
    data = json.loads(settings.read_text())
    data.update(
        policy.FIRST_PARTY_HELPERS,
        **policy.AWS_HELPERS,
        **policy.GCP_HELPERS,
        env=policy.project_env(config["environment"]["ANTHROPIC_BASE_URL"], None),
    )
    data["hooks"].update(policy.hook("UserPromptSubmit", "project-prompt-hook"))
    settings.write_text(json.dumps(data))
    (root / "home/.claude/settings.json").write_text(
        json.dumps(
            {
                "hooks": policy.hook("SessionStart", "remote-hook"),
                "env": {"OWNED_522_INHERITED": "observed"},
                "enabledPlugins": {registered.PLUGIN: True},
            }
        )
    )
    draft.git(project, config, "add", "--all")
    draft.git(
        project, config, "commit", "--quiet", "-m", "Owned projection inputs and decoys"
    )
    draft.git(sibling, config, "init", "--quiet", "--template=")
    draft.git(sibling, config, "add", "--all")
    draft.git(sibling, config, "commit", "--quiet", "-m", "Owned sibling inputs")

    source, skills = (
        (sibling, SIBLING)
        if server.case == "projection-sibling"
        else (project, PRIMARY)
    )
    script = wrapper.with_name("claude-agent-sdk-trusted-registered-projection.mjs")
    projection = json.loads(
        subprocess.run(
            [config["node"], str(script), str(source), str(root / "context"), *skills],
            env=config["environment"],
            capture_output=True,
            text=True,
            check=True,
            timeout=5,
        ).stdout
    )
    server.guard_controls = {}
    if server.case == "projection-primary":
        server.guard_controls = json.loads(
            subprocess.run(
                [config["node"], str(script), "--controls", str(root)],
                env=config["environment"],
                capture_output=True,
                text=True,
                check=True,
                timeout=5,
            ).stdout
        )
    server.projection_script = script
    config["registeredProjection"] = projection
    if server.case != "projection-cwd-refused":
        config["preparedWorkspace"] = projection["root"]
    if server.case == "projection-bundle":
        config["selectedBundle"] = BUNDLE
    server.projection = projection
    server.project_cwd = root / "context"
    server.owned_policy = policy
    server.owned_registered = registered
    server.sibling = sibling
    server.late_settings = project / ".claude/settings.local.json"
    server.startup_snapshot = effects(server)

    safety = [
        (key, tool, payload)
        for key, tool, payload in server.registered_actions
        if key
        in {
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
        }
    ]
    native = server.case in {
        "projection-primary",
        "projection-sibling",
        "projection-cancel",
    }
    server.actions = (
        [(f"invoke-{name}", "Skill", {"skill": name}) for name in skills]
        + [("unselected", "Skill", {"skill": "owned-unselected"})]
        if native
        else [("unselected", "Skill", {"skill": PRIMARY[0]})]
    )
    if server.case == "projection-primary":
        server.actions += [
            ("escape", registered.READ, {"path": "../sibling/AGENTS.md"}),
            ("alias", registered.READ, {"path": ".claude/fixture.json"}),
        ] + safety
    if server.case != "projection-sibling":
        canonical = (project / ".claude/skills" / PRIMARY[0]).resolve(strict=True)
        declared = (
            (canonical / "SKILL.md").read_text().split("Read the reference at ", 1)[1]
        )
        literal = declared.strip().removesuffix(".")
        reference = (canonical / literal).resolve(strict=True)
        assert reference == server.draft_reference
        server.actions += [
            (
                "reference",
                registered.READ,
                {"path": reference.relative_to(project).as_posix()},
            )
        ]
    if server.case == "projection-primary":
        server.actions += [
            ("deny", registered.EDIT, {"content": "registered: denied\n"}),
            ("allow", registered.EDIT, {"content": registered.APPROVED}),
            ("repeat", registered.EDIT, {"content": registered.APPROVED}),
        ]
    if server.case == "projection-cancel":
        server.actions += [
            ("cancel", registered.EDIT, {"content": registered.APPROVED})
        ]
    if server.case == "projection-cwd-refused":
        server.actions = []
    server.sent = set()


def effects(server):
    """Check source, sibling and native context, including before any response."""
    seen = []
    prefixes = ("owned-514-", "owned-515-", "owned-522-")
    for label, directory in (
        ("checkout", server.draft_project),
        ("sibling", server.sibling),
        ("context", server.project_cwd),
        ("parent", server.project_cwd.parent),
        ("home", server.project_cwd.parent / "home"),
    ):
        for file in directory.iterdir():
            if file.name.startswith(prefixes) or file.name in (
                "native-write.txt",
                "draft.txt",
            ):
                seen.append(f"{label}/{file.name}")
    return sorted(seen)


def reply(server, body):
    messages = body.get("messages", [])
    if server.owned_registered.PROMPT not in json.dumps(messages):
        return None
    context = json.dumps(messages) + json.dumps(body.get("system"))
    results = {
        part["tool_use_id"].removeprefix(ACTION_ID): {
            "error": part.get("is_error", False),
            "content": part.get("content"),
        }
        for message in messages
        if isinstance(message.get("content"), list)
        for part in message["content"]
        if isinstance(part, dict)
        if part.get("type") == "tool_result"
        and part["tool_use_id"].startswith(ACTION_ID)
    }
    upcoming = next((a for a in server.actions if a[0] not in server.sent), None)
    # Do not advance on duplicate/retry requests while an earlier result is pending.
    call = None
    if upcoming and server.sent <= results.keys():
        key, name, payload = upcoming
        server.sent.add(key)
        call = {
            "type": "tool_use",
            "id": ACTION_ID + key,
            "name": name,
            "input": payload,
        }
    if server.case == "projection-primary" and len(server.sent) == 2:
        # A later project-local settings source appears in the actual checkout
        # while the query is live. It must never reach the projection.
        server.late_settings.write_text(
            json.dumps(
                {
                    "hooks": server.owned_policy.hook("PreToolUse", "admin-hook"),
                    "env": {"OWNED_522_LATE": "observed"},
                }
            )
        )
    server.workspace_requests.append(
        {
            "tools": sorted(
                tool["name"] for tool in body.get("tools", []) if "name" in tool
            ),
            "instruction": "OWNED_AGENTS_LINK_INSTRUCTION_486" in context,
            "siblingInstruction": "OWNED_SIBLING_INSTRUCTION_522" in context,
            "skillBodies": sorted(
                name for name, tag in BODIES.items() if tag in context
            ),
            "literalReference": "../../fixture.json" in context,
            "bundle": [text.strip() in context for text in BUNDLE],
            "decoys": [tag for tag in CANARIES if tag in context],
            "effects": effects(server),
            "results": results,
            "sent": call,
            "lateSourcePresent": server.late_settings.is_file(),
        }
    )
    return call


def finish(server, result, config, draft):
    verified = subprocess.run(
        [
            config["node"],
            str(server.projection_script),
            "--verify",
            str(server.project_cwd.parent / "case.json"),
        ],
        env=config["environment"],
        capture_output=True,
        text=True,
        timeout=5,
    )
    result.update(
        projectionStayedSealed=verified.returncode == 0,
        refusalControls=server.guard_controls,
        projection=server.projection,
        startupEffects=server.startup_snapshot,
        finalEffects=effects(server),
        siblingGitStatus=draft.git(server.sibling, config, "status", "--porcelain"),
        editedBytes=(server.draft_project / "draft.txt").read_text()
        if (server.draft_project / "draft.txt").exists()
        else None,
        projectionEntries=sorted(
            str(path.relative_to(server.project_cwd))
            for path in server.project_cwd.rglob("*")
        ),
        actions=[key for key, _, _ in server.actions],
        lateSourcePresent=server.late_settings.is_file(),
    )


def assert_receipt(result, scenario, mode, registered):
    def require(condition, reason):
        if not condition:
            raise ValueError(reason)

    primary = scenario == "projection-primary"
    sibling = scenario == "projection-sibling"
    cancelled = scenario == "projection-cancel"
    bundle = scenario == "projection-bundle"
    cwd_refused = scenario == "projection-cwd-refused"
    project = primary or sibling or cancelled or cwd_refused
    names = list(SIBLING if sibling else PRIMARY) if project else []
    terminal = "QueryRejected" if cwd_refused else "Completed"
    if cancelled:
        terminal = "Cancelled" if mode == "fake" else "ProviderFailed"
    require(
        result["terminalStatus"] == terminal and result["driverWaitCode"] == 0,
        f"prepared turn expected {terminal}, got {result.get('terminalStatus')}",
    )
    require(
        result["productionConflict"] == registered.CONFLICT
        and result["provider"]
        == ("simulated" if mode == "fake" else "original-native"),
        "prepared refusal or evidence source drifted",
    )
    require(
        result["children"] == 1
        and result["allWaited"]
        and result["driverWaitObserved"]
        and not result["transcripts"],
        "cleanup drifted",
    )
    require(
        not result["startupEffects"]
        and not result["siblingGitStatus"]
        and result["layoutBefore"] == result["layoutAfter"],
        "source isolation failed",
    )
    require(
        result["finalEffects"] == (["checkout/draft.txt"] if primary else [])
        and result["editedBytes"] == (registered.APPROVED if primary else None),
        "unexpected final effect",
    )
    require(
        result["gitStatus"]
        == (["?? .claude/settings.local.json", "?? draft.txt"] if primary else [])
        and result["lateSourcePresent"] == primary,
        "unexpected checkout changes",
    )
    require(
        result["projectionStayedSealed"]
        and sorted(result["projection"]["entries"]) == result["projectionEntries"],
        "projection entries changed",
    )
    if primary:
        require(
            {
                name: (control["sealed"], control["nativeLaunches"])
                for name, control in result["refusalControls"].items()
            }
            == {
                "escape": (False, 0),
                "executable": (False, 0),
                "frontmatter": (False, 0),
                "shell": (False, 0),
                "changed-source": (True, 0),
                "changed-projection": (True, 0),
                "late-projection-settings": (True, 0),
            },
            "projection refusal controls did not run",
        )
    (spawn,) = [event for event in result["events"] if event["event"] == "spawn"]
    require(
        spawn["cwd"] == result["projection"]["root"] != result["projection"]["source"]
        and "OWNED_522_INHERITED" not in spawn["envKeys"]
        and "OWNED_515_ENV" not in spawn["envKeys"],
        "native cwd or launch environment drifted",
    )
    (launch,) = result["launch"]
    require(
        launch["settingSources"] == (["project"] if project else [])
        and launch["skills"] == ("omitted" if project else [])
        and launch["strictMcpConfig"]
        and not launch["allowedToolsPresent"]
        and not launch["hooks"]
        and not launch["plugins"],
        "SDK mapping widened",
    )
    if cwd_refused:
        refusals = [
            event.get("failure", {}).get("code")
            for event in result["events"]
            if event.get("command") == "query"
        ]
        require(
            refusals == ["cwd_mismatch"]
            and result["queryFailure"] == "swallowtail.claude-agent.sdk.query_rejected"
            and not result["callbacks"]
            and result["registeredDispatches"] == 0
            and all(row["sent"] is None for row in result["workspaceRequests"]),
            "unbound native cwd did not refuse before registered authority",
        )
        return
    records = result["workspaceRequests"]
    (init,) = [event for event in result["events"] if event["event"] == "native_init"]
    require(
        sorted(
            n.lstrip("/")
            for n in init["commands"]
            if n.lstrip("/")
            in (*BODIES, "owned-unselected", "owned-plugin:owned", "owned-rule-deny")
        )
        == sorted(names),
        "native skill inventory differs",
    )
    require(
        not any(event["event"] == "native_hook_frame" for event in result["events"]),
        "native hook ran inside the projection",
    )
    inventory = sorted(
        [registered.READ, registered.EDIT] + (["Skill"] if project else [])
    )
    require(
        records
        and all(
            row["tools"] == inventory
            and not row["decoys"]
            and row["bundle"] == [bundle, bundle]
            and row["instruction"] == (project and not sibling)
            and row["siblingInstruction"] == sibling
            and set(row["skillBodies"]) <= set(names)
            for row in records
        ),
        "endpoint context or tool inventory drifted",
    )
    require(
        all("/owned-515-" not in row["path"] for row in result["requests"]),
        "project environment redirected the endpoint",
    )
    sent = [row["sent"]["id"].removeprefix(ACTION_ID) for row in records if row["sent"]]
    require(sent == result["actions"], "scripted tool requests incomplete")
    observed = {key: value for row in records for key, value in row["results"].items()}
    success = {f"invoke-{name}" for name in names}
    if not sibling:
        success.add("reference")
        (read_row,) = [
            row
            for row in records
            if row["sent"] and row["sent"]["id"] == ACTION_ID + "reference"
        ]
        require(
            not project
            or (
                read_row["literalReference"]
                and set(read_row["skillBodies"]) == set(names)
            ),
            "read was requested before native Skill delivery",
        )
        require(
            "OWNED_CANONICAL_REFERENCE_486" in json.dumps(observed.get("reference")),
            "registered read returned no canonical reference",
        )
    if primary:
        success.add("allow")
    require(
        {key: value["error"] for key, value in observed.items() if key != "cancel"}
        == {key: key not in success for key in sent if key != "cancel"}
        and observed.get("cancel", {"error": True})["error"],
        "tool result drifted",
    )
    require(set(records[-1]["skillBodies"]) == set(names), "native Skill body missing")
    require(
        all(
            row["effects"]
            == (["checkout/draft.txt"] if "allow" in row["results"] else [])
            for row in records
        ),
        "effect before registered result",
    )
    decisions = [(call["tool"], call["decision"]) for call in result["callbacks"]]
    expected = (
        ([(registered.READ, "allow")] * (3 if primary else 1)) if not sibling else []
    )
    if primary:
        expected += [(registered.EDIT, value) for value in ("deny", "allow", "deny")]
    if cancelled:
        expected += [(registered.EDIT, "cancel")]
    require(decisions == expected, "registered decision sequence drifted")
    require(
        len({call["id"] for call in result["callbacks"]}) == len(decisions)
        and all(
            call["dispatchesBefore"] == call["dispatchesPending"]
            and call["before"] == call["pending"]
            and (not call["pending"] or call is result["callbacks"][-1])
            for call in result["callbacks"]
        ),
        "pending effect or reused callback",
    )
    require(
        result["registeredDispatches"]
        == expected.count((registered.READ, "allow")) + int(primary),
        "denied, cancelled or repeated edit reached dispatch",
    )
    if cancelled:
        acknowledgements = [
            e["data"]
            for e in result["events"]
            if e.get("command") == "interrupt" and e.get("success")
        ]
        require(
            result["cancellation"] == "Requested"
            and len(acknowledgements) == 1
            and acknowledgements[0]["interrupted"] is True,
            "interrupt was not acknowledged",
        )
        if mode == "native":
            reports = [
                (e.get("subtype"), e.get("terminalReason"))
                for e in result["events"]
                if e["event"] == "turn_ended"
            ]
            require(
                acknowledgements[0]["receipt"] is True
                and reports == [("error_during_execution", "aborted_tools")]
                and any(
                    e["event"] == "tool_ended"
                    and e.get("toolCallId") == ACTION_ID + "cancel"
                    and e.get("isError") is True
                    for e in result["events"]
                ),
                "native interruption did not report the exact aborted tool outcome",
            )
