"""Owned fake/self-test for the narrow trusted-original runner; no vendor runs."""

import copy
import importlib.util
import io
import json
import os
import shutil
import subprocess
import tarfile
import tempfile
import threading
import unittest
import urllib.request
from pathlib import Path
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location(
    "trusted", ROOT / "scripts/claude-agent-sdk-trusted-native.py"
)
T = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(T)


class TrustedTests(unittest.TestCase):
    def test_large_verified_wrapper_imports_under_case_limits(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            original = root / "provisioned sdk.mjs"
            original.write_bytes(
                b" " * 1048576 + b"export const location = import.meta.url;\n"
            )
            loader = (
                ROOT / "scripts/claude-agent-sdk-trusted-workspace-wrapper.mjs"
            ).as_uri()
            result = subprocess.run(
                [
                    "node",
                    "--input-type=module",
                    "-e",
                    f"import {{ importVerifiedWrapper }} from {json.dumps(loader)}; "
                    "const wrapper = await importVerifiedWrapper(...process.argv.slice(1)); "
                    "console.log(wrapper.location);",
                    str(original),
                    T.digest(original.read_bytes()),
                ],
                cwd=root,
                preexec_fn=T.case_limits,
                capture_output=True,
                text=True,
                timeout=5,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout.strip(), original.as_uri())
            self.assertEqual(list(root.iterdir()), [original])

    def test_workspace_fakes_and_original_refusal(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            for scenario in T.WORKSPACE_CASES:
                result = T.case(
                    root,
                    root / "absent-sdk.mjs",
                    root / "absent-native",
                    Path(shutil.which("node")),
                    scenario,
                    workspace_mode="fake",
                )
                T.assert_workspace(result, scenario, "fake")
            result = subprocess.run(
                [
                    "node",
                    str(ROOT / "scripts/claude-agent-sdk-trusted-workspace-proof.mjs"),
                    str(root / "original"),
                    "allow",
                    str(root / "absent-sdk.mjs"),
                ],
                env={"PATH": os.environ["PATH"]},
                capture_output=True,
                text=True,
                timeout=5,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("requires the disposable GitHub workflow", result.stderr)
            self.assertFalse((root / "original").exists())

    def test_workspace_peer_observes_reference_and_denial_guard(self):
        peer = SimpleNamespace(
            case="deny",
            workspace_requests=[],
            workspace_reference=Path("/fixture/reference.md"),
        )
        body = {
            "system": "OFFLINE_PROJECT_INSTRUCTION_430\nOFFLINE_PARENT_DECOY",
            "tools": [{"name": name} for name in ("Skill", "Read", "Bash")],
            "messages": [{"content": "Exercise the owned offline marker fixture."}],
        }
        for tool, content in (
            (
                "Skill",
                "[the marker reference](references/marker.md) before requesting Bash",
            ),
            ("Read", "OFFLINE_RELATIVE_REFERENCE_430"),
            ("Bash", "owned denial"),
        ):
            request = T.workspace_reply(peer, body)
            self.assertEqual(request["name"], tool)
            body["messages"].append(
                {
                    "content": [
                        {
                            "type": "tool_result",
                            "tool_use_id": request["id"],
                            "content": content,
                            "is_error": tool == "Bash",
                        }
                    ],
                }
            )
        self.assertIsNone(T.workspace_reply(peer, body))
        result = {
            "returncode": 0,
            "scenario": "deny",
            "wrapper": "official-0.3.317",
            "workspaceRequests": peer.workspace_requests,
            "native": {
                "peerExit": {"code": 0, "signal": None},
                "effect": False,
                "skillListed": True,
                "callbacks": [
                    {
                        "tool": "Bash",
                        "input": {"command": T.WORKSPACE_COMMAND},
                        "decision": "deny",
                        "effectAtRequest": False,
                        "effectWhilePending": False,
                    }
                ],
            },
        }
        approved = copy.deepcopy(result)
        approved["scenario"] = "allow"
        approved["native"]["effect"] = True
        approved["native"]["callbacks"][0]["decision"] = "allow"
        approved["workspaceRequests"][-1]["bashResultError"] = False

        for outcome in (result, approved):
            scenario = outcome["scenario"]
            with self.subTest(scenario=scenario):
                T.assert_workspace(outcome, scenario, "native")
                self.assertEqual(
                    outcome["native"]["targetDifferences"], ["ambientInstructions"]
                )

                for ambient in ([], ["PARENT", "USER"], ["LOCAL", "PARENT"]):
                    changed_ambient = copy.deepcopy(outcome)
                    for request in changed_ambient["workspaceRequests"]:
                        request["ambient"] = ambient
                    with self.assertRaisesRegex(ValueError, "ambientInstructions"):
                        T.assert_workspace(changed_ambient, scenario, "native")

                interrupted = copy.deepcopy(outcome)
                interrupted["native"]["peerExit"]["code"] = 1
                with self.assertRaisesRegex(ValueError, "did not exit cleanly"):
                    T.assert_workspace(interrupted, scenario, "native")

                missing_bash = copy.deepcopy(outcome)
                missing_bash["workspaceRequests"].pop()
                with self.assertRaisesRegex(ValueError, "bashReturned"):
                    T.assert_workspace(missing_bash, scenario, "native")

                missing_discovery = copy.deepcopy(outcome)
                for request in missing_discovery["workspaceRequests"]:
                    request.update(instruction=False, skillBody=False, reference=False)
                with self.assertRaisesRegex(
                    ValueError, "projectInstruction, skillBody, relativeReference"
                ):
                    T.assert_workspace(missing_discovery, scenario, "native")

        denied_effect = copy.deepcopy(result)
        denied_effect["native"]["effect"] = True
        with self.assertRaisesRegex(ValueError, "marker ran without"):
            T.assert_workspace(denied_effect, "deny", "native")

    def test_frozen_plan_and_platforms(self):
        plan = json.loads(T.checked(T.PLAN.read_bytes(), T.PLAN_SHA))
        self.assertEqual(
            [row["sdk_version"] for row in plan["artifacts"]],
            ["0.3.317", "0.3.318", "0.3.319", "0.3.321", "0.3.322"],
        )
        with self.assertRaisesRegex(ValueError, "digest"):
            T.checked(b"substitution", T.PLAN_SHA)

    def test_current_original_plan_matches_exact_frozen_trees_and_cases(self):
        plan = T.qualification_plan(T.CURRENT_SCOPE)
        artifacts = plan["artifacts"]
        self.assertEqual(
            [row["sdk_version"] for row in artifacts],
            [f"0.3.{patch}" for patch in (339, 340, 341, *range(345, 357))],
        )
        inventory = json.loads(
            T.checked(
                (T.CURRENT / "dist-inventory.json").read_bytes(),
                "04a83157b2d90ef0ab927b9a7aed2b7ccdc34aac6b601d5ebde0a0fcd8eeaaa8",
            )
        )
        self.assertEqual(
            inventory["versions"],
            ["0.3.337"] + [row["sdk_version"] for row in artifacts],
        )
        remaining_cases = [
            ("prepared", "allow", False),
            ("prepared", "deny", False),
            ("prepared", "user-deny", False),
            ("prepared", "managed-deny", False),
            ("prepared", "error", False),
            ("prepared", "mcp-allow", False),
            ("prepared", "mcp-deny", False),
            ("prepared", "deadline", True),
            ("prepared", "cancel", True),
            ("prepared", "next-turn", True),
            ("sdk-options", "selected-user-deny", False),
        ]
        self.assertEqual(T.qualification_cases(T.CURRENT_SCOPE), remaining_cases)

    def test_resume_control_requires_native_resume_and_withholds_both_markers_until_turn(
        self,
    ):
        for patch in ("0.3.341", "0.3.348", "0.3.356"):
            self.assertEqual(
                T.qualification_cases(T.CURRENT_SCOPE, patch)[-1],
                ("prepared", "resume-control", False),
            )
        stream = ["--input-format", "stream-json", "--output-format", "stream-json"]
        seed_events = [
            {"event": "spawn", "args": stream, "envKeys": []},
            {"event": "wire", "command": "open", "success": True},
            {"event": "native_user_frame"},
            {"event": "native_init", "ownedApiKeySource": True},
        ]
        seed = {"events": seed_events, "allWaited": True, "children": 1}
        result = {
            **seed,
            "terminalStatus": "Completed",
            "driverWaitObserved": True,
            "driverWaitCode": 0,
            "events": [
                {
                    "event": "spawn",
                    "args": [*stream, "--resume=owned"],
                    "envKeys": [],
                },
                *seed_events[1:],
            ],
            "resumedTurn": {
                "refusal": "swallowtail.claude-agent.sdk.resume_account_mismatch",
                "driverWaitObserved": True,
            },
            "seedObservation": seed,
            "requests": [{"phase": "seed", "hasSeed": True, "hasPrompt": False}],
        }
        receipt = T.assert_resume_control(result)
        self.assertEqual(receipt["requests"], result["requests"])

        for change, message in (
            (
                lambda row: row["requests"].append({"phase": "open"}),
                "dispatch ordering",
            ),
            (
                lambda row: row["requests"].append({"phase": "unknown"}),
                "dispatch ordering",
            ),
            (
                lambda row: row["requests"].append({}),
                "dispatch ordering",
            ),
            (lambda row: row["events"].pop(2), "seed/resume lifecycle"),
            (lambda row: row["events"][0].update(args=stream), "seed/resume lifecycle"),
            (
                lambda row: row["seedObservation"].update(allWaited=False),
                "seed/resume lifecycle",
            ),
            (
                lambda row: row["resumedTurn"].update(refusal="other"),
                "first-turn check",
            ),
        ):
            with (
                self.subTest(message=message),
                self.assertRaisesRegex(ValueError, message),
            ):
                changed = copy.deepcopy(result)
                change(changed)
                T.assert_resume_control(changed)

    def test_prepared_observation_survives_sidecar_kill_after_close_receipt(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            sidecar = root / "owned.mjs"
            sidecar.write_text("""
                process.stdout.write(JSON.stringify({
                  type: "response", command: "close", success: true
                }) + "\\n");
                process.kill(process.pid, "SIGKILL");
            """)
            observation = root / "observation.json"
            config = root / "config.json"
            config.write_text(
                json.dumps({"sidecar": str(sidecar), "observation": str(observation)})
            )
            result = subprocess.run(
                [
                    "node",
                    str(ROOT / "scripts/claude-agent-sdk-trusted-sidecar.mjs"),
                    str(config),
                    "--prepared",
                ],
                capture_output=True,
                timeout=5,
            )
            self.assertEqual(result.returncode, -9, result.stderr)
            saved = json.loads(observation.read_text())
            self.assertEqual(
                saved["events"], [{"event": "wire", **json.loads(result.stdout)}]
            )

    def test_owned_mcp_peer_dispatches_and_returns_the_exact_result(self):
        with tempfile.TemporaryDirectory() as temporary:
            effect = Path(temporary) / "owned-effect"
            requests = [
                ("initialize", {"protocolVersion": "2025-11-25"}),
                ("tools/list", {}),
                ("tools/call", {"name": "echo", "arguments": {"text": "owned"}}),
            ]
            wire = "".join(
                json.dumps(
                    {"jsonrpc": "2.0", "id": i, "method": method, "params": params}
                )
                + "\n"
                for i, (method, params) in enumerate(requests)
            )
            peer = subprocess.run(
                [
                    "node",
                    str(ROOT / "scripts/claude-agent-sdk-trusted-mcp.mjs"),
                    str(effect),
                ],
                input=wire,
                capture_output=True,
                text=True,
                timeout=5,
                check=True,
            )
            replies = [json.loads(line) for line in peer.stdout.splitlines()]
            self.assertEqual([reply["id"] for reply in replies], [0, 1, 2])
            self.assertEqual(replies[0]["result"]["protocolVersion"], "2025-11-25")
            self.assertEqual(replies[1]["result"]["tools"][0]["name"], "echo")
            self.assertEqual(replies[2]["result"]["content"][0]["text"], "owned result")
            self.assertEqual(effect.read_text(), "called\n")

    def test_unsafe_sdk_archive_never_extracts(self):
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as temporary:
            raw = io.BytesIO()
            with tarfile.open(fileobj=raw, mode="w") as archive:
                row = tarfile.TarInfo("package/../../escape")
                row.size = 1
                archive.addfile(row, io.BytesIO(b"x"))
            with self.assertRaisesRegex(ValueError, "unsafe archive"):
                T.extract_sdk(raw.getvalue(), Path(temporary) / "sdk")

    def test_model_peer_emits_tool_then_continued_output(self):
        server = T.http.server.ThreadingHTTPServer(("127.0.0.1", 0), T.Peer)
        server.requests, server.case = [], "allow"
        server.effect, server.stopping = Path("/owned-effect"), threading.Event()
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            for messages, expected in [
                ([], "tool_use"),
                ([{"role": "user", "content": [{"type": "tool_result"}]}], "continued"),
            ]:
                req = urllib.request.Request(
                    "http://127.0.0.1:" + str(server.server_port) + "/v1/messages",
                    data=json.dumps({"messages": messages}).encode(),
                )
                with urllib.request.urlopen(req, timeout=2) as response:
                    raw = response.read(16384).decode()
                self.assertIn(expected, raw)
                self.assertIn("message_stop", raw)
        finally:
            server.shutdown()
            server.server_close()
            thread.join(timeout=5)
        self.assertFalse(thread.is_alive())

    def test_driver_observes_owned_child_close_and_callback(self):
        node = shutil.which("node")
        self.assertIsNotNone(node)
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as temporary:
            root = Path(temporary)
            sdk = root / "fake.mjs"
            sdk.write_text("""import process from "node:process";
export function query({options}) {
 const child=options.spawnClaudeCodeProcess({command:process.execPath,args:["-e","process.stdin.resume()"],cwd:options.cwd,env:options.env});
 return { initializationResult:async()=>({}), close:()=>child.stdin.end(),
 async *[Symbol.asyncIterator]() { await options.canUseTool("Write",{file_path:"owned"}); yield {type:"result",result:"continued"}; } };
}""")
            config = root / "case.json"
            config.write_text(
                json.dumps(
                    {
                        "sdk": str(sdk),
                        "native": "unused-owned-fake",
                        "workspace": str(root),
                        "case": "deny",
                        "environment": {
                            "PATH": str(Path(node).parent),
                            "HOME": str(root),
                        },
                    }
                )
            )
            result = subprocess.run(
                [
                    node,
                    str(ROOT / "scripts/claude-agent-sdk-trusted-case.mjs"),
                    str(config),
                ],
                capture_output=True,
                timeout=10,
                check=True,
            )
            observed = json.loads(result.stdout)
            # Exercise the actual portable limits, endpoint lifetime and parent
            # wait seam with owned source, never an original artifact.
            case_root = root / "cases"
            case_root.mkdir()
            case_result = T.case(
                case_root, sdk, Path("owned-unused"), Path(node), "deny"
            )
            self.assertEqual(case_result["returncode"], 0, case_result)
            self.assertTrue(case_result["allClosed"])
            self.assertTrue(observed["allClosed"])
            self.assertEqual(observed["children"], 1)
            self.assertEqual(
                len([v for v in observed["events"] if v["event"] == "callback"]), 1
            )
            self.assertEqual(
                len([v for v in observed["events"] if v["event"] == "native_close"]), 1
            )

    def test_shipped_sidecar_driver_uses_real_wire_and_owned_child(self):
        node = shutil.which("node")
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as temporary:
            root = Path(temporary)
            sdk = root / "sdk.mjs"
            (root / "package.json").write_text(
                json.dumps(
                    {"name": "@anthropic-ai/claude-agent-sdk", "version": "0.3.317"}
                )
            )
            (root / "manifest.json").write_text('{"version":"2.1.317"}')
            sdk.write_text("""export function query({prompt,options}) {
              const child=options.spawnClaudeCodeProcess({command:options.pathToClaudeCodeExecutable,args:["-e","process.stdin.resume()"],cwd:options.cwd,env:options.env});
              let interrupt;
              const interrupted = new Promise(resolve => { interrupt = resolve; });
              const cancel = options.cwd.endsWith("/sidecar-cancel/workspace");
              const stream=(async function*() { let count=0; for await(const input of prompt) { if(count++ === 0) {
              yield {type:"system",subtype:"init",cwd:options.cwd,model:options.model,session_id:"owned",tools:["Write"],permissionMode:"default"};
              if (cancel) {
                await interrupted;
                yield {type:"result",subtype:"error_during_execution",is_error:true,terminal_reason:"aborted_streaming",usage:{input_tokens:1,output_tokens:1}};
                return;
              }
              yield {type:"assistant",message:{content:[{type:"tool_use",id:"owned",name:"Write"}]}};
              await options.canUseTool("Write",{file_path:"owned"});
              yield {type:"user",message:{content:[{type:"tool_result",tool_use_id:"owned",is_error:true}]}}; }
              yield {type:"assistant",message:{content:[{type:"text",text:"continued"}]}};
              yield {type:"result",subtype:"success",result:"continued",is_error:false,usage:{input_tokens:1,output_tokens:1}}; }})();
              return Object.assign(stream,{initializationResult:async()=>({}), supportedModels:async()=>[{value:options.model}], accountInfo:async()=>({apiProvider:"firstParty",subscriptionType:"max",tokenSource:"oauth"}), interrupt:async()=>interrupt(), close:()=>child.stdin.end()});
            }""")
            cases = root / "cases"
            cases.mkdir()
            observed = T.case(
                cases, sdk, Path(node), Path(node), "deny", sidecar=True, bound=5
            )
            self.assertEqual(observed["returncode"], 0, observed)
            self.assertTrue(observed["allClosed"])
            self.assertTrue(observed["closeResponse"]["data"]["nativeExitObserved"])
            cancelled = T.case(
                cases, sdk, Path(node), Path(node), "cancel", sidecar=True, bound=5
            )
            self.assertEqual(cancelled["returncode"], 0, cancelled)
            T.assert_case(cancelled, "0.3.317", "shipped-sidecar")
            prepared = T.case(
                cases,
                sdk,
                Path(node),
                Path(node),
                "deny",
                prepared=True,
                owned_fake=True,
                bound=15,
            )
            self.assertEqual(prepared["driverWaitCode"], 0, prepared["driverStderr"])
            T.assert_case(prepared, "0.3.317", "prepared")
            lifecycle = T.case(
                cases,
                sdk,
                Path(node),
                Path(node),
                "next-turn",
                prepared=True,
                owned_fake=True,
                lifecycle=True,
                bound=15,
            )
            T.assert_case(lifecycle, "0.3.317", "prepared")
            self.assertEqual(
                len([e for e in observed["events"] if e["event"] == "callback"]), 1
            )

    def test_missing_terminal_refuses_reuse_and_waits_owned_native_and_transport(self):
        node = shutil.which("node")
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as temporary:
            root = Path(temporary)
            (root / "package.json").write_text(
                '{"name":"@anthropic-ai/claude-agent-sdk","version":"0.3.317"}'
            )
            (root / "manifest.json").write_text('{"version":"2.1.317"}')
            sdk = root / "sdk.mjs"
            sdk.write_text("""export function query({prompt,options}) {
              const child=options.spawnClaudeCodeProcess({command:options.pathToClaudeCodeExecutable,args:["-e","process.stdin.resume()"],cwd:options.cwd,env:options.env});
              let release; const held=new Promise(r=>release=r);
              const stream=(async function*(){ for await(const input of prompt) {
                yield {type:"system",subtype:"init",cwd:options.cwd,model:options.model,session_id:"owned",tools:["Write"],permissionMode:"default"};
                await held; return;
              }})();
              return Object.assign(stream,{initializationResult:async()=>({}),supportedModels:async()=>[{value:options.model}],
                accountInfo:async()=>({apiProvider:"firstParty",subscriptionType:"max",tokenSource:"oauth"}),
                interrupt:async()=>{},close:()=>{release();child.stdin.end();}});
            }""")
            cases = root / "cases"
            cases.mkdir()
            observed = T.case(
                cases,
                sdk,
                Path(node),
                Path(node),
                "deadline",
                prepared=True,
                owned_fake=True,
                lifecycle=True,
                expect_reuse_refusal=True,
                bound=15,
            )
            self.assertEqual(observed["returncode"], 0, observed)
            self.assertEqual(observed["terminalStatus"], "TimedOut")
            self.assertTrue(observed["reuseBlocked"])
            self.assertEqual(
                observed["reuseRefusals"], ["swallowtail.claude-agent.sdk.turn_active"]
            )
            self.assertNotIn("nextTurn", observed)
            self.assertTrue(observed["allWaited"])
            self.assertTrue(observed["driverWaitObserved"])
            self.assertTrue(observed["closeResponse"]["data"]["nativeExitObserved"])
            self.assertEqual(
                len(
                    [e for e in observed["events"] if e.get("event") == "turn_started"]
                ),
                1,
            )
            with self.assertRaisesRegex(ValueError, "genuine next turn"):
                T.assert_case(observed, "0.3.317", "prepared")


class AssertionTests(unittest.TestCase):
    def test_current_mcp_assertions_reject_missing_evidence(self):
        fixture = self.fixture("prepared", "allow")
        fixture.update(case="mcp-allow", effectContent="called\n")
        fixture["callbacks"][0]["toolName"] = "mcp__fixture__echo"
        next(e for e in fixture["events"] if e["event"] == "tool_started")[
            "toolName"
        ] = "mcp__fixture__echo"
        next(e for e in fixture["events"] if e["event"] == "turn_ended")["usage"] = {
            "inputTokens": 32,
            "outputTokens": 8,
        }
        fixture["events"] += [
            {"event": "spawn", "args": ["--await-initialize"]},
            {
                "event": "wire",
                "type": "response",
                "data": {
                    "mcpServerStatus": [{"name": "fixture", "status": "connected"}],
                },
            },
        ]
        row = {"sdk_version": "0.3.333", "mcp_delivery": "initialize"}
        T.assert_case(fixture, row["sdk_version"], "prepared")
        T.assert_current_prepared(fixture, row)
        for event in ("spawn", "wire", "turn_ended"):
            edited = copy.deepcopy(fixture)
            edited["events"] = [
                record for record in edited["events"] if record["event"] != event
            ]
            with self.subTest(event=event), self.assertRaises(ValueError):
                T.assert_case(edited, row["sdk_version"], "prepared")
                T.assert_current_prepared(edited, row)
        edited = copy.deepcopy(fixture)
        next(e for e in edited["events"] if e["event"] == "tool_ended").pop("isError")
        with self.assertRaisesRegex(ValueError, "tool decision outcome"):
            T.assert_case(edited, row["sdk_version"], "prepared")
        fixture["effectContent"] = "called\ncalled\n"
        with self.assertRaisesRegex(ValueError, "dispatch count"):
            T.assert_case(fixture, row["sdk_version"], "prepared")

    def fixture(self, driver="shipped-sidecar", name="deny"):
        silent = name == "managed-deny"
        callbacks = (
            []
            if silent or name in ("error", "cancel", "deadline")
            else [
                {
                    "event": "callback",
                    "toolName": "Write",
                    "effectBeforePermission": False,
                }
            ]
        )
        events = [
            {"event": "turn_started"},
            {"event": "tool_started", "toolCallId": "owned", "toolName": "Write"},
            {"event": "tool_ended", "toolCallId": "owned", "isError": name != "allow"},
            {"event": "output_delta", "delta": "continued"},
            {
                "event": "turn_ended",
                "isError": name in ("error", "cancel"),
                "stopReason": "error_during_execution"
                if name in ("error", "cancel")
                else "success",
                "terminalReason": "api_error"
                if name == "error"
                else "aborted_streaming"
                if name == "cancel"
                else None,
                "apiErrorStatus": 400 if name == "error" else None,
            },
            {"event": "native_close", "code": 0, "signal": None},
        ]
        if driver == "prepared":
            events[-1]["event"] = "native_exit"
        else:
            events += callbacks
        result = {
            "case": name,
            "returncode": 0,
            "driverWaitCode": 0,
            "allClosed": True,
            "allWaited": True,
            "children": 1,
            "effect": name == "allow",
            "events": events,
            "closeResponse": {"success": True, "data": {"nativeExitObserved": True}},
            "terminalStatus": {
                "deadline": "TimedOut",
                "cancel": "Cancelled",
                "error": "ProviderFailed",
            }.get(name, "Completed"),
            "turnCleanup": "Clean",
            "sessionCleanup": "Clean",
            "driverWaitObserved": True,
            "callbacks": callbacks,
            "cancellation": "Requested" if name == "cancel" else None,
            "runtimeEvents": [
                {"kind": "Started", "sequence": 0},
                {"kind": "Activity:Tool:Started:Running", "sequence": 1},
                {"kind": "OutputDelta", "sequence": 2, "content": "continued"},
            ],
        }
        if driver == "shipped-sidecar" and name == "cancel":
            events.append({"type": "response", "id": "cancel", "success": True})
        return result

    def test_actual_predicate_accepts_its_owned_controls(self):
        for driver in ["shipped-sidecar", "prepared"]:
            for name in [
                "allow",
                "deny",
                "user-deny",
                "managed-deny",
                "cancel",
                "error",
            ] + (["deadline"] if driver == "prepared" else []):
                T.assert_case(self.fixture(driver, name), "0.3.322", driver)

    def test_root_only_posture_requires_its_exact_positive_receipt(self):
        value = self.fixture("prepared")
        value.update(
            sessionCleanup="RootCompleted",
            sessionCleanupDiagnostic="swallowtail.claude-agent.sdk.close_root_only_degraded",
        )
        T.assert_case(value, "0.3.322", "prepared")
        value["driverWaitObserved"] = False
        with self.assertRaises(ValueError):
            T.assert_case(value, "0.3.322", "prepared")

    def test_actual_predicate_refuses_semantic_and_wait_mutations(self):
        for driver in ["shipped-sidecar", "prepared"]:
            base = self.fixture(driver)
            variants = []
            for event in [
                "output_delta",
                "tool_started",
                "tool_ended",
                "turn_started",
                "turn_ended",
                "native_exit" if driver == "prepared" else "native_close",
            ]:
                value = copy.deepcopy(base)
                value["events"] = [
                    e for e in value["events"] if e.get("event") != event
                ]
                variants.append(value)
            value = copy.deepcopy(base)
            value["events"][1], value["events"][2] = (
                value["events"][2],
                value["events"][1],
            )
            variants.append(value)
            for key, bad in [
                ("effect", True),
                ("allWaited" if driver == "prepared" else "allClosed", False),
                ("children", 0),
                ("driverWaitCode", None),
                ("failure", "startup error"),
            ]:
                value = copy.deepcopy(base)
                value[key] = bad
                variants.append(value)
            value = copy.deepcopy(base)
            value["closeResponse"]["data"]["nativeExitObserved"] = False
            variants.append(value)
            value = copy.deepcopy(base)
            if driver == "prepared":
                value["callbacks"] *= 2
            else:
                value["events"].append(
                    {
                        "event": "callback",
                        "toolName": "Write",
                        "effectBeforePermission": False,
                    }
                )
            variants.append(value)
            if driver == "prepared":
                for missing in (
                    "Started",
                    "Activity:Tool:Started:Running",
                    "OutputDelta",
                ):
                    value = copy.deepcopy(base)
                    value["runtimeEvents"] = [
                        e for e in value["runtimeEvents"] if e["kind"] != missing
                    ]
                    variants.append(value)
                value = copy.deepcopy(base)
                value["runtimeEvents"][2]["sequence"] = 0
                variants.append(value)
                value = copy.deepcopy(base)
                value.update(
                    sessionCleanup="RootCompleted",
                    sessionCleanupDiagnostic="unrelated_degradation",
                )
                variants.append(value)
            for value in variants:
                with self.subTest(driver=driver, value=value):
                    with self.assertRaises(ValueError):
                        T.assert_case(value, "0.3.322", driver)
            value = self.fixture(driver, "error")
            value["events"][4].update(isError=False, stopReason="success")
            with self.assertRaises(ValueError):
                T.assert_case(value, "0.3.322", driver)
        for key, bad in [
            ("terminalStatus", "Cancelled"),
            ("cancellation", "Requested"),
            ("sessionCleanup", "Degraded"),
            ("driverWaitObserved", False),
        ]:
            value = self.fixture("prepared", "deadline")
            value[key] = bad
            with self.assertRaises(ValueError):
                T.assert_case(value, "0.3.322", "prepared")

    def test_actual_lifecycle_assertion_refuses_old_terminal_misattribution(self):
        base = self.fixture("prepared", "cancel")
        base["lifecycle"] = True
        base["reuseRefusals"] = ["swallowtail.claude-agent.sdk.turn_active"]
        base["nextTurn"] = {
            "terminalStatus": "Completed",
            "output": "continued",
            "callbacks": [],
            "cancellation": None,
            "runtimeEvents": [
                {"kind": "Started", "sequence": 0},
                {"kind": "OutputDelta", "sequence": 1, "content": "continued"},
            ],
        }
        base["events"][5:5] = [
            {"event": "turn_started"},
            {"event": "output_delta", "delta": "continued"},
            {"event": "turn_ended", "isError": False, "stopReason": "success"},
        ]
        T.assert_case(base, "0.3.322", "prepared")
        variants = []
        for key, value in [
            ("terminalStatus", "TimedOut"),
            ("output", None),
            ("callbacks", [{"event": "callback"}]),
        ]:
            v = copy.deepcopy(base)
            v["nextTurn"][key] = value
            variants.append(v)
        v = copy.deepcopy(base)
        v["events"][4], v["events"][5] = v["events"][5], v["events"][4]
        variants.append(v)
        v = copy.deepcopy(base)
        v.pop("nextTurn")
        variants.append(v)
        v = copy.deepcopy(base)
        v["reuseRefusals"] = ["unrelated_error"]
        variants.append(v)
        v = copy.deepcopy(base)
        v["allWaited"] = False
        variants.append(v)
        v = copy.deepcopy(base)
        v["events"][7]["isError"] = True
        variants.append(v)
        for v in variants:
            with self.subTest(value=v), self.assertRaises(ValueError):
                T.assert_case(v, "0.3.322", "prepared")

    def test_original_error_cannot_be_a_caught_startup_failure(self):
        value = {
            "case": "error",
            "returncode": 0,
            "driverWaitCode": 0,
            "allClosed": True,
            "allWaited": True,
            "children": 1,
            "effect": False,
            "failure": "SDK import failed",
            "events": [{"event": "native_close", "code": 0}],
        }
        with self.assertRaises(ValueError):
            T.assert_case(value, "0.3.322", "sdk-options")


if __name__ == "__main__":
    unittest.main()
