"""Run the OpenCode HTTP proof against the pinned macOS arm64 executable."""

import base64
import contextlib
import hashlib
import http.client
import http.server
import json
import os
import platform
import signal
import socket
import subprocess
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

FIXTURES = Path("crates/swallowtail-adapter-opencode/tests/fixtures")
QUALIFIED_VERSIONS = ("2.4.5", "2.4.6")
PASSWORD = "swallowtail-fixture-only"
AUTHORIZATION = "Basic " + base64.b64encode(f"opencode:{PASSWORD}".encode()).decode()
QUESTIONS = [
    {
        "header": "Colour",
        "question": "Pick a colour",
        "options": [{"label": name, "description": name} for name in ("Red", "Blue")],
    },
    {
        "header": "Shapes",
        "question": "Pick shapes",
        "multiple": True,
        "options": [
            {"label": name, "description": name} for name in ("Circle", "Square")
        ],
    },
]
USAGE = {"prompt_tokens": 13, "completion_tokens": 5, "total_tokens": 18}
# The shipped test must run within TEST_TIMEOUT_SECONDS once compiled. Compiling
# (including waiting on the package-cache lock held by another build) is a
# separate step with its own budget so lock contention cannot look like a proof
# failure.
BUILD_TIMEOUT_SECONDS = 1800
TEST_TIMEOUT_SECONDS = 240
FILTER = "http_v2::shipped_test::prepared_route_on_exact_binary"
OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass


class Model(Handler):
    def do_POST(self):
        assert self.path == "/v1/chat/completions"
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert body["model"] == "fixture-model"
        assert body["stream"] and body["stream_options"]["include_usage"]
        messages = body["messages"]
        user = next(
            message["content"]
            for message in reversed(messages)
            if message["role"] == "user"
        )
        text = (
            user
            if isinstance(user, str)
            else next(part["text"] for part in user if part["type"] == "text")
        )
        owned = self.headers.get("Authorization") == "Bearer fixture-provider-key"
        if owned:
            assert body.get("tools"), (
                "title generation must stay disabled on the owned route"
            )
        if text == "structured gap":
            assert "response_format" not in body
            self.server.structured_requests += 1
        if text in ("retry succeed", "retry exhaust", "retry cancel", "retry deadline"):
            assert self.headers.get("Authorization") == "Bearer fixture-provider-key"
            requests = self.server.retry_requests.setdefault(text, [])
            requests.append(body)
            assert requests[0] == body
            if text == "retry succeed" and len(requests) > 1:
                self.stream_text("Recovered fixture reply")
            else:
                self.send_response(500)
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(
                    b'{"error":{"message":"private synthetic retry marker"}}'
                )
            return
        if not body.get("tools"):
            self.stream_text("Fixture title")
            return

        if text == "variant":
            assert body["reasoning_effort"] == "high"
            self.server.effects.add("variant")
        if text == "interactive callbacks":
            if isinstance(user, list):
                assert any(
                    part["type"] == "image_url"
                    and part["image_url"]["url"].startswith("data:image/png;base64,")
                    for part in user
                )
                self.server.effects.add("png")
            results = [
                message["content"] for message in messages if message["role"] == "tool"
            ]
            if not results:
                self.stream_tool(
                    "write", {"path": "approved.txt", "content": "fixture\n"}
                )
                return
            if len(results) == 1:
                assert "approved.txt" in str(results[0])
                self.stream_tool("question", {"questions": QUESTIONS})
                return
            assert "Blue" in str(results[-1])
            assert "Square, Circle" in str(results[-1])
            self.server.effects.add("form")
        self.stream_text("Fixture reply")

    def begin(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()

    def chunk(self, delta, reason=None, usage=None):
        chunk = {
            "id": "chatcmpl-fixture",
            "object": "chat.completion.chunk",
            "created": 1,
            "model": "fixture-model",
            "choices": [{"index": 0, "delta": delta, "finish_reason": reason}],
        }
        if usage is not None:
            chunk["usage"] = usage
        self.wfile.write(f"data: {json.dumps(chunk)}\n\n".encode())
        self.wfile.flush()

    def finish_stream(self, reason):
        self.chunk({}, reason, USAGE)
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()

    def stream_tool(self, name, arguments):
        self.begin()
        self.chunk(
            {
                "role": "assistant",
                "tool_calls": [
                    {
                        "index": 0,
                        "id": f"call_{name}",
                        "type": "function",
                        "function": {"name": name, "arguments": json.dumps(arguments)},
                    }
                ],
            }
        )
        self.finish_stream("tool_calls")

    def stream_text(self, text):
        self.begin()
        self.chunk({"role": "assistant", "content": text})
        self.finish_stream("stop")


class Gateway(Handler):
    def forward(self):
        # The adapter binds the delegated lease and this host-approved audience.
        # The gateway owns synthetic Basic authentication.
        assert self.headers.get("Authorization") is None
        if self.command == "POST":
            self.server.posts.append(self.path)
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        headers = {"Authorization": AUTHORIZATION}
        for header in ("Content-Type", "Accept"):
            if header in self.headers:
                headers[header] = self.headers[header]
        upstream = http.client.HTTPConnection(
            "127.0.0.1", self.server.upstream, timeout=35
        )
        try:
            upstream.request(
                self.command, self.path, body=body or None, headers=headers
            )
            response = upstream.getresponse()
            self.send_response(response.status)
            for header in ("Content-Type", "Content-Length"):
                if header in response.headers:
                    self.send_header(header, response.headers[header])
            self.end_headers()
            if response.status >= 400:
                error = response.read()
                print(
                    f"Fixture upstream rejected {self.command} {self.path}: {response.status} {error!r}",
                    flush=True,
                )
                self.wfile.write(error)
                return
            while chunk := response.read1(65536):
                self.wfile.write(chunk)
                self.wfile.flush()
        except (BrokenPipeError, ConnectionResetError, http.client.IncompleteRead):
            pass
        finally:
            upstream.close()

    do_GET = do_POST = do_DELETE = forward


@contextlib.contextmanager
def listener(handler):
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
        worker = threading.Thread(target=server.serve_forever)
        worker.start()
        try:
            yield server
        finally:
            server.shutdown()
            worker.join()


def wait_until(read, timeout=12):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        result = read()
        if result:
            return result
        time.sleep(0.025)
    raise TimeoutError("OpenCode fixture did not reach the expected state")


def call(port, route, payload=None, *, method=None, authenticated=True, expected=200):
    headers = {"Content-Type": "application/json"}
    if authenticated:
        headers["Authorization"] = AUTHORIZATION
    body = json.dumps(payload).encode() if payload is not None else None
    request = urllib.request.Request(
        f"http://127.0.0.1:{port}{route}",
        body,
        headers,
        method=method,
    )
    try:
        with OPENER.open(request, timeout=5) as response:
            assert response.status == expected, (route, response.status, expected)
            return response.read()
    except urllib.error.HTTPError as error:
        if error.code == 503 and route == "/api/info":
            raise urllib.error.URLError("server is starting") from error
        assert error.code == expected, (route, error.code, expected)
        return error.read()


def read(port, route):
    return json.loads(call(port, route))["data"]


def write_config(workspace, model_port):
    model = {
        "modelID": "fixture-model",
        "capabilities": {"tools": True, "input": ["text", "image"], "output": ["text"]},
        "limit": {"context": 32768, "output": 8192},
        "variants": [{"id": "deep", "settings": {"reasoningEffort": "high"}}],
    }
    config = {
        "model": "fixture/coder",
        "providers": {
            "fixture": {
                "name": "Fixture",
                "package": "@opencode/ai/providers/openai-compatible",
                "settings": {"baseURL": f"http://127.0.0.1:{model_port}/v1"},
                "models": {"coder": model},
            },
        },
    }
    config_file = workspace / "opencode.json"
    config_file.write_text(json.dumps(config))
    return config_file


@contextlib.contextmanager
def opencode(executable, fixture, workspace, model_port, version):
    home_dir = fixture / "home"
    home_dir.mkdir()
    env = {
        "HOME": str(home_dir),
        "PATH": "/usr/bin:/bin",
        "TMPDIR": str(fixture),
        "OPENCODE_CONFIG": str(write_config(workspace, model_port)),
        "OPENCODE_DISABLE_AUTOUPDATE": "1",
        "OPENCODE_DISABLE_MODELS_FETCH": "1",
        "OPENCODE_SERVER_PASSWORD": PASSWORD,
    }
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
    profile = f"""(version 1)
(allow default)
(deny network*)
(allow network-bind (local ip "localhost:{port}"))
(allow network-inbound (local ip "localhost:{port}"))
(allow network-outbound (remote ip "localhost:{model_port}"))
"""
    command = [
        "/usr/bin/sandbox-exec",
        "-p",
        profile,
        str(executable),
        "serve",
        "--hostname",
        "127.0.0.1",
        "--port",
        str(port),
    ]
    with (
        (fixture / "server.log").open("w") as log,
        subprocess.Popen(
            command,
            env=env,
            cwd=workspace,
            stdout=log,
            stderr=log,
        ) as server,
    ):

        def info():
            if server.poll() is not None:
                raise RuntimeError(f"OpenCode serve exited with {server.returncode}")
            try:
                return json.loads(call(port, "/api/info"))
            except urllib.error.URLError:
                return None

        try:
            reported = wait_until(info)
            assert reported["version"] == version
            assert reported["pid"] == server.pid
            call(port, "/api/info", authenticated=False, expected=401)
            yield port
        finally:
            server.terminate()
            try:
                server.wait(timeout=5)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait()


def prove_native(port, workspace, model):
    import_id = "ses_swallowtail_private_fixture"
    model_ref = {"id": "coder", "providerID": "fixture", "variant": "deep"}
    query = urllib.parse.urlencode({"location[directory]": str(workspace)})
    wait_until(lambda: read(port, f"/api/plugin?{query}"))
    row = next(
        item for item in read(port, f"/api/model?{query}") if item["id"] == "coder"
    )
    assert row["variants"] == [{"id": "deep", "settings": {"reasoningEffort": "high"}}]
    create = {
        "id": import_id,
        "location": {"directory": str(workspace)},
        "model": {"id": "coder", "providerID": "fixture"},
    }
    initial = json.loads(call(port, "/api/session", create))["data"]
    assert initial["id"] == import_id
    assert initial["model"] == {**create["model"], "variant": "default"}
    assert (
        json.loads(call(port, "/api/session", {**create, "title": "Ignored"}))["data"]
        == initial
    )
    route = f"/api/session/{import_id}"
    call(port, route + "/model", {"model": model_ref}, expected=204)
    assert read(port, route)["model"] == model_ref
    call(port, route + "/prompt", {"text": "variant", "id": "msg_swallowtail_variant"})
    wait_until(lambda route=route: read(port, route).get("outcome") == "succeeded")
    assert "variant" in model.effects
    child = json.loads(call(port, "/api/session", {"parentID": import_id}))["data"][
        "id"
    ]
    call(port, route, method="DELETE", expected=204)
    call(port, route, expected=404)
    call(port, f"/api/session/{child}", expected=404)
    call(port, "/api/info")


def seed_attached_session(port, workspace):
    session_id = "ses_swallowtail_attached_fixture"
    turn_id = "msg_swallowtail_attached_history"
    query = urllib.parse.urlencode({"location[directory]": str(workspace)})
    wait_until(lambda: read(port, f"/api/plugin?{query}"))
    create = {
        "id": session_id,
        "title": "Attached history fixture",
        "location": {"directory": str(workspace)},
        "model": {"id": "coder", "providerID": "fixture"},
    }
    assert json.loads(call(port, "/api/session", create))["data"]["id"] == session_id
    route = f"/api/session/{session_id}"
    call(port, route + "/prompt", {"text": "attached fixture history", "id": turn_id})
    wait_until(lambda route=route: read(port, route).get("outcome") == "succeeded")
    return session_id, turn_id


def prove_structured_gap(port, workspace, model):
    for operation, key in (("prompt", "text"), ("generate", "prompt")):
        created = json.loads(
            call(
                port,
                "/api/session",
                {
                    "title": "Structured gap fixture",
                    "location": {"directory": str(workspace)},
                    "model": {"id": "coder", "providerID": "fixture"},
                },
            )
        )["data"]
        route = f"/api/session/{created['id']}"
        try:
            response = json.loads(
                call(
                    port,
                    f"{route}/{operation}",
                    {
                        key: "structured gap",
                        "format": {"type": "json_schema", "schema": {"type": "object"}},
                        "retryCount": 0,
                    },
                )
            )["data"]
            if operation == "prompt":
                wait_until(
                    lambda route=route: read(port, route).get("outcome") == "succeeded"
                )
            else:
                assert response["text"] == "Fixture reply"
        finally:
            call(port, route, method="DELETE", expected=204)
    assert model.structured_requests == 2


def run_guarded(command, env, timeout, label, capture_stdout=False):
    """Run one child process, killing its process group when the wait expires.

    Returns (returncode, captured_stdout_or_None). Raises SystemExit with a
    timeout diagnostic when the wait expires."""
    output = None
    with subprocess.Popen(
        command,
        env=env,
        stdout=(subprocess.PIPE if capture_stdout else None),
        start_new_session=True,
        text=True,
    ) as child:
        try:
            try:
                output, _ = child.communicate(timeout=timeout)
            except subprocess.TimeoutExpired as error:
                raise SystemExit(f"{label} timed out after {timeout}s") from error
        finally:
            if child.poll() is None:
                os.killpg(child.pid, signal.SIGKILL)
                child.wait()
    return child.returncode, output


def select_shipped_test_executable(build_output):
    """Pick the compiled lib test binary from cargo --message-format=json output."""
    test_executable = None
    for line in build_output.splitlines():
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if (
            message.get("reason") == "compiler-artifact"
            and message.get("profile", {}).get("test")
            and "swallowtail-adapter-opencode" in message.get("package_id", "")
            and message.get("executable")
        ):
            assert test_executable is None, "ambiguous shipped-test executable"
            test_executable = message["executable"]
    if test_executable is None:
        raise SystemExit("shipped-test build produced no test executable")
    return test_executable


def build_shipped_test_binary(build_command, env):
    """Compile the shipped test and return its executable path."""
    status, build_output = run_guarded(
        build_command,
        env,
        BUILD_TIMEOUT_SECONDS,
        "shipped-test build",
        capture_stdout=True,
    )
    if status:
        raise SystemExit(status)
    return select_shipped_test_executable(build_output)


def run_prepared(port, fixture, workspace, model_port, executable, version):
    session_id, turn_id = seed_attached_session(port, workspace)
    with listener(Gateway) as gateway:
        gateway.upstream = port
        gateway.posts = []
        env = os.environ | {
            "SWALLOWTAIL_OPENCODE_V2_EXECUTABLE": str(executable),
            "SWALLOWTAIL_OPENCODE_FIXTURE_VERSION": version,
            "SWALLOWTAIL_OPENCODE_FIXTURE_ENDPOINT": f"http://127.0.0.1:{gateway.server_port}",
            "SWALLOWTAIL_OPENCODE_FIXTURE_ROOT": str(fixture),
            "SWALLOWTAIL_OPENCODE_FIXTURE_WORKSPACE": str(workspace),
            "SWALLOWTAIL_OPENCODE_FIXTURE_UPSTREAM": f"http://127.0.0.1:{model_port}",
            "SWALLOWTAIL_OPENCODE_FIXTURE_ATTACHED_SESSION": session_id,
            "SWALLOWTAIL_OPENCODE_FIXTURE_ATTACHED_TURN": turn_id,
        }
        # Compile first under a generous budget: this absorbs cold-cache builds
        # and waits on the package-cache lock without consuming the proof's
        # test window. The proof then runs the compiled test executable
        # directly, so no second Cargo invocation can recompile or wait on the
        # lock under the 240-second timeout.
        build_command = [
            "bash",
            "scripts/oxide-rust.sh",
            "test",
            "--locked",
            "-p",
            "swallowtail-adapter-opencode",
            "--lib",
            FILTER,
            "--no-run",
            "--message-format=json",
        ]
        test_command = [
            build_shipped_test_binary(build_command, env),
            FILTER,
            "--ignored",
            "--exact",
            "--nocapture",
        ]
        status, _ = run_guarded(test_command, env, TEST_TIMEOUT_SECONDS, "shipped test")
        if status:
            raise SystemExit(status)
        assert not gateway.posts, ("Unexpected attached POSTs", gateway.posts)
        call(port, f"/api/session/{session_id}", expected=404)


def main():
    if not __debug__:
        raise SystemExit("Qualification requires Python assertions")
    if (platform.system(), platform.machine()) != ("Darwin", "arm64"):
        raise SystemExit("Qualification requires the pinned Darwin arm64 artifact")
    binary = os.environ.get("SWALLOWTAIL_OPENCODE_V2_EXECUTABLE")
    if not binary:
        raise SystemExit(
            "Set SWALLOWTAIL_OPENCODE_V2_EXECUTABLE to an extracted qualified release executable"
        )
    executable = Path(binary).resolve(strict=True)
    digest = hashlib.sha256()
    with executable.open("rb") as executable_bytes:
        while chunk := executable_bytes.read(1024 * 1024):
            digest.update(chunk)
    # Compare the downloaded bytes before starting any OpenCode process.
    executable_sha256 = digest.hexdigest()
    for version in QUALIFIED_VERSIONS:
        identity = json.loads(
            (FIXTURES / f"opencode-http-{version}" / "identity.json").read_text()
        )
        if executable_sha256 == identity["github_release"]["executable_sha256"]:
            break
    else:
        raise SystemExit("OpenCode executable did not match a frozen artifact digest")
    with tempfile.TemporaryDirectory(prefix="swallowtail-opencode-v2-") as directory:
        fixture = Path(directory)
        workspace = fixture / "workspace"
        workspace.mkdir()
        with listener(Model) as model:
            model.effects = set()
            model.retry_requests = {}
            model.structured_requests = 0
            with opencode(
                executable, fixture, workspace, model.server_port, version
            ) as port:
                openapi = call(port, "/openapi.json")
                assert (
                    hashlib.sha256(openapi).hexdigest() == identity["openapi"]["sha256"]
                )
                run_prepared(
                    port, fixture, workspace, model.server_port, executable, version
                )
                prove_native(port, workspace, model)
                prove_structured_gap(port, workspace, model)
                assert {"variant", "form", "png"} <= model.effects
                assert {
                    case: len(requests)
                    for case, requests in model.retry_requests.items()
                } == {
                    "retry succeed": 2,
                    "retry exhaust": 3,
                    "retry cancel": 1,
                    "retry deadline": 1,
                }
                call(port, "/api/info")
    print(f"OpenCode {version} shipped-artifact qualification passed")


if __name__ == "__main__":
    main()
