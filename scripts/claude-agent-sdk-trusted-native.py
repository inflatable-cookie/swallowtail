"""Small frozen-original qualification runner; OS/runtime base is trusted."""

import argparse
import base64
import contextlib
import hashlib
import http.server
import importlib.util
import io
import json
import os
import platform
import resource
import subprocess
import sys
import tarfile
import threading
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "crates/swallowtail-adapter-claude-agent/tests/fixtures"
PLAN = FIXTURES / "claude-agent-sdk-native-proof/probe-plan.json"
PLAN_SHA = "e177a8267f37f8269533ce82fa20ddd89c1784bc0e37cbcf0efdaa15f1e29502"
CURRENT = FIXTURES / "claude-agent-sdk-0.3.356"
CURRENT_SHA = "fdaf60e3d7d0d3152cf01b7ca95eeebafaa82a3c9376a4b2a272ef0430a3f434"
CURRENT_SCOPE = "prepared-lifecycle"
RESUME_CONTROLS = ("0.3.341", "0.3.348", "0.3.356")
BOUNDARY_IDENTITY = FIXTURES / "claude-agent-sdk-0.3.337/identity.json"
BOUNDARY_IDENTITY_SHA = (
    "0482a258aa5e9caab8ccb82c3031de6846f4da9b380cc8259a9d48d35d0285eb"
)
CASES = ("allow", "deny", "user-deny", "managed-deny", "cancel", "error")
WORKSPACE_CASES = ("allow", "deny", "sibling", "restricted")
WORKSPACE_WORKFLOW = (
    "inflatable-cookie/swallowtail/.github/workflows/sdk240-trusted-native.yml@"
)
WORKSPACE_SKILL = "offline-workspace-marker"
WORKSPACE_COMMAND = "printf '%s\\n' approved > workspace-proof.marker"
BOUNDARY_SPEC = importlib.util.spec_from_file_location(
    "trusted_boundary", ROOT / "scripts/claude-agent-sdk-trusted-boundary.py"
)
BOUNDARY = importlib.util.module_from_spec(BOUNDARY_SPEC)
BOUNDARY_SPEC.loader.exec_module(BOUNDARY)
LEASE_SPEC = importlib.util.spec_from_file_location(
    "trusted_lease", ROOT / "scripts/claude-agent-sdk-trusted-lease.py"
)
LEASE = importlib.util.module_from_spec(LEASE_SPEC)
LEASE_SPEC.loader.exec_module(LEASE)
TURN_ISOLATION_SPEC = importlib.util.spec_from_file_location(
    "trusted_turn_isolation",
    ROOT / "scripts/claude-agent-sdk-trusted-turn-isolation.py",
)
TURN_ISOLATION = importlib.util.module_from_spec(TURN_ISOLATION_SPEC)
TURN_ISOLATION_SPEC.loader.exec_module(TURN_ISOLATION)
PROMPT_PROVENANCE_SPEC = importlib.util.spec_from_file_location(
    "trusted_prompt_provenance",
    ROOT / "scripts/claude-agent-sdk-trusted-prompt-provenance.py",
)
PROMPT_PROVENANCE = importlib.util.module_from_spec(PROMPT_PROVENANCE_SPEC)
PROMPT_PROVENANCE_SPEC.loader.exec_module(PROMPT_PROVENANCE)
DRAFT_SPEC = importlib.util.spec_from_file_location(
    "trusted_draft", ROOT / "scripts/claude-agent-sdk-trusted-draft.py"
)
DRAFT = importlib.util.module_from_spec(DRAFT_SPEC)
DRAFT_SPEC.loader.exec_module(DRAFT)
REGISTERED_SPEC = importlib.util.spec_from_file_location(
    "trusted_registered", ROOT / "scripts/claude-agent-sdk-trusted-registered.py"
)
REGISTERED = importlib.util.module_from_spec(REGISTERED_SPEC)
REGISTERED_SPEC.loader.exec_module(REGISTERED)
POLICY_SPEC = importlib.util.spec_from_file_location(
    "trusted_policy", ROOT / "scripts/claude-agent-sdk-trusted-policy.py"
)
POLICY = importlib.util.module_from_spec(POLICY_SPEC)
POLICY_SPEC.loader.exec_module(POLICY)

PROJECTION_SPEC = importlib.util.spec_from_file_location(
    "trusted_registered_projection",
    ROOT / "scripts/claude-agent-sdk-trusted-registered-projection.py",
)
PROJECTION = importlib.util.module_from_spec(PROJECTION_SPEC)
PROJECTION_SPEC.loader.exec_module(PROJECTION)


def case_limits():
    for kind, value in (
        (resource.RLIMIT_CPU, 45),
        (resource.RLIMIT_NOFILE, 256),
        (resource.RLIMIT_FSIZE, 1048576),
        (resource.RLIMIT_CORE, 0),
        (resource.RLIMIT_AS, 32 * 1024**4),
    ):
        hard = resource.getrlimit(kind)[1]
        target = value if hard == resource.RLIM_INFINITY else min(value, hard)
        resource.setrlimit(kind, (target, target))


def workspace_reply(server, body):
    """Drive the same owned Skill, Read and Bash sequence through native."""
    messages = body.get("messages", [])
    message_text = json.dumps(messages)
    if "Exercise the owned offline marker fixture." not in message_text:
        return None
    context = message_text + json.dumps(body.get("system"))
    tools = {tool["name"] for tool in body.get("tools", []) if "name" in tool}
    results = {
        part["tool_use_id"]: part
        for message in messages
        if isinstance(message.get("content"), list)
        for part in message["content"]
        if part.get("type") == "tool_result"
    }
    server.workspace_requests.append(
        {
            "instruction": "OFFLINE_PROJECT_INSTRUCTION_430" in context,
            "siblingInstruction": "OFFLINE_SIBLING_DECOY" in context,
            "ambient": [
                name
                for name in ("PARENT", "USER", "LOCAL")
                if f"OFFLINE_{name}_DECOY" in context
            ],
            "skillBody": "references/marker.md) before requesting Bash" in message_text,
            "reference": "OFFLINE_RELATIVE_REFERENCE_430"
            in json.dumps(results.get("workspace-read", {})),
            "toolResults": sorted(results),
            "bashResultError": results.get("workspace-bash", {}).get("is_error"),
            "tools": sorted(tools),
        }
    )
    if server.case in ("sibling", "restricted"):
        return None
    for name, identity, payload in (
        ("Skill", "workspace-skill", {"skill": WORKSPACE_SKILL}),
        ("Read", "workspace-read", {"file_path": str(server.workspace_reference)}),
        ("Bash", "workspace-bash", {"command": WORKSPACE_COMMAND}),
    ):
        if name in tools and identity not in results:
            return {"type": "tool_use", "id": identity, "name": name, "input": payload}
    return None


def default_prepared_driver():
    """The prepared example path: explicit override, else the build output.

    The declared build selector puts the example through Oxide, which may
    place it outside this checkout's target directory; an `oxide exec`
    lease names that directory in CARGO_TARGET_DIR. CI keeps its normal
    plain-Cargo output path because the variable is unset there."""
    override = os.environ.get("SDK240_PREPARED_DRIVER")
    if override:
        return override
    target = os.environ.get("CARGO_TARGET_DIR")
    base = Path(target) if target else ROOT / "target"
    return str(base / "debug/examples/sdk240-trusted-prepared")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def fetch(url, maximum):
    if not url.startswith(
        ("https://nodejs.org/dist/", "https://registry.npmjs.org/@anthropic-ai/")
    ):
        raise ValueError("unapproved artifact URL")
    with urllib.request.urlopen(url, timeout=60) as response:
        data = response.read(maximum + 1)
    if len(data) > maximum:
        raise ValueError("artifact size bound")
    return data


def checked(data, expected):
    if digest(data) != expected:
        raise ValueError("frozen artifact digest mismatch")
    return data


def verify_integrity(data, expected):
    actual = "sha512-" + base64.b64encode(hashlib.sha512(data).digest()).decode()
    if actual != expected:
        raise ValueError("frozen npm archive integrity mismatch")


def extract_sdk(data, target):
    target.mkdir()
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        members = archive.getmembers()
        if len(members) > 64:
            raise ValueError("SDK member bound")
        for member in members:
            name = Path(member.name)
            if name.is_absolute() or ".." in name.parts or name.parts[0] != "package":
                raise ValueError("unsafe archive path")
            if member.isdir():
                continue
            if not member.isfile() or member.size > 16777216:
                raise ValueError("unsafe SDK member")
            destination = target.joinpath(*name.parts[1:])
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(archive.extractfile(member).read())


def provision(base, target_platform, tuple_row):
    version = tuple_row["sdk_version"]
    sdk_data = checked(
        fetch(
            "https://registry.npmjs.org/@anthropic-ai/claude-agent-sdk/-/claude-agent-sdk-"
            + version
            + ".tgz",
            33554432,
        ),
        tuple_row["wrapper_tarball_sha256"],
    )
    if "wrapper_tarball_integrity" in tuple_row:
        verify_integrity(sdk_data, tuple_row["wrapper_tarball_integrity"])
    sdk = base / "sdk"
    extract_sdk(sdk_data, sdk)
    binary_row = tuple_row["platforms"][target_platform]
    native_data = fetch(
        "https://registry.npmjs.org/@anthropic-ai/claude-agent-sdk-"
        + target_platform
        + "/-/claude-agent-sdk-"
        + target_platform
        + "-"
        + version
        + ".tgz",
        536870912,
    )
    if "archive_integrity" in binary_row:
        verify_integrity(native_data, binary_row["archive_integrity"])
    native_path = base / "claude"
    with tarfile.open(fileobj=io.BytesIO(native_data)) as archive:
        members = archive.getmembers()
        files = [member for member in members if member.isfile()]
        if "archive_files" in binary_row and len(files) != binary_row["archive_files"]:
            raise ValueError("native archive file count mismatch")
        member = archive.getmember("package/claude")
        if not member.isfile() or member.size != binary_row["binary_bytes"]:
            raise ValueError("native type/size mismatch")
        with archive.extractfile(member) as payload, native_path.open("wb") as output:
            actual = hashlib.sha256()
            for chunk in iter(lambda: payload.read(1048576), b""):
                actual.update(chunk)
                output.write(chunk)
            if actual.hexdigest() != binary_row["binary_sha256"]:
                raise ValueError("frozen native payload digest mismatch")
    native_path.chmod(0o700)
    return sdk / "sdk.mjs", native_path


def provision_node(base, target_platform):
    ledger = json.loads(
        (FIXTURES / "claude-agent-sdk-node-22.23.3/identity.json").read_text()
    )["artifact_identities"][1]
    manifest = checked(
        fetch(ledger["checksums_manifest"], 65536), ledger["checksums_manifest_sha256"]
    )
    name = "node-v22.23.3-" + target_platform + ".tar.xz"
    expected = dict(line.split()[::-1] for line in manifest.decode().splitlines())[name]
    data = checked(
        fetch("https://nodejs.org/dist/v22.23.3/" + name, 67108864), expected
    )
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        member = archive.getmember(name[:-7] + "/bin/node")
        if not member.isfile() or member.size > 200000000:
            raise ValueError("Node member bound")
        node = archive.extractfile(member).read()
    destination = base / "node"
    destination.write_bytes(node)
    destination.chmod(0o700)
    observed = (
        subprocess.run(
            [str(destination), "--version"],
            env={"PATH": "/usr/bin:/bin", "HOME": str(base), "TMPDIR": str(base)},
            capture_output=True,
            timeout=10,
            check=True,
        )
        .stdout.decode()
        .strip()
    )
    if observed != "v22.23.3":
        raise ValueError("Node observed version mismatch")
    return destination, {
        "archiveSha256": expected,
        "binarySha256": digest(node),
        "version": "22.23.3",
    }


class Peer(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        if not 0 < length <= 1048576:
            self.send_error(413)
            return
        body = json.loads(self.rfile.read(length))
        request = {
            "path": self.path,
            "model": body.get("model"),
            "messageRoles": [m.get("role") for m in body.get("messages", [])],
        }
        if self.server.case == "resume-control":
            messages = json.dumps(body.get("messages", []))
            phase = self.server.resume_phase
            request.update(
                phase=phase.read_text() if phase.exists() else "seed",
                hasSeed="Retain the owned seed transcript marker." in messages,
                hasPrompt="Report the owned resumed turn." in messages,
            )
        self.server.requests.append(request)
        if "count_tokens" in self.path:
            data = b'{"input_tokens":16}'
            self.send_response(200)
            self.end_headers()
            self.wfile.write(data)
            return
        if self.server.case == "error":
            self.send_response(400)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(
                b'{"type":"error","error":{"type":"invalid_request_error","message":"owned fixture error"}}'
            )
            return
        next_turn = (
            hasattr(self.server, "next_turn_marker")
            and self.server.next_turn_marker.exists()
        )
        if self.server.case in ("cancel", "deadline") and not next_turn:
            self.server.stopping.wait(4)
        continued = (
            self.server.case == "resume-control"
            or next_turn
            or any(
                isinstance(message.get("content"), list)
                and any(
                    part.get("type") == "tool_result" for part in message["content"]
                )
                for message in body.get("messages", [])
            )
        )
        mcp = self.server.case.startswith("mcp-")
        scripted_reply = getattr(self.server, "scripted_reply", None)
        gate = None
        if scripted_reply:
            content = scripted_reply(self.server, body)
            if content is None:
                content = {"type": "text", "text": "continued"}
            if isinstance(content, tuple):
                content, gate = content
        else:
            content = (
                {"type": "text", "text": "continued"}
                if continued
                else {
                    "type": "tool_use",
                    "id": "owned-tool",
                    "name": "mcp__fixture__echo" if mcp else "Write",
                    "input": {"text": "owned"}
                    if mcp
                    else {
                        "file_path": str(self.server.effect),
                        "content": "owned effect",
                    },
                }
            )
        blocks = content if isinstance(content, list) else [content]
        continued = blocks[-1]["type"] == "text"
        message = {
            "id": f"msg-owned-{len(self.server.requests)}",
            "type": "message",
            "role": "assistant",
            "model": body.get("model", "fixture"),
            "content": [],
            "stop_reason": None,
            "stop_sequence": None,
            "usage": {"input_tokens": 16, "output_tokens": 4},
        }
        if scripted_reply is PROMPT_PROVENANCE.reply:
            message.update(PROMPT_PROVENANCE.ENDPOINT_UUID_FIELDS)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        records = [("message_start", {"message": message})]
        partial = getattr(self.server, "turn_progress", False)
        for index, block in enumerate(blocks):
            tool = block["type"] == "tool_use"
            initial = {**block, "input": {}} if tool else {"type": "text", "text": ""}
            text = json.dumps(block["input"]) if tool else block["text"]
            split = partial and len(text) > 1
            cut = len(text) // 2
            fragments = [text[:cut], text[cut:]] if split else [text]
            records.append(
                ("content_block_start", {"index": index, "content_block": initial})
            )
            for fragment in fragments:
                delta = (
                    {"type": "input_json_delta", "partial_json": fragment}
                    if tool
                    else {"type": "text_delta", "text": fragment}
                )
                records.append(
                    ("content_block_delta", {"index": index, "delta": delta})
                )
            records.append(("content_block_stop", {"index": index}))
        records.extend(
            [
                (
                    "message_delta",
                    {
                        "type": "message_delta",
                        "delta": {
                            "stop_reason": "end_turn" if continued else "tool_use",
                            "stop_sequence": None,
                        },
                        "usage": {"output_tokens": 4},
                    },
                ),
                ("message_stop", {"type": "message_stop"}),
            ]
        )
        try:
            for offset, (event, value) in enumerate(records):
                self.wfile.write(
                    (
                        "event: "
                        + event
                        + "\ndata: "
                        + json.dumps({**value, "type": event})
                        + "\n\n"
                    ).encode()
                )
                self.wfile.flush()
                if offset == 2 and gate is not None:
                    TURN_ISOLATION.wait_for_first_text(self.server, gate)
        except (BrokenPipeError, ConnectionResetError):
            pass


def case(
    base,
    sdk,
    native,
    node,
    name,
    *,
    sidecar=False,
    prepared=False,
    owned_fake=False,
    version="0.3.317",
    bound=45,
    lifecycle=False,
    expect_reuse_refusal=False,
    workspace_mode=None,
    boundary_mode=None,
    boundary_mutation=None,
    lease_mode=None,
    turn_isolation_mode=None,
    turn_progress=False,
    prompt_provenance_mode=None,
    draft_mode=None,
):
    projected = name in PROJECTION.CASES
    registered_draft = draft_mode in ("registered-fake", "registered-native")
    prepared_draft = registered_draft or draft_mode in (
        "prepared-fake",
        "prepared-native",
    )
    if prepared_draft and (not prepared or owned_fake != draft_mode.endswith("-fake")):
        raise ValueError(
            "prepared draft requires the matching consumer and evidence source"
        )
    if expect_reuse_refusal and not owned_fake:
        raise ValueError("missing terminal fixture is owned-only")
    workspace_environment = (
        workspace_original_environment()
        if workspace_mode in ("wrapper", "native")
        or "native"
        in (
            boundary_mode,
            lease_mode,
            turn_isolation_mode,
            prompt_provenance_mode,
            draft_mode,
        )
        or draft_mode in ("prepared-native", "registered-native")
        else {}
    )
    prefix = (
        f"draft-{draft_mode}-"
        if draft_mode
        else f"prompt-provenance-{prompt_provenance_mode}-"
        if prompt_provenance_mode
        else f"turn-isolation-{turn_isolation_mode}-{'progress-' if turn_progress else ''}"
        if turn_isolation_mode
        else f"lease-{lease_mode}-"
        if lease_mode
        else f"boundary-{boundary_mode}-"
        if boundary_mode
        else f"workspace-{workspace_mode}-"
        if workspace_mode
        else "prepared-"
        if prepared
        else "sidecar-"
        if sidecar
        else ""
    )
    root = base / (prefix + name)
    root.mkdir()
    home, workspace = root / "home", root / "workspace"
    home.mkdir()
    if not boundary_mode:
        workspace.mkdir()
    if (
        workspace_mode
        or boundary_mode
        or lease_mode
        or turn_isolation_mode
        or prompt_provenance_mode
        or draft_mode
    ):
        (root / "tmp").mkdir()
    effect = home / "owned-effect.txt"
    settings = {"permissions": {"denyInsteadOfPrompting": True}}
    if name in ("user-deny", "selected-user-deny"):
        (home / ".claude").mkdir()
        (home / ".claude/settings.json").write_text(json.dumps(settings))
    managed = (
        Path("/etc/claude-code/managed-settings.json")
        if platform.system() == "Linux"
        else Path("/Library/Application Support/ClaudeCode/managed-settings.json")
    )
    if registered_draft and owned_fake:
        managed = root / "managed-settings.json"
    managed_settings = (
        settings
        if name == "managed-deny"
        else REGISTERED.ADMIN_SETTINGS
        if name == "registered-admin"
        else None
    )
    if managed_settings is not None:
        if managed.exists():
            raise ValueError("disposable fixture settings already present")
        managed.parent.mkdir(parents=True, exist_ok=True)
        managed.write_text(json.dumps(managed_settings))
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Peer)
    server.daemon_threads = False
    server.requests, server.effect, server.case = [], effect, name
    server.scripted_reply = (
        PROJECTION.reply
        if projected
        else REGISTERED.reply
        if registered_draft
        else DRAFT.prepared_reply
        if prepared_draft
        else DRAFT.reply
        if draft_mode
        else PROMPT_PROVENANCE.reply
        if prompt_provenance_mode
        else TURN_ISOLATION.reply
        if turn_isolation_mode
        else LEASE.reply
        if lease_mode
        else BOUNDARY.reply
        if boundary_mode
        else workspace_reply
        if workspace_mode
        else None
    )
    server.boundary_root = root
    server.turn_progress = turn_progress
    server.workspace_requests = []
    server.workspace_reference = (
        root / "project/.claude/skills" / WORKSPACE_SKILL / "references/marker.md"
    )
    server.stopping = threading.Event()
    server.next_turn_marker = root / "next-turn-ready"
    server.resume_phase = root / "resume-phase"
    thread = threading.Thread(target=server.serve_forever)
    thread.start()
    environment = {
        "HOME": str(home),
        "TMPDIR": str(root),
        "PATH": str(node.parent) + ":/usr/bin:/bin",
        "LANG": "C.UTF-8",
        "ANTHROPIC_API_KEY": "owned-fixture-key",
        "ANTHROPIC_BASE_URL": "http://127.0.0.1:" + str(server.server_port),
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1",
        "DISABLE_AUTOUPDATER": "1",
        "CLAUDE_CODE_ENTRYPOINT": "sdk-ts",
    }
    config = {
        "sdk": str(sdk),
        "native": str(native),
        "workspace": str(workspace),
        "case": name,
        "lifecycle": lifecycle,
        "expectReuseRefusal": expect_reuse_refusal,
        "nextTurnMarker": str(server.next_turn_marker),
        "effect": str(effect),
        "mcpPeer": str(ROOT / "scripts/claude-agent-sdk-trusted-mcp.mjs"),
        "sidecar": str(
            ROOT
            / "crates/swallowtail-adapter-claude-agent/sidecar/claude-agent-sdk-sidecar.mjs"
        ),
        "sdkVersion": version,
        "nativeVersion": "2.1." + version.rsplit(".", 1)[1],
        "manifest": str(sdk.parent / "manifest.json"),
        "environment": environment,
        "node": str(node),
        "observer": str(ROOT / "scripts/claude-agent-sdk-trusted-sidecar.mjs"),
        "observation": str(root / "observation.json"),
        "seedObservation": str(root / "seed-observation.json"),
        "resumePhase": str(server.resume_phase),
        "ownedFake": owned_fake,
        "managedFile": str(managed),
    }
    config_path = root / "case.json"
    config_path.write_text(json.dumps(config))
    command = [
        str(node),
        str(
            ROOT
            / (
                "scripts/claude-agent-sdk-trusted-sidecar.mjs"
                if sidecar
                else "scripts/claude-agent-sdk-trusted-case.mjs"
            )
        ),
        str(config_path),
    ]
    if draft_mode == "registered-native":
        environment.update(workspace_environment)
    if prepared:
        command = [
            default_prepared_driver(),
            str(config_path),
        ]
        if os.environ.get("GITHUB_ACTIONS") == "true":
            environment["GITHUB_ACTIONS"] = "true"
    if workspace_mode:
        command = [
            str(node),
            str(ROOT / "scripts/claude-agent-sdk-trusted-workspace-proof.mjs"),
            str(root),
            name,
        ]
        if workspace_mode != "fake":
            environment.update(workspace_environment)
            command.append(str(sdk))
        if workspace_mode == "native":
            command.append(str(native))
    if boundary_mode:
        command = [
            str(node),
            str(ROOT / "scripts/claude-agent-sdk-trusted-boundary-proof.mjs"),
            str(root),
            name,
        ]
        if boundary_mode == "native":
            environment.update(workspace_environment)
            command += [str(sdk), str(native)]
        elif boundary_mutation:
            environment["BOUNDARY_FAKE_MUTATION"] = boundary_mutation
    if lease_mode:
        command = [
            str(node),
            str(ROOT / "scripts/claude-agent-sdk-trusted-lease-proof.mjs"),
            str(root),
        ]
        if lease_mode == "native":
            environment.update(workspace_environment)
            command += [str(sdk), str(native)]
        elif lease_mode == "fake-local-only":
            environment["LEASE_FAKE_STDIO_CANCEL"] = "none"
        elif lease_mode == "fake-late-stdio":
            environment["LEASE_FAKE_STDIO_CANCEL"] = "late"
    if turn_isolation_mode:
        command = [
            str(node),
            str(ROOT / "scripts/claude-agent-sdk-trusted-turn-isolation-proof.mjs"),
            str(root),
        ]
        if turn_progress:
            environment["SDK240_TURN_PROGRESS"] = "1"
        if turn_isolation_mode == "native":
            environment.update(workspace_environment)
            command += [str(sdk), str(native)]
    if prompt_provenance_mode:
        environment["SWALLOWTAIL_PROVENANCE_ENDPOINT_UUID"] = (
            PROMPT_PROVENANCE.ENDPOINT_UUID
        )
        command = [
            str(node),
            str(ROOT / "scripts/claude-agent-sdk-trusted-prompt-provenance-proof.mjs"),
            str(root),
        ]
        if prompt_provenance_mode == "native":
            environment.update(workspace_environment)
            command += [str(sdk), str(native)]
    if draft_mode and not prepared_draft:
        command = [
            str(node),
            str(ROOT / "scripts/claude-agent-sdk-trusted-draft-proof.mjs"),
            str(config_path),
        ]
        environment.update(workspace_environment)
    if platform.system() == "Darwin":
        command = [
            "/usr/bin/sandbox-exec",
            "-p",
            '(version 1)(allow default)(deny network*)(allow network-outbound (remote ip "localhost:*"))(allow network-inbound (local ip "localhost:*"))',
            *command,
        ]

    deadline_failure = None
    try:
        if draft_mode:
            if prepared_draft:
                if registered_draft:
                    wrapper = (
                        ROOT / "scripts/claude-agent-sdk-trusted-registered-wrapper.mjs"
                    )
                    courier = os.environ["SDK240_REGISTERED_COURIER"]
                    if projected:
                        PROJECTION.setup(
                            server,
                            root,
                            config,
                            DRAFT,
                            REGISTERED,
                            POLICY,
                            wrapper,
                            courier,
                        )
                    else:
                        REGISTERED.setup(server, root, config, DRAFT, wrapper, courier)
                else:
                    DRAFT.setup_prepared(server, root, config)
                layout_before, skill_base = DRAFT.prepared_layout(workspace)
            else:
                DRAFT.setup(server, root, config)
            config_path.write_text(json.dumps(config))
        with (
            (root / "stdout.json").open("wb") as output,
            (root / "stderr.txt").open("wb") as error,
        ):
            process = subprocess.Popen(
                command,
                env=environment,
                cwd=root
                if boundary_mode
                or lease_mode
                or turn_isolation_mode
                or prompt_provenance_mode
                else workspace,
                stdout=output,
                stderr=error,
                start_new_session=True,
                preexec_fn=case_limits,
            )
            try:
                code = process.wait(timeout=bound)
            except subprocess.TimeoutExpired as timeout_error:
                os.killpg(process.pid, 9)
                code = process.wait(timeout=5)
                diagnostic = (
                    "case deadline; actual driver wait="
                    + str(code)
                    + " stderr="
                    + (root / "stderr.txt").read_text(errors="replace")[:32768]
                )
                if not draft_mode:
                    raise RuntimeError(diagnostic) from timeout_error
                # This proof needs the request and byte history even if a
                # stalled child never emitted its summary.
                deadline_failure = diagnostic
            if prepared_draft and code != 0:
                # A driver fault can leave its observer or fixture child alive.
                with contextlib.suppress(ProcessLookupError):
                    os.killpg(process.pid, 9)
        output = (root / "stdout.json").read_bytes()
        if len(output) > 1048576 or (root / "stderr.txt").stat().st_size > 1048576:
            raise ValueError("case output bound")
        try:
            result = json.loads(output) if output else {}
        except ValueError:
            result = {"failure": "invalid driver output"}
        if prepared and (root / "observation.json").is_file():
            try:
                observation = json.loads((root / "observation.json").read_bytes())
            except ValueError as error:
                raise ValueError(
                    "invalid prepared observation; actual driver wait="
                    + str(code)
                    + " stderr="
                    + (root / "stderr.txt").read_text(errors="replace")[:32768]
                    + " stdout="
                    + output.decode(errors="replace")[:32768]
                ) from error
            result.update(observation)
            result["closeResponse"] = next(
                (
                    e
                    for e in result["events"]
                    if e.get("type") == "response"
                    and "nativeExitObserved" in e.get("data", {})
                ),
                {},
            )
        if name == "resume-control":
            seed_observation = root / "seed-observation.json"
            if seed_observation.is_file():
                result["seedObservation"] = json.loads(seed_observation.read_bytes())
        result["driverWaitCode"] = code
        result["driverStderr"] = (root / "stderr.txt").read_text(errors="replace")[
            :32768
        ]
        result.update(
            returncode=code,
            effect=effect.exists(),
            effectContent=effect.read_text()
            if name.startswith("mcp-") and effect.is_file()
            else None,
            requests=server.requests,
            case=name,
            lifecycle=lifecycle,
        )
        if (
            workspace_mode
            or boundary_mode
            or lease_mode
            or turn_isolation_mode
            or prompt_provenance_mode
            or draft_mode
        ):
            result["workspaceRequests"] = server.workspace_requests
        if draft_mode:
            result["gitStatus"] = DRAFT.git(workspace, config, "status", "--porcelain")
            result["files"] = (REGISTERED if registered_draft else DRAFT).snapshot(
                workspace
            )
            if deadline_failure:
                result["failure"] = deadline_failure
        if prepared_draft:
            result.update(
                provider="simulated" if owned_fake else "original-native",
                layoutBefore=layout_before,
                layoutAfter=DRAFT.prepared_layout(workspace)[0],
                canonicalSkillBase=skill_base,
                scriptedReadPath=str(server.draft_reference),
                transcripts=sorted(
                    str(path.relative_to(home)) for path in home.rglob("*.jsonl")
                ),
            )
        if registered_draft:
            transcripts, logs = REGISTERED.classify_jsonl(result["transcripts"])
            result.update(transcripts=transcripts, mcpDiagnosticLogs=logs)
            fake_error = root / "observation.json.fake-error"
            if fake_error.is_file():
                result["driverStderr"] += fake_error.read_text()
            for name in ("launch", "skills"):
                path = root / f"observation.json.{name}"
                if path.is_file():
                    result[name] = [
                        json.loads(line) for line in path.read_text().splitlines()
                    ]
        if projected:
            PROJECTION.finish(server, result, config, DRAFT)
        return result
    finally:
        server.stopping.set()
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)
        if thread.is_alive():
            raise RuntimeError("endpoint wait missing")
        if managed_settings is not None:
            managed.unlink()


def assert_prepared_lifecycle(result, version, driver):
    def need(condition, message):
        if not condition:
            raise ValueError(message)

    need(driver == "prepared", "lifecycle uses actual prepared route")
    events = result.get("events", [])
    starts = [i for i, e in enumerate(events) if e.get("event") == "turn_started"]
    ends = [i for i, e in enumerate(events) if e.get("event") == "turn_ended"]
    need(
        len(starts) == len(ends) == 2 and starts[0] < ends[0] < starts[1] < ends[1],
        "old terminal must drain before next start",
    )
    need(
        all(
            v == "swallowtail.claude-agent.sdk.turn_active"
            for v in result.get("reuseRefusals", [])
        ),
        "only typed busy refusals",
    )
    need(not result.get("reuseBlocked"), "genuine next turn admitted")
    next_turn = result["nextTurn"]
    need(
        next_turn.get("terminalStatus") == "Completed"
        and next_turn.get("output") == "continued"
        and next_turn.get("callbacks") == []
        and next_turn.get("cancellation") is None,
        "next turn has its own successful outcome without old callback or cancellation",
    )
    runtime = next_turn.get("runtimeEvents", [])
    need(
        runtime
        and runtime[0]["kind"] == "Started"
        and all(a["sequence"] < b["sequence"] for a, b in zip(runtime, runtime[1:]))
        and any(
            e["kind"] == "OutputDelta" and "continued" in (e.get("content") or "")
            for e in runtime
        ),
        "next projection and continuation",
    )
    end = events[ends[1]]
    need(
        not any(
            e.get("event") in ("callback", "tool_started", "tool_ended")
            for e in events[starts[1] : ends[1]]
        ),
        "next text-only turn has no tool edge",
    )
    need(
        end.get("isError") is False and end.get("stopReason") == "success",
        "next native result is successful",
    )
    need(
        any(
            e.get("event") == "output_delta" and "continued" in e.get("delta", "")
            for e in events[starts[1] : ends[1]]
        ),
        "next native continued output",
    )
    first = dict(result)
    first.pop("nextTurn")
    first["lifecycle"] = False
    first["events"] = events[: starts[1]] + [
        e
        for e in events[ends[1] + 1 :]
        if e.get("event") in ("native_exit", "native_close")
    ]
    if first["case"] == "next-turn":
        first["case"] = "deny"
    if first["case"] == "deadline":
        need(
            events[ends[0]].get("terminalReason") == "aborted_streaming"
            and events[ends[0]].get("isError") is True,
            "exact old deadline terminal",
        )
    assert_case(first, version, driver)


def assert_case(result, version, driver):
    """The actual original-proof predicate, also exercised by owned mutations."""

    def need(condition, label):
        if not condition:
            raise ValueError(label)

    if result.get("lifecycle"):
        if not isinstance(result.get("nextTurn"), dict):
            raise ValueError("lifecycle requires a genuine next turn")
        return assert_prepared_lifecycle(result, version, driver)
    name = result["case"]
    mcp = name.startswith("mcp-")
    tool = "mcp__fixture__echo" if mcp else "Write"
    events = result.get("events", [])
    callbacks = (
        result.get("callbacks", [])
        if driver == "prepared"
        else [e for e in events if e.get("event") == "callback"]
    )
    need(
        result.get("returncode") == 0 and result.get("driverWaitCode") == 0,
        "driver actual wait",
    )
    need(
        result.get("allWaited" if driver == "prepared" else "allClosed") is True
        and result.get("children") == 1,
        "native actual wait",
    )
    closes = [
        e
        for e in events
        if e.get("event") == ("native_exit" if driver == "prepared" else "native_close")
    ]
    need(
        len(closes) == 1
        and (closes[0].get("code") is not None or closes[0].get("signal") is not None),
        "exact native close",
    )
    silent = (
        name in ("managed-deny", "selected-user-deny")
        and int(version.rsplit(".", 1)[1]) >= 319
    )
    count = 0 if silent or name in ("cancel", "deadline", "error") else 1
    need(len(callbacks) == count, "exact permission callback count")
    need(
        all(
            e.get("toolName") == tool and e.get("effectBeforePermission") is False
            for e in callbacks
        ),
        "permission before effect",
    )
    allow = name in ("allow", "mcp-allow")
    need(result.get("effect") is allow, "exact controlled effect")
    if mcp:
        need(
            result.get("effectContent") == ("called\n" if allow else None),
            "exact MCP dispatch count and input",
        )
    if driver == "prepared":
        expected = {
            "cancel": "Cancelled",
            "deadline": "TimedOut",
            "error": "ProviderFailed",
        }.get(name, "Completed")
        need(result.get("terminalStatus") == expected, "distinct typed terminal")
        need(
            result.get("sessionCleanup") in ("Clean", "RootCompleted")
            and (
                result.get("sessionCleanup") != "RootCompleted"
                or result.get("sessionCleanupDiagnostic")
                == "swallowtail.claude-agent.sdk.close_root_only_degraded"
            )
            and result.get("turnCleanup") in ("Clean", "NotApplicable")
            and result.get("driverWaitObserved") is True,
            "prepared actual cleanup: "
            + repr(
                {
                    key: result.get(key)
                    for key in ("turnCleanup", "sessionCleanup", "driverWaitObserved")
                }
            ),
        )
        need(
            (result.get("cancellation") == "Requested") is (name == "cancel"),
            "deadline is not cancellation",
        )
        runtime = result.get("runtimeEvents", [])
        need(runtime and runtime[0]["kind"] == "Started", "prepared ordered start")
        need(
            all(a["sequence"] < b["sequence"] for a, b in zip(runtime, runtime[1:])),
            "prepared event order",
        )
        if name not in ("cancel", "deadline", "error"):
            need(
                any(
                    e["kind"].startswith("Activity:") and "Tool" in e["kind"]
                    for e in runtime
                ),
                "prepared tool activity",
            )
            need(
                any(
                    e["kind"] == "OutputDelta"
                    and "continued" in (e.get("content") or "")
                    for e in runtime
                ),
                "prepared continued output",
            )
    if driver in ("shipped-sidecar", "prepared"):
        need(not result.get("failure"), "no unexpected driver failure")
        close = result.get("closeResponse", {})
        need(
            close.get("success") is True
            and close.get("data", {}).get("nativeExitObserved") is True,
            "sidecar close and wait receipt",
        )
        starts = [i for i, e in enumerate(events) if e.get("event") == "turn_started"]
        ends = [i for i, e in enumerate(events) if e.get("event") == "turn_ended"]
        need(len(starts) == 1, "exact turn start")
        if name == "deadline":
            need(
                driver == "prepared"
                and not callbacks
                and not result.get("cancellation"),
                "real prepared deadline only",
            )
            return
        need(len(ends) == 1 and starts[0] < ends[0], "ordered terminal result")
        end = events[ends[0]]
        if name == "error":
            need(
                end.get("isError") is True
                and end.get("apiErrorStatus") == 400
                and end.get("terminalReason") == "api_error",
                "real provider error",
            )
        elif name == "cancel":
            need(
                end.get("isError") is True
                and end.get("terminalReason") == "aborted_streaming",
                "actual interrupted native result",
            )
            if driver == "shipped-sidecar":
                need(
                    any(
                        e.get("type") == "response"
                        and e.get("id") == "cancel"
                        and e.get("success") is True
                        for e in events
                    ),
                    "actual interrupt acknowledgement",
                )
        else:
            need(
                end.get("isError") is False and end.get("stopReason") == "success",
                "successful continued terminal",
            )
            tools = [
                i for i, e in enumerate(events) if e.get("event") == "tool_started"
            ]
            done = [i for i, e in enumerate(events) if e.get("event") == "tool_ended"]
            output = [
                i
                for i, e in enumerate(events)
                if e.get("event") == "output_delta"
                and "continued" in e.get("delta", "")
            ]
            need(
                len(tools) == 1 and len(done) == 1 and output,
                "tool and continued output required",
            )
            need(
                starts[0] < tools[0] < done[0] < output[-1] < ends[0],
                "start/tool/result ordering",
            )
            need(
                events[tools[0]].get("toolName") == tool
                and events[tools[0]].get("toolCallId")
                == events[done[0]].get("toolCallId"),
                "correlated tool activity",
            )
            need(
                events[done[0]].get("isError") is (not allow),
                "tool decision outcome",
            )
    else:
        need(any(e.get("event") == "initialized" for e in events), "SDK initialized")
        results = [e for e in events if e.get("type") == "result"]
        if name == "cancel":
            need(
                result.get("aborted") is True
                and any(e.get("event") == "abort_requested" for e in events),
                "SDK actual cancellation",
            )
        else:
            need(
                not result.get("failure") and len(results) == 1,
                "SDK actual result, not startup error",
            )
            if name == "error":
                need(results[0].get("is_error") is True, "SDK real error result")
            else:
                need(
                    results[0].get("is_error") is False
                    and results[0].get("result") == "continued",
                    "SDK successful continuation",
                )
                need(
                    any(
                        any(
                            b.get("type") == "tool_use" and b.get("name") == "Write"
                            for b in e.get("blocks") or []
                        )
                        for e in events
                    ),
                    "SDK tool activity",
                )


def qualification_plan(scope):
    if scope == CURRENT_SCOPE:
        return json.loads(
            checked((CURRENT / "identity.json").read_bytes(), CURRENT_SHA)
        )
    if scope in ("full", "historical-lifecycle"):
        return json.loads(checked(PLAN.read_bytes(), PLAN_SHA))
    raise ValueError("unknown trusted proof scope")


def boundary_artifact():
    plan = json.loads(checked(BOUNDARY_IDENTITY.read_bytes(), BOUNDARY_IDENTITY_SHA))
    return next(
        row for row in plan["artifacts"] if row["sdk_version"] == BOUNDARY.SDK_VERSION
    )


def qualification_cases(scope, version=None):
    if scope == CURRENT_SCOPE:
        if version == BOUNDARY.SDK_VERSION:
            return []
        return (
            [
                ("prepared", name, False)
                for name in (
                    "allow",
                    "deny",
                    "user-deny",
                    "managed-deny",
                    "error",
                    "mcp-allow",
                    "mcp-deny",
                )
            ]
            + [("prepared", name, True) for name in ("deadline", "cancel", "next-turn")]
            + [("sdk-options", "selected-user-deny", False)]
            + (
                [("prepared", "resume-control", False)]
                if version in RESUME_CONTROLS
                else []
            )
        )
    if scope == "historical-lifecycle":
        return [("prepared", n, True) for n in ("deadline", "cancel", "next-turn")]
    return (
        [("sdk-options", n, False) for n in CASES + ("selected-user-deny",)]
        + [("shipped-sidecar", n, False) for n in CASES]
        + [("prepared", n, False) for n in CASES + ("deadline",)]
    )


def assert_resume_control(result):
    if result.get("driverWaitCode") != 0:
        raise ValueError("resume control driver failed: " + result["driverStderr"])
    resumed = result["resumedTurn"]
    if (
        result.get("terminalStatus") != "Completed"
        or resumed.get("refusal")
        != "swallowtail.claude-agent.sdk.resume_account_mismatch"
    ):
        raise ValueError(
            "owned-key resume must refuse at the prepared first-turn check"
        )
    checkpoints = (result["seedObservation"], result)
    init_before_user = []
    for index, (checkpoint, turn) in enumerate(zip(checkpoints, (result, resumed))):
        events = checkpoint["events"]
        spawns = [event for event in events if event["event"] == "spawn"]
        opens = [
            i
            for i, event in enumerate(events)
            if event.get("command") == "open" and event.get("success") is True
        ]
        frames = [
            i for i, event in enumerate(events) if event["event"] == "native_user_frame"
        ]
        inits = [
            i
            for i, event in enumerate(events)
            if event["event"] == "native_init"
            and event.get("ownedApiKeySource") is True
        ]
        args = spawns[0]["args"] if len(spawns) == 1 else []
        flags = {arg.partition("=")[0] for arg in args}
        stream_flags = set(zip(args, args[1:]))
        resumes = [
            arg
            for arg in args
            if arg.startswith("--resume=") and len(arg) > len("--resume=")
        ]
        if (
            not args
            or len(resumes) != index
            or not {
                ("--input-format", "stream-json"),
                ("--output-format", "stream-json"),
            }
            <= stream_flags
            or flags & {"--allow-account-switch", "--fork-session"}
            or "CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG" in spawns[0]["envKeys"]
            or len(opens) != 1
            or len(frames) != 1
            or len(inits) != 1
            or opens[0] >= frames[0]
            or checkpoint.get("allWaited") is not True
            or checkpoint.get("children") != 1
            or turn.get("driverWaitObserved") is not True
        ):
            raise ValueError("prepared stream-json seed/resume lifecycle")
        init_before_user.append(inits[0] < frames[0])
    requests = result["requests"]
    if any(row.get("phase") not in ("seed", "turn") for row in requests) or not any(
        row.get("phase") == "seed" and row["hasSeed"] and not row["hasPrompt"]
        for row in requests
    ):
        raise ValueError("seed/resume dispatch ordering at owned peer")
    return {
        "classification": "adapter-refused-owned-api-key-on-first-turn",
        "refusal": resumed["refusal"],
        "requests": requests,
        "seedInitBeforeUserFrame": init_before_user[0],
        "resumeInitBeforeUserFrame": init_before_user[1],
        "nativeWaitObserved": True,
        "driverWaitObserved": True,
    }


def assert_current_prepared(result, row):
    events = result["events"]
    spawned = [event["args"] for event in events if event["event"] == "spawn"]
    mcp = result["case"].startswith("mcp-")
    via_initialize = mcp and row["mcp_delivery"] == "initialize"
    if len(spawned) != 1 or ("--await-initialize" in spawned[0]) != via_initialize:
        raise ValueError("exact native initialize gate")
    if mcp:
        # strict-mcp-config is also used on the empty server set. Check the
        # actual server definition rather than the presence of that flag.
        argv_has_peer = any(
            "claude-agent-sdk-trusted-mcp.mjs" in arg for arg in spawned[0]
        )
        if argv_has_peer == via_initialize:
            raise ValueError("exact MCP configuration delivery")
        statuses = [
            status
            for event in events
            if event.get("type") == "response"
            for status in (event.get("data") or {}).get("mcpServerStatus", [])
        ]
        if (
            len(statuses) != 1
            or statuses[0].get("name") != "fixture"
            or statuses[0].get("status") != "connected"
        ):
            raise ValueError("prepared MCP server did not connect")
    successful = [
        event
        for event in events
        if event["event"] == "turn_ended" and event.get("isError") is False
    ]
    for event in successful:
        usage = event.get("usage") or {}
        if not all(
            type(usage.get(key)) is int and usage[key] > 0
            for key in ("inputTokens", "outputTokens")
        ):
            raise ValueError("positive bounded usage from owned endpoint")


def workspace_original_environment():
    environment = {
        key: os.environ.get(key, "")
        for key in ("GITHUB_ACTIONS", "RUNNER_ENVIRONMENT", "GITHUB_WORKFLOW_REF")
    }
    if (
        environment["GITHUB_ACTIONS"] != "true"
        or environment["RUNNER_ENVIRONMENT"] != "github-hosted"
        or not environment["GITHUB_WORKFLOW_REF"].startswith(WORKSPACE_WORKFLOW)
    ):
        raise ValueError(
            "original workspace proof requires the disposable GitHub workflow"
        )
    return environment


def assert_workspace(result, scenario, mode):
    if result.get("returncode") != 0 or result.get("scenario") != scenario:
        raise ValueError("workspace driver failed: " + result.get("driverStderr", ""))
    expected_wrapper = "simulated" if mode == "fake" else "official-0.3.317"
    if result.get("wrapper") != expected_wrapper:
        raise ValueError("unexpected workspace wrapper identity")
    requests = result["workspaceRequests"]
    if mode != "native":
        if requests or result["requests"] or result["native"] != "not_attempted":
            raise ValueError(
                "the stdio simulation must have no native or HTTP activity"
            )
        return
    if not requests:
        raise ValueError("native workspace did not reach the owned endpoint")
    native = result["native"]
    bash = [row for row in native["callbacks"] if row["tool"] == "Bash"]
    exact = (
        len(bash) == 1
        and bash[0]["input"]["command"] == WORKSPACE_COMMAND
        and bash[0]["decision"] == scenario
    )
    selected = scenario in ("allow", "deny")
    observations = {
        "projectInstruction": any(row["instruction"] for row in requests),
        "siblingInstruction": any(row["siblingInstruction"] for row in requests),
        "skillBody": any(row["skillBody"] for row in requests),
        "relativeReference": any(row["reference"] for row in requests),
        "ambientInstructions": sorted(
            {value for row in requests for value in row["ambient"]}
        ),
        "bashReturned": any("workspace-bash" in row["toolResults"] for row in requests),
        "bashError": any(row["bashResultError"] is True for row in requests),
    }
    expected = {
        "projectInstruction": selected,
        "siblingInstruction": scenario == "sibling",
        "skillBody": selected,
        "relativeReference": selected,
        # Linux run 51084524007 observed the parent file whenever the
        # project source was selected, including from the sibling root.
        "ambientInstructions": [] if scenario == "restricted" else ["PARENT"],
        "bashReturned": selected,
        "bashError": scenario == "deny",
    }
    differences = [key for key, value in expected.items() if observations[key] != value]
    if native["skillListed"] != selected:
        differences.append("skillListed")
    if (selected and not exact) or (not selected and bash):
        differences.append("bashApproval")
    if native["effect"] != (scenario == "allow"):
        differences.append("markerEffect")
    target_differences = [key for key in differences if key != "ambientInstructions"]
    if observations["ambientInstructions"]:
        target_differences.append("ambientInstructions")
    native.update(observations, targetDifferences=target_differences)
    if native.get("peerExit") != {"code": 0, "signal": None}:
        raise ValueError("native workspace did not exit cleanly")
    if any(
        row["effectAtRequest"] or row["effectWhilePending"]
        for row in native["callbacks"]
    ):
        raise ValueError("native marker preceded permission")
    if native["effect"] and (scenario != "allow" or not exact):
        raise ValueError("native marker ran without the expected approval")
    if differences:
        raise ValueError(
            "native workspace evidence differs from the frozen receipt: "
            + ", ".join(differences)
        )


def workspace_suite(base, row, node, work, results, failures):
    for mode in ("fake", "wrapper", "native"):
        for scenario in WORKSPACE_CASES:
            receipt = {"mode": mode, "case": scenario}
            try:
                result = case(
                    base,
                    Path(row["sdk"]),
                    Path(row["native"]),
                    node,
                    scenario,
                    workspace_mode=mode,
                )
                for key in ("wrapper", "discovery", "native", "workspaceRequests"):
                    if key in result:
                        receipt[key] = result[key]
                assert_workspace(result, scenario, mode)
            except (OSError, RuntimeError, ValueError, KeyError) as error:
                failures.append(("0.3.317", mode, scenario, str(error)[:4096]))
            results["workspace"]["cases"].append(receipt)
            results["failures"] = failures
            (work / "result.json").write_text(json.dumps(results, indent=2) + "\n")
            if mode == "native" and isinstance(receipt.get("native"), dict):
                print(
                    "Workspace native "
                    + scenario
                    + ": "
                    + json.dumps(receipt["native"]),
                    flush=True,
                )
        if failures:
            # Preserve the previous prepared-lifecycle checks and their results.
            # A failed workspace mode still blocks later workspace modes.
            return


def boundary_originals(manifest, results, failures, work):
    """The target pair stays separate from the 0.3.317 workspace control."""
    rows = [
        row for row in manifest["tuples"] if row["sdk_version"] == BOUNDARY.SDK_VERSION
    ]
    if len(rows) != 1:
        raise ValueError("exact trusted boundary pair is missing")
    row = rows[0]
    results["boundary"] = {
        "sdkVersion": row["sdk_version"],
        "nativeVersion": row["native_version"],
        "identitySha256": BOUNDARY_IDENTITY_SHA,
        "wrapperTarballSha256": row["wrapper_tarball_sha256"],
        "nativeSha256": row["binary_sha256"],
        "cases": [],
    }

    def save():
        results["failures"] = failures
        (work / "result.json").write_text(json.dumps(results, indent=2) + "\n")

    BOUNDARY.suite(
        case,
        Path(row["root"]),
        row,
        Path(manifest["nodePath"]),
        results,
        failures,
        save,
    )


def lease_originals(manifest, results, failures, work):
    row = next(row for row in manifest["tuples"] if row["sdk_version"] == LEASE.VERSION)
    results["lease"] = {
        "sdkVersion": row["sdk_version"],
        "nativeVersion": row["native_version"],
        "identitySha256": BOUNDARY_IDENTITY_SHA,
        "wrapperTarballSha256": row["wrapper_tarball_sha256"],
        "nativeSha256": row["binary_sha256"],
        "cases": [],
    }
    for mode in ("fake", "native"):
        try:
            receipt = LEASE.run(
                case, Path(row["root"]), row, Path(manifest["nodePath"]), mode
            )
        except (OSError, RuntimeError, ValueError) as error:
            receipt = {"mode": mode, "failure": str(error)[:4096]}
        results["lease"]["cases"].append(receipt)
        if "failure" in receipt:
            failures.append(
                (LEASE.VERSION, "lease-" + mode, "lease", receipt["failure"])
            )
        results["failures"] = failures
        (work / "result.json").write_text(json.dumps(results, indent=2) + "\n")
        print("Leased checkout " + mode + ": " + json.dumps(receipt), flush=True)
        if "failure" in receipt:
            break


def turn_isolation_originals(manifest, results, failures, work):
    row = next(
        row
        for row in manifest["tuples"]
        if row["sdk_version"] == TURN_ISOLATION.VERSION
    )
    results["turnIsolation"] = {
        "sdkVersion": row["sdk_version"],
        "nativeVersion": row["native_version"],
        "identitySha256": BOUNDARY_IDENTITY_SHA,
        "wrapperTarballSha256": row["wrapper_tarball_sha256"],
        "nativeSha256": row["binary_sha256"],
        "cases": [],
    }
    for progress, mode in (
        (False, "fake"),
        (False, "native"),
        (True, "fake"),
        (True, "native"),
    ):
        experiment = "turn-progress" if progress else "turn-isolation"
        try:
            receipt = TURN_ISOLATION.run(
                case,
                Path(row["root"]),
                row,
                Path(manifest["nodePath"]),
                mode,
                progress=progress,
            )
        except (OSError, RuntimeError, ValueError) as error:
            receipt = {"mode": mode, "failure": str(error)[:4096]}
        results["turnIsolation"]["cases"].append(receipt)
        if "failure" in receipt:
            failures.append(
                (
                    TURN_ISOLATION.VERSION,
                    experiment + "-" + mode,
                    experiment,
                    receipt["failure"],
                )
            )
        results["failures"] = failures
        (work / "result.json").write_text(json.dumps(results, indent=2) + "\n")
        print(experiment + " " + mode + ": " + json.dumps(receipt), flush=True)
        if "failure" in receipt:
            break


def prompt_provenance_originals(manifest, results, failures, work):
    row = next(
        row
        for row in manifest["tuples"]
        if row["sdk_version"] == PROMPT_PROVENANCE.VERSION
    )
    results["promptProvenance"] = {
        "sdkVersion": row["sdk_version"],
        "nativeVersion": row["native_version"],
        "identitySha256": BOUNDARY_IDENTITY_SHA,
        "wrapperTarballSha256": row["wrapper_tarball_sha256"],
        "nativeSha256": row["binary_sha256"],
        "cases": [],
    }
    for mode in ("fake", "native"):
        try:
            receipt = PROMPT_PROVENANCE.run(
                case,
                Path(row["root"]),
                row,
                Path(manifest["nodePath"]),
                mode,
            )
        except (OSError, RuntimeError, ValueError) as error:
            receipt = {"mode": mode, "failure": str(error)[:4096]}
        results["promptProvenance"]["cases"].append(receipt)
        if "failure" in receipt:
            failures.append(
                (
                    PROMPT_PROVENANCE.VERSION,
                    "prompt-provenance-" + mode,
                    "prompt-provenance",
                    receipt["failure"],
                )
            )
        results["failures"] = failures
        (work / "result.json").write_text(json.dumps(results, indent=2) + "\n")
        print("Prompt provenance " + mode + ": " + json.dumps(receipt), flush=True)
        if "failure" in receipt:
            break


def draft_originals(manifest, results, failures, work):
    row = next(
        row for row in manifest["tuples"] if row["sdk_version"] == DRAFT.SDK_VERSION
    )
    results["draft"] = {
        "sdkVersion": row["sdk_version"],
        "nativeVersion": row["native_version"],
        "identitySha256": BOUNDARY_IDENTITY_SHA,
        "wrapperTarballSha256": row["wrapper_tarball_sha256"],
        "nativeSha256": row["binary_sha256"],
        "cases": [],
    }
    for scenario in DRAFT.CASES:
        receipt = {"case": scenario}
        try:
            receipt = case(
                Path(row["root"]),
                Path(row["sdk"]),
                Path(row["native"]),
                Path(manifest["nodePath"]),
                scenario,
                version=DRAFT.SDK_VERSION,
                draft_mode="native",
            )
            DRAFT.assert_receipt(receipt, scenario, "native")
        except (
            OSError,
            RuntimeError,
            ValueError,
            KeyError,
            subprocess.SubprocessError,
        ) as error:
            receipt["expectationFailure"] = str(error)[:4096]
            failures.append(
                (
                    DRAFT.SDK_VERSION,
                    "draft-native",
                    scenario,
                    receipt["expectationFailure"],
                )
            )
        results["draft"]["cases"].append(receipt)
        results["failures"] = failures
        (work / "result.json").write_text(json.dumps(results, indent=2) + "\n")
        print(
            "Trusted draft "
            + scenario
            + ": "
            + receipt.get("expectationFailure", "case assertions passed"),
            flush=True,
        )

    def assert_projection(receipt, scenario, mode):
        PROJECTION.assert_receipt(receipt, scenario, mode, REGISTERED)

    for key, mode, scenarios, evaluate in (
        ("preparedDraft", "prepared", DRAFT.PREPARED_CASES, DRAFT.assert_prepared),
        ("registeredDraft", "registered", REGISTERED.CASES, REGISTERED.assert_receipt),
        ("registeredProjection", "registered", PROJECTION.CASES, assert_projection),
    ):
        proof = results[key] = {
            **{key: value for key, value in results["draft"].items() if key != "cases"},
            "cases": [],
        }
        for scenario in scenarios:
            receipt = {"case": scenario}
            try:
                receipt = case(
                    Path(row["root"]),
                    Path(row["sdk"]),
                    Path(row["native"]),
                    Path(manifest["nodePath"]),
                    scenario,
                    version=DRAFT.SDK_VERSION,
                    draft_mode=f"{mode}-native",
                    prepared=True,
                )
                evaluate(receipt, scenario, "native")
            except (
                OSError,
                RuntimeError,
                ValueError,
                KeyError,
                subprocess.SubprocessError,
            ) as error:
                receipt["expectationFailure"] = str(error)[:4096]
                failures.append(
                    (
                        DRAFT.SDK_VERSION,
                        f"{mode}-draft",
                        scenario,
                        receipt["expectationFailure"],
                    )
                )
            retained = receipt
            if mode == "registered":
                # The collector already retains each case observation. Keep
                # full per-case request evidence there and a bounded index in
                # the shared result, which has the same 1 MiB file limit.
                retained = {"case": scenario, **REGISTERED.summary(receipt)}
                if key == "registeredProjection":
                    retained.update(
                        terminal=receipt.get("terminalStatus"),
                        finalEffects=receipt.get("finalEffects"),
                        projectedFiles=list(
                            receipt.get("projection", {}).get("entries", {})
                        ),
                    )
                observation = (
                    Path(row["root"])
                    / f"draft-registered-native-{scenario}"
                    / "observation.json"
                )
                if observation.parent.is_dir():
                    detail = (
                        json.dumps(receipt, separators=(",", ":")) + "\n"
                    ).encode()
                    if len(detail) <= 1048576:
                        observation.write_bytes(detail)
                        retained["observation"] = str(observation.relative_to(work))
                    else:
                        receipt["expectationFailure"] = (
                            "registered detail exceeds the evidence file bound"
                        )
                        failures.append(
                            (
                                DRAFT.SDK_VERSION,
                                f"{mode}-draft",
                                scenario,
                                receipt["expectationFailure"],
                            )
                        )
                if "expectationFailure" in receipt:
                    retained["expectationFailure"] = receipt["expectationFailure"]
            proof["cases"].append(retained)
            results["failures"] = failures
            (work / "result.json").write_text(json.dumps(results, indent=2) + "\n")
            print(
                f"{key} {scenario}: {receipt.get('expectationFailure', 'case assertions passed')}",
                flush=True,
            )
            if mode == "registered":
                print(
                    "Registered observations: "
                    + json.dumps(REGISTERED.summary(receipt)),
                    flush=True,
                )


def policy_originals(manifest, results, failures, work):
    row = next(
        row for row in manifest["tuples"] if row["sdk_version"] == POLICY.VERSION
    )
    proof = results["effectivePolicy"] = {
        "sdkVersion": row["sdk_version"],
        "nativeVersion": row["native_version"],
        "identitySha256": BOUNDARY_IDENTITY_SHA,
        "wrapperTarballSha256": row["wrapper_tarball_sha256"],
        "nativeSha256": row["binary_sha256"],
        "cases": [],
    }
    for scenario in POLICY.CASES:
        receipt, failure = {}, None
        try:
            receipt = POLICY.run(
                sys.modules[__name__],
                Path(row["root"]),
                row,
                Path(manifest["nodePath"]),
                scenario,
                "native",
            )
            POLICY.assert_receipt(receipt, scenario, "native")
        except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
            failure = str(error)[:4096]
            failures.append((POLICY.VERSION, "effective-policy", scenario, failure))
        retained = {"case": scenario, **POLICY.summary(receipt)}
        detail = Path(row["root"]) / f"policy-native-{scenario}" / "observation.json"
        if detail.parent.is_dir():
            detail.write_text(json.dumps(receipt, separators=(",", ":")) + "\n")
            retained["observation"] = str(detail.relative_to(work))
        if failure:
            retained["expectationFailure"] = failure
        proof["cases"].append(retained)
        results["failures"] = failures
        (work / "result.json").write_text(json.dumps(results, indent=2) + "\n")
        print("Effective policy: " + json.dumps(retained), flush=True)


def originals(work, inside=False):
    if os.environ.get("GITHUB_ACTIONS") != "true":
        raise ValueError("originals run only on disposable GitHub runners")
    target = (
        "darwin-arm64"
        if platform.system() == "Darwin" and platform.machine() == "arm64"
        else "linux-x64"
    )
    scope = os.environ.get("SDK240_TRUSTED_SCOPE", "full")
    workspace_environment = (
        workspace_original_environment() if scope == CURRENT_SCOPE else {}
    )
    if target == "linux-x64" and not inside:
        command = [
            "docker",
            "run",
            "--rm",
            "--network=none",
            "--memory=2g",
            "--cpus=2",
            "--pids-limit=128",
            "--ulimit",
            "nofile=256:256",
            "--ulimit",
            "fsize=1048576:1048576",
            "-e",
            "GITHUB_ACTIONS=true",
            *(
                item
                for key in workspace_environment
                if key != "GITHUB_ACTIONS"
                for item in ("-e", key)
            ),
            "-e",
            "SDK240_TRUSTED_SCOPE=" + scope,
            "-e",
            "SDK240_PREPARED_DRIVER=" + default_prepared_driver(),
            "-e",
            "SDK240_REGISTERED_COURIER=" + os.environ["SDK240_REGISTERED_COURIER"],
            "-e",
            "GITHUB_SHA=" + os.environ["GITHUB_SHA"],
            "-v",
            str(ROOT) + ":" + str(ROOT) + ":ro",
            "-v",
            str(work) + ":" + str(work),
            "python:3.12-trixie",
            "python3",
            "-B",
            str(Path(__file__).resolve()),
            "--inside",
            "--work",
            str(work),
        ]
        # Frozen provisioning occurs before the network-none container starts.
        prepare(work, target, scope)
        return subprocess.run(command, timeout=1100, check=True).returncode
    if not inside:
        prepare(work, target, scope)
    manifest = json.loads((work / "inputs.json").read_text())
    results = {
        "schema": "sdk240.trusted-original.v1",
        "scope": scope,
        "platform": target,
        "os": platform.platform(),
        "node": manifest["node"],
        "source": os.environ.get("GITHUB_SHA"),
        "checkout": manifest["checkout"],
        "identitySha256": manifest["identitySha256"],
        "cases": [],
    }
    failures = []
    if scope == CURRENT_SCOPE:
        if target == "linux-x64" and os.listdir("/sys/class/net") != ["lo"]:
            raise ValueError("original workspace proof requires network-none")
        draft_originals(manifest, results, failures, work)
        policy_originals(manifest, results, failures, work)
        row = manifest["workspaceTuple"]
        results["workspace"] = {
            "sdkVersion": row["sdk_version"],
            "nativeVersion": row["native_version"],
            "planSha256": PLAN_SHA,
            "nativeSha256": row["binary_sha256"],
            "cases": [],
        }
        workspace_suite(
            Path(row["root"]), row, Path(manifest["nodePath"]), work, results, failures
        )
        boundary_originals(manifest, results, failures, work)
        lease_originals(manifest, results, failures, work)
        turn_isolation_originals(manifest, results, failures, work)
        prompt_provenance_originals(manifest, results, failures, work)
    for row in manifest["tuples"]:
        version = row["sdk_version"]
        for driver, name, lifecycle in qualification_cases(scope, version):
            result = {"case": name, "lifecycle": lifecycle}
            try:
                result = case(
                    Path(row["root"]),
                    Path(row["sdk"]),
                    Path(row["native"]),
                    Path(manifest["nodePath"]),
                    name,
                    sidecar=driver == "shipped-sidecar",
                    prepared=driver == "prepared",
                    version=version,
                    lifecycle=lifecycle,
                )
                if name == "resume-control":
                    # Retain peer observations even when the control fails.
                    result["resumeControl"] = {"requests": result["requests"]}
                    result["resumeControl"] = assert_resume_control(result)
                else:
                    assert_case(result, version, driver)
                    if scope == CURRENT_SCOPE and driver == "prepared":
                        assert_current_prepared(result, row)
            except (OSError, RuntimeError, ValueError) as error:
                failures.append((version, driver, name, str(error)[:4096]))
            result.update(
                driver=driver,
                sdkVersion=version,
                nativeSha256=row["binary_sha256"],
            )
            if scope == CURRENT_SCOPE:
                # Per-case transcripts are collected separately by the workflow.
                # Keep this index comfortably inside its one MiB file bound.
                result = {
                    key: result[key]
                    for key in (
                        "driver",
                        "sdkVersion",
                        "nativeSha256",
                        "case",
                        "lifecycle",
                        "driverWaitCode",
                        "children",
                        "terminalStatus",
                        "cancellation",
                        "allWaited",
                        "allClosed",
                        "sessionCleanup",
                        "sessionCleanupDiagnostic",
                        "driverWaitObserved",
                        "effect",
                        "resumeControl",
                    )
                    if key in result
                }
            results["cases"].append(result)
            results["failures"] = failures
            (work / "result.json").write_text(json.dumps(results, indent=2) + "\n")
    results["failures"] = failures
    (work / "result.json").write_text(json.dumps(results, indent=2) + "\n")
    if failures:
        raise RuntimeError(str(failures))
    return 0


def prepare(work, target, scope):
    (work / "metadata.json").write_text(
        json.dumps(
            {
                "system": platform.system(),
                "machine": platform.machine(),
                "platform": platform.platform(),
                "imageOS": os.environ.get("ImageOS"),
                "imageVersion": os.environ.get("ImageVersion"),
                "source": os.environ.get("GITHUB_SHA"),
            },
            indent=2,
        )
    )
    plan = qualification_plan(scope)
    checkout = subprocess.check_output(
        ["git", "-C", str(ROOT), "rev-parse", "HEAD"], text=True
    ).strip()
    node, node_row = provision_node(work, target)
    rows = []
    workspace_row = None
    artifacts = plan["artifacts"]
    if scope == CURRENT_SCOPE:
        historical = qualification_plan("full")
        artifacts = [historical["artifacts"][0], boundary_artifact(), *artifacts]
    for row in artifacts:
        base = work / row["sdk_version"]
        base.mkdir()
        sdk, native = provision(base, target, row)
        receipt = {
            **row,
            "root": str(base),
            "sdk": str(sdk),
            "native": str(native),
            "binary_sha256": row["platforms"][target]["binary_sha256"],
        }
        if scope == CURRENT_SCOPE and row["sdk_version"] == "0.3.317":
            workspace_row = receipt
        else:
            rows.append(receipt)
    (work / "inputs.json").write_text(
        json.dumps(
            {
                "checkout": checkout,
                "identitySha256": CURRENT_SHA if scope == CURRENT_SCOPE else PLAN_SHA,
                "nodePath": str(node),
                "node": node_row,
                "tuples": rows,
                **({"workspaceTuple": workspace_row} if workspace_row else {}),
            },
            indent=2,
        )
    )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--inside", action="store_true")
    parser.add_argument("--work", type=Path)
    args = parser.parse_args()
    if args.inside or os.environ.get("SDK240_TRUSTED_ORIGINAL") == "1":
        work = args.work or Path(os.environ["SDK240_TRUSTED_WORK"])
        return originals(work.resolve(), args.inside)
    # The owned suites share no state, so run them side by side.
    suites = [
        subprocess.Popen(
            [
                "python3",
                "-B",
                str(ROOT / f"scripts/tests/claude-agent-sdk-trusted-{name}.py"),
            ]
        )
        for name in (
            "native",
            "boundary",
            "lease",
            "turn-isolation",
            "prompt-provenance",
            "draft",
            "policy",
        )
    ]
    codes = [process.wait() for process in suites]
    return 1 if any(codes) else 0


if __name__ == "__main__":
    raise SystemExit(main())
