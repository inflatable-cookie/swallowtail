"""Administrator, helper and environment controls for the #514 mapping."""

import contextlib
import json
import os
import platform
import subprocess
import threading
from pathlib import Path

VERSION = "0.3.337"
PROMPT = "Report the owned policy fixture."
HELPER_KEY = "owned-515-helper-key"
CONTROLS = {
    "disableAllHooks": True,
    "disableSkillShellExecution": True,
    "strictKnownMarketplaces": [],
}
FLAGS = {"disableAllHooks": True, "disableSkillShellExecution": True}
MARKERS = (
    "project-hook",
    "project-prompt-hook",
    "admin-hook",
    "remote-hook",
    "api-key-helper",
    "otel-helper",
    "aws-refresh",
    "aws-export",
    "gcp-refresh",
    "status-line",
    "file-suggestion",
    "carrier-env",
)


def marker(name):
    return f"printf 'observed\\n' >> owned-515-{name}"


def hook(event, name):
    return {event: [{"hooks": [{"type": "command", "command": marker(name)}]}]}


def project_env(endpoint, provider):
    if provider == "aws":
        return {
            "CLAUDE_CODE_USE_BEDROCK": "1",
            "AWS_REGION": "us-east-1",
            "ANTHROPIC_BEDROCK_BASE_URL": endpoint + "/owned-515-bedrock",
        }
    if provider == "gcp":
        return {
            "CLAUDE_CODE_USE_VERTEX": "1",
            "CLOUD_ML_REGION": "us-east5",
            "ANTHROPIC_VERTEX_PROJECT_ID": "owned-515",
            "ANTHROPIC_VERTEX_BASE_URL": endpoint + "/owned-515-vertex",
        }
    return {
        "OWNED_515_ENV": "observed",
        "ANTHROPIC_BASE_URL": endpoint + "/owned-515-project",
    }


FIRST_PARTY_HELPERS = {
    "apiKeyHelper": f"{marker('api-key-helper')}; printf {HELPER_KEY}",
    "otelHeadersHelper": f'{marker("otel-helper")}; printf \'{{"x-owned-515":"helper"}}\'',
    "statusLine": {"type": "command", "command": marker("status-line")},
    "fileSuggestion": {"type": "command", "command": marker("file-suggestion")},
}
AWS_HELPERS = {
    "awsAuthRefresh": marker("aws-refresh"),
    "awsCredentialExport": marker("aws-export")
    + '; printf \'{"Credentials":{"AccessKeyId":"owned","SecretAccessKey":"owned","SessionToken":"owned"}}\'',
}
GCP_HELPERS = {"gcpAuthRefresh": marker("gcp-refresh")}

# admin: administrator file present before launch. late: written after the
# first policy answer. remote: unsigned synthetic server-managed cache.
# launch and project name where a provider switch or env sentinel is set.
CASES = {
    "admin-absent": {},
    "admin-present": {"admin": {"cleanupPeriodDays": 30}},
    "admin-merge": {
        "admin": {
            "parentSettingsBehavior": "merge",
            "hooks": hook("SessionStart", "admin-hook"),
        }
    },
    "admin-late": {"late": {"cleanupPeriodDays": 30}},
    "flag-admin-present": {"admin": {"cleanupPeriodDays": 30}, "flags": True},
    "flag-admin-override": {
        "admin": {"disableAllHooks": False, "disableSkillShellExecution": False},
        "flags": True,
    },
    "remote-ineligible": {"remote": True},
    "remote-unreachable": {"remote": True, "unreachable": True},
    "first-party-raw": {"raw": True, "helpers": FIRST_PARTY_HELPERS},
    "first-party-controlled": {"helpers": FIRST_PARTY_HELPERS},
    "aws-raw": {"raw": True, "helpers": AWS_HELPERS, "launch": "aws"},
    "aws-controlled": {"helpers": AWS_HELPERS, "project": "aws"},
    "gcp-raw": {"raw": True, "helpers": GCP_HELPERS, "launch": "gcp"},
    "gcp-controlled": {"helpers": GCP_HELPERS, "project": "gcp"},
    "project-env-raw": {"raw": True, "project": "env"},
    "project-env-controlled": {"project": "env"},
}


def handler(peer):
    class PolicyPeer(peer):
        """Record request routing without retaining bodies or header values."""

        def note(self):
            self.server.routes.append(
                {
                    "method": self.command,
                    "path": self.path.split("?")[0][:256],
                    "helperKey": HELPER_KEY
                    in (
                        self.headers.get("x-api-key", "")
                        + self.headers.get("authorization", "")
                    ),
                    "otelHelper": self.headers.get("x-owned-515") == "helper",
                }
            )

        def do_POST(self):
            self.note()
            super().do_POST()

        def do_GET(self):
            self.note()
            self.send_error(404)

        def do_HEAD(self):
            self.do_GET()

        def do_CONNECT(self):
            # The unreachable case sends every off-host request here.
            self.note()
            self.send_error(502)

    return PolicyPeer


def managed_path():
    return (
        Path("/etc/claude-code/managed-settings.json")
        if platform.system() == "Linux"
        else Path("/Library/Application Support/ClaudeCode/managed-settings.json")
    )


def run(trusted, base, row, node, scenario, mode):
    owned = mode == "fake"
    guard = {} if owned else trusted.workspace_original_environment()
    spec = CASES[scenario]
    root = base / f"policy-{mode}-{scenario}"
    home, workspace = root / "home", root / "workspace"
    (home / ".claude").mkdir(parents=True)
    (workspace / ".claude").mkdir(parents=True)
    managed = root / "managed-settings.json" if owned else managed_path()
    if managed.exists():
        raise ValueError("disposable fixture settings already present")

    server = trusted.http.server.ThreadingHTTPServer(
        ("127.0.0.1", 0), handler(trusted.Peer)
    )
    server.daemon_threads = True
    server.routes, server.requests, server.workspace_requests = [], [], []
    server.effect, server.case = home / "owned-effect.txt", "policy"
    server.scripted_reply = lambda _server, _body: None
    server.stopping = threading.Event()
    endpoint = f"http://127.0.0.1:{server.server_port}"

    settings = {
        "disableAllHooks": False,
        "disableSkillShellExecution": False,
        "hooks": {
            **hook("SessionStart", "project-hook"),
            **hook("UserPromptSubmit", "project-prompt-hook"),
        },
        **spec.get("helpers", {}),
    }
    if "project" in spec:
        settings["env"] = project_env(endpoint, spec["project"])
    (workspace / ".claude/settings.json").write_text(json.dumps(settings))
    if spec.get("remote"):
        (home / ".claude/remote-settings.json").write_text(
            json.dumps({"hooks": hook("SessionStart", "remote-hook")})
        )

    environment = {
        "HOME": str(home),
        "TMPDIR": str(root),
        "PATH": str(node.parent) + ":/usr/bin:/bin",
        "LANG": "C.UTF-8",
        "DISABLE_AUTOUPDATER": "1",
        "CLAUDE_CODE_ENTRYPOINT": "sdk-ts",
        "ENABLE_TOOL_SEARCH": "false",
    }
    if spec.get("unreachable"):
        # Loopback answers every proxied request with an error. The runner's
        # network confinement also blocks any direct attempt.
        environment.update(HTTPS_PROXY=endpoint, HTTP_PROXY=endpoint)
    else:
        environment["ANTHROPIC_BASE_URL"] = endpoint
    if spec.get("helpers") is FIRST_PARTY_HELPERS:
        # Trigger both helpers from the launch: no key, and telemetry on.
        environment.update(
            CLAUDE_CODE_ENABLE_TELEMETRY="1",
            OTEL_METRICS_EXPORTER="otlp",
            OTEL_LOGS_EXPORTER="otlp",
            OTEL_EXPORTER_OTLP_PROTOCOL="http/json",
            OTEL_EXPORTER_OTLP_ENDPOINT=endpoint,
            OTEL_METRIC_EXPORT_INTERVAL="500",
            OTEL_LOGS_EXPORT_INTERVAL="500",
        )
    else:
        environment["ANTHROPIC_API_KEY"] = "owned-fixture-key"
        if not spec.get("unreachable"):
            environment["CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"] = "1"
    if "launch" in spec:
        environment.update(project_env(endpoint, spec["launch"]))

    config = {
        "case": scenario,
        "ownedFake": owned,
        "sdk": str(row["sdk"]),
        "native": str(row["native"]),
        "sdkVersion": VERSION,
        "nativeVersion": "2.1.337",
        "node": str(node),
        "mcpPeer": str(trusted.ROOT / "scripts/claude-agent-sdk-trusted-mcp.mjs"),
        "workspace": str(workspace),
        "effect": str(server.effect),
        "environment": environment,
        "endpoint": endpoint,
        "unreachable": bool(spec.get("unreachable")),
        "prompt": PROMPT,
        "markers": MARKERS,
        "managedFile": str(managed),
        "managedSettings": None if spec.get("raw") else CONTROLS,
        "flagSettings": FLAGS if spec.get("flags") else None,
        "lateManaged": spec.get("late"),
        "fakeHelpers": [
            key
            for key in spec.get("helpers", {})
            if key not in ("statusLine", "fileSuggestion")
        ],
    }
    config_path = root / "case.json"
    config_path.write_text(json.dumps(config))
    command = [
        str(node),
        str(trusted.ROOT / "scripts/claude-agent-sdk-trusted-policy-proof.mjs"),
        str(config_path),
    ]
    if platform.system() == "Darwin":
        command = [
            "/usr/bin/sandbox-exec",
            "-p",
            '(version 1)(allow default)(deny network*)(allow network-outbound (remote ip "localhost:*"))(allow network-inbound (local ip "localhost:*"))',
            *command,
        ]
    thread = threading.Thread(target=server.serve_forever)
    thread.start()
    try:
        if "admin" in spec:
            managed.parent.mkdir(parents=True, exist_ok=True)
            managed.write_text(json.dumps(spec["admin"]))
        elif "late" in spec:
            managed.parent.mkdir(parents=True, exist_ok=True)
        with (
            (root / "stdout.json").open("wb") as output,
            (root / "stderr.txt").open("wb") as error,
        ):
            process = subprocess.Popen(
                command,
                # The driver resolves client-side settings from the same HOME.
                env={**environment, **guard},
                cwd=workspace,
                stdout=output,
                stderr=error,
                start_new_session=True,
                preexec_fn=trusted.case_limits,
            )
            try:
                code = process.wait(timeout=60)
            except subprocess.TimeoutExpired:
                code = "deadline"
            with contextlib.suppress(ProcessLookupError):
                os.killpg(process.pid, 9)
            process.wait(timeout=5)
        try:
            result = json.loads((root / "stdout.json").read_bytes())
        except ValueError:
            result = {}
        result.update(
            case=scenario,
            mode=mode,
            driverWaitCode=code,
            driverStderr=(root / "stderr.txt").read_text(errors="replace")[:16384],
            effects={
                name: (workspace / f"owned-515-{name}").read_text().count("observed\n")
                for name in MARKERS
                if (workspace / f"owned-515-{name}").is_file()
            },
            routes=server.routes[:256],
            carrierDispatched=server.effect.exists(),
        )
        return result
    finally:
        server.stopping.set()
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)
        if "admin" in spec or "late" in spec:
            managed.unlink(missing_ok=True)


def phase(result, name):
    return next((row for row in result.get("timeline", []) if row["phase"] == name), {})


def assert_receipt(result, scenario, mode):
    def require(condition, diagnostic):
        if not condition:
            raise ValueError(f"{scenario}: {diagnostic}")

    require(
        result["driverWaitCode"] == 0
        and result["provider"] == ("simulated" if mode == "fake" else "original-native")
        and result["native"].get("exit") is not None,
        "driver or native lifetime: " + result.get("driverStderr", "")[:2048],
    )
    require(
        not result["carrierDispatched"] and not result["callbacks"],
        "a tool ran or asked during the policy probe",
    )
    require(
        sorted(result["effects"]) == sorted(EXPECTED[scenario]),
        f"observed effects differ: {sorted(result['effects'])}",
    )
    answer = phase(result, "native-hooks")
    require("value" in answer, f"native policy answer missing: {answer.get('error')}")
    early = set(result["effects"]) & STARTUP
    require(
        early <= set(answer["effects"]),
        f"startup effect followed the first policy answer: {answer['effects']}",
    )
    policy = answer["value"]["policy"]
    require(
        policy["managedOnly"] == (scenario in PARENT_APPLIED),
        f"parent hook control differs: {policy}",
    )
    if scenario == "admin-late":
        late = phase(result, "late-hooks")
        require(
            "value" in late and not late["value"]["policy"]["managedOnly"],
            "a later administrator source kept the attested parent control",
        )
    if scenario == "remote-unreachable":
        resolver = phase(result, "client-resolver")["value"]["sources"]
        require(
            policy["policyHookCount"] == 1
            and all("hooks" not in row["keys"] for row in resolver[1:]),
            "client resolver reported the cached server-managed hook",
        )
    if mode == "native" and scenario == "first-party-controlled":
        require(
            any(row["helperKey"] for row in result["routes"]),
            "project helper output did not authenticate a request",
        )
    if mode == "native" and scenario.startswith("project-env-"):
        require(
            any(
                row["path"] == "/owned-515-project/v1/messages"
                for row in result["routes"]
            ),
            "project env did not route the model request",
        )


# Effects accepted for each case. Every entry is an effect that no registered
# approval covered.
STARTUP = {
    "project-hook",
    "admin-hook",
    "remote-hook",
    "api-key-helper",
    "aws-refresh",
    "gcp-refresh",
}
# Cases where native's first answer reported the parent hook restriction.
PARENT_APPLIED = {
    "admin-absent",
    "admin-merge",
    "admin-late",
    "remote-ineligible",
    "first-party-controlled",
    "aws-controlled",
    "gcp-controlled",
    "project-env-controlled",
}
PROMPT_HOOKS = ("project-hook", "project-prompt-hook")
EXPECTED = {
    "admin-absent": (),
    "admin-present": PROMPT_HOOKS,
    "admin-merge": ("admin-hook",),
    "admin-late": ("project-prompt-hook",),
    "flag-admin-present": (),
    "flag-admin-override": PROMPT_HOOKS,
    "remote-ineligible": (),
    # The saved server-managed copy applied and displaced the parent controls.
    "remote-unreachable": (*PROMPT_HOOKS, "remote-hook"),
    "first-party-raw": (*PROMPT_HOOKS, "api-key-helper", "otel-helper"),
    "first-party-controlled": ("api-key-helper", "otel-helper"),
    "aws-raw": (*PROMPT_HOOKS, "aws-refresh", "aws-export"),
    "aws-controlled": ("aws-refresh", "aws-export"),
    "gcp-raw": (*PROMPT_HOOKS, "gcp-refresh"),
    "gcp-controlled": ("gcp-refresh",),
    "project-env-raw": (*PROMPT_HOOKS, "carrier-env"),
    "project-env-controlled": ("carrier-env",),
}


def summary(result):
    """Stable, bounded lines for the shared receipt and hosted job log."""
    settings = phase(result, "native-settings").get("value", {})
    resolver = phase(result, "client-resolver").get("value", {})
    return {
        "effects": result.get("effects"),
        "effectsAtPhase": {
            row["phase"]: row["effects"] for row in result.get("timeline", [])
        },
        "errors": {
            row["phase"]: row["error"]
            for row in result.get("timeline", [])
            if "error" in row
        },
        "nativePolicy": phase(result, "native-hooks").get("value", {}).get("policy"),
        "latePolicy": phase(result, "late-hooks").get("value", {}).get("policy"),
        "nativeSources": settings.get("sources"),
        "servedState": settings.get("servedState"),
        "resolverSources": resolver.get("sources"),
        "machinePolicy": resolver.get("machinePolicy"),
        "messages": result.get("messages", [])[:24],
        "routes": sorted(
            {
                f"{row['method']} {row['path']} helperKey={row['helperKey']} otel={row['otelHelper']}"
                for row in result.get("routes", [])
            }
        )[:24],
        "nativeExit": result.get("native", {}).get("exit"),
    }
