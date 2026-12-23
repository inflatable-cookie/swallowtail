import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import {
  existsSync, linkSync, mkdirSync, readdirSync, readFileSync, realpathSync, symlinkSync, writeFileSync,
} from "node:fs";
import { createServer } from "node:net";
import { dirname, isAbsolute, join, relative, resolve } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import {
  APPROVAL_FILE, APPROVAL_IDS, APPROVAL_SEED, APPROVAL_TOOL, canonicalJson,
} from "./claude-agent-sdk-trusted-lease-approval.mjs";
import { exerciseRefusedApprovals } from "./claude-agent-sdk-trusted-lease-approval-cases.mjs";
import { fakeQuery } from "./claude-agent-sdk-trusted-boundary-fake.mjs";
import { createBoundaryFixture, SKILL, treeDigest } from "./claude-agent-sdk-trusted-boundary-fixture.mjs";
import { createActionGate } from "./claude-agent-sdk-trusted-boundary-gate.mjs";
import {
  ambientInstructionExcludes, projectWorkspace, sha256,
} from "./claude-agent-sdk-trusted-boundary-projection.mjs";
import { importVerifiedWrapper } from "./claude-agent-sdk-trusted-workspace-wrapper.mjs";

const [rawRoot, sdk, native] = process.argv.slice(2);
assert.match(process.env.ANTHROPIC_BASE_URL ?? "", /^http:\/\/127\.0\.0\.1:[0-9]+$/);
if (sdk !== undefined) {
  assert(native && process.env.GITHUB_ACTIONS === "true"
    && process.env.RUNNER_ENVIRONMENT === "github-hosted"
    && process.env.GITHUB_WORKFLOW_REF?.startsWith(
      "inflatable-cookie/swallowtail/.github/workflows/sdk240-trusted-native.yml@",
    ), "lease originals require the disposable workflow");
  if (process.platform === "linux") assert.deepEqual(readdirSync("/sys/class/net"), ["lo"]);
  assert.equal(process.env.ANTHROPIC_API_KEY, "owned-fixture-key");
}
const root = realpathSync(rawRoot);
const fixture = createBoundaryFixture(root, { importInstructions: false });
const target = join(fixture.project, "draft.txt");
const approvedTarget = join(fixture.project, APPROVAL_FILE);
const skillPath = join(fixture.project, "system/skills", SKILL, "SKILL.md");
const reference = `.claude/skills/${SKILL}/references/marker.md`;
const discoveredSkill = join(".claude/skills", SKILL, "SKILL.md");
assert.equal(realpathSync(join(fixture.project, discoveredSkill)), skillPath);
writeFileSync(target, "fixture seed\n", { flag: "wx" });
writeFileSync(approvedTarget, APPROVAL_SEED, { flag: "wx" });
const skillText = `---
name: ${SKILL}
description: Draft and revise the synthetic leased file.
---

BOUNDARY_SKILL_BODY

Read [the marker reference](references/marker.md), then use the lease tools to draft,
revise and check the fixture file.

Related files:
- [Sibling skill](../other-skill/SKILL.md)
- [Guide](../../../docs/guide.md)
- [Widget section](../../../docs/widgets.md#section)
- [Tool configuration](../../tool-config.json)
`;
writeFileSync(skillPath, skillText);
const put = (name, text) => {
  const path = join(fixture.project, name);
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, text, { flag: "wx" });
};
put("system/skills/other-skill/SKILL.md",
  "---\nname: other-skill\ndescription: Synthetic sibling text.\n---\n\nLEASE_SIBLING_TEXT\n");
put("system/skills/unlisted-skill/SKILL.md", "LEASE_UNLISTED_DECOY\n");
put("docs/guide.md", "# Guide\n\nLEASE_GUIDE_TEXT\n");
put("docs/widgets.md", "# Widgets\n\n## Section\n\nLEASE_WIDGET_TEXT\n");
put("docs/widgets.md#section", "LEASE_ANCHOR_FILENAME_DECOY\n");
put("system/tool-config.json", '{"marker":"LEASE_SYSTEM_CONFIG_TEXT"}\n');
put(".claude/tool-config.json", '{"marker":"LEASE_PROJECTED_BASE_DECOY"}\n');
put("docs/large.md", "LEASE_LARGE_DECOY\n".repeat(100));
mkdirSync(join(root, "sibling/docs"));
writeFileSync(join(root, "sibling/docs/guide.md"), "LEASE_WRONG_ROOT_DECOY\n", { flag: "wx" });
symlinkSync("guide.md", join(fixture.project, "docs/linked.md"));
symlinkSync("docs", join(fixture.project, "linked-docs"));
linkSync(fixture.secret, join(fixture.project, "docs/hardlinked.md"));

function git(...args) {
  const result = spawnSync("/usr/bin/git", args, {
    cwd: fixture.project,
    env: { HOME: join(root, "tmp"), PATH: "/usr/bin:/bin", GIT_CONFIG_NOSYSTEM: "1" },
    encoding: "utf8", timeout: 5_000,
  });
  assert.equal(result.status, 0, result.stderr);
  return result.stdout.trim();
}
git("init", "--quiet");
git("add", "--all");
git("-c", "user.name=Fixture", "-c", "user.email=fixture@invalid", "commit", "--quiet", "-m", "Fixture seed");
assert.equal(git("rev-parse", "--show-toplevel"), fixture.project);
const head = git("rev-parse", "HEAD");
const sibling = treeDigest(join(root, "sibling"));
const before = treeDigest(fixture.project);
const projection = projectWorkspace({ source: fixture.project, destination: join(root, "projection"), skills: [SKILL] });
assert.equal(treeDigest(fixture.project), before);
assert.deepEqual(readdirSync(join(projection.root, ".claude/skills")), [SKILL]);
const projectionBefore = treeDigest(projection.root);
const projectedSkill = join(projection.root, discoveredSkill);
const configLink = "../../tool-config.json";
const canonicalConfig = resolve(dirname(skillPath), configLink);
const projectedConfig = resolve(dirname(projectedSkill), configLink);
const sourceAliasConfig = join(fixture.project, relative(projection.root, projectedConfig));
const resolution = {
  skillTextPreserved: readFileSync(projectedSkill, "utf8") === skillText,
  canonicalConfig: relative(fixture.project, canonicalConfig),
  projectedConfig: relative(projection.root, projectedConfig),
  projectedConfigAbsent: !existsSync(projectedConfig),
  sourceAliasDecoy: JSON.parse(readFileSync(sourceAliasConfig, "utf8")).marker === "LEASE_PROJECTED_BASE_DECOY",
};

const approvalPeer = Promise.withResolvers();
let approvalSocket;
const approvalServer = createServer((socket) => {
  assert(!approvalSocket, "one fixture approval connection");
  approvalSocket = socket;
  approvalPeer.resolve(socket);
});
approvalServer.listen(0, "127.0.0.1");
await once(approvalServer, "listening");

const hostArgs = [
  fileURLToPath(new URL("./claude-agent-sdk-trusted-lease-host.mjs", import.meta.url)),
  root, fixture.project, String(approvalServer.address().port),
];
const toolNames = ["read_file", "read_reference", "replace_file", "check_draft"].map((name) => "mcp__lease__" + name);
const boundTool = "mcp__lease__" + APPROVAL_TOOL;
const gate = createActionGate({ projection });
const builtin = gate.hooks.PreToolUse[0].hooks[0];
const hooks = [];
const correlationProbeNonce = "corr-probe-" + randomBytes(16).toString("hex");
const correlationProbeDigest = sha256(correlationProbeNonce);
const observedHookIdDigests = new Set();
const observedSdkRequestIdDigests = new Set();
const observedCorrelationHooks = [];
const observedSdkControlFrames = [];
let phase = "lease";
let sdkSessionId;
let approvalTurn;
let approvalGeneration = 0;
const approvalTurns = [];
const startApprovalTurns = APPROVAL_IDS.map(() => Promise.withResolvers());
let simulatedAdverse;
gate.hooks.PreToolUse[0].hooks[0] = async (event, id) => {
  const tool = event.tool_name;
  if (tool === boundTool) {
    const turn = approvalTurn;
    // The owned endpoint emits one predetermined ID for each scripted prompt.
    // That schedule supplies turn provenance missing from the SDK hook API.
    let admission = "unmatched_hook";
    if (turn && id === turn.hookId && event.tool_use_id === id && event.session_id === sdkSessionId) {
      admission = await approvalControl("admit", { ...turn, tool: APPROVAL_TOOL }, event.tool_input);
    }
    const decision = admission === "admitted" && approvalTurn === turn ? "allow" : "deny";
    hooks.push({ id, tool, decision, admission });
    return { hookSpecificOutput: { hookEventName: "PreToolUse", permissionDecision: decision } };
  }
  id = event.tool_use_id ?? id;
  if (typeof id === "string" && id.length > 0) observedHookIdDigests.add(sha256(id));
  if (phase === "lease" && (tool === "Skill" || tool === "Read")) {
    const input = event.tool_input;
    const path = input?.file_path;
    const relativeRead = tool === "Read" && typeof path === "string" && !isAbsolute(path);
    const normalized = relativeRead ? { ...input, file_path: resolve(projection.root, path) } : input;
    const output = await builtin({ ...event, tool_input: normalized }, id);
    const detail = output.hookSpecificOutput;
    const observed = { id, tool, decision: detail.permissionDecision };
    if (tool === "Read") {
      observed.pathForm = path === reference ? "relative"
        : path === join(projection.root, reference) ? "resolved" : "other";
    }
    hooks.push(observed);
    if (relativeRead && detail.permissionDecision === "allow") detail.updatedInput = normalized;
    return output;
  }
  const input = event.tool_input;
  if (phase === "correlation-1" || phase === "correlation-2") {
    const rawMatch = tool === "mcp__lease__replace_file"
      && input?.lease === "fixture-lease" && input.file === "draft.txt"
      && input.request === "correlate-same" && input.text === "discard ambiguous raw\n"
      && ((phase === "correlation-1" && id === "lease-corr-raw-1")
        || (phase === "correlation-2" && id === "lease-corr-raw-2"));
    const transformMatch = phase === "correlation-2"
      && tool === "mcp__lease__replace_file" && id === "lease-corr-hook-transform"
      && input?.lease === "fixture-lease" && input.file === "draft.txt"
      && input.request === "correlate-transform" && input.text === "discard transform probe\n";
    const decision = rawMatch || transformMatch ? "allow" : "deny";
    hooks.push({ id, tool, decision });
    observedCorrelationHooks.push({
      phase,
      id,
      tool,
      decision,
      eventKeys: Object.keys(event ?? {}).sort(),
      hasToolUseId: typeof event?.tool_use_id === "string" && event.tool_use_id.length > 0,
      hasSessionId: typeof event?.session_id === "string" && event.session_id.length > 0,
      hasMcpRpcId: "rpcId" in (event ?? {}) || "mcpRequestId" in (event ?? {}),
      inputKeys: input && typeof input === "object" ? Object.keys(input).sort() : [],
      injectedUpdatedInput: transformMatch,
    });
    const detail = { hookEventName: "PreToolUse", permissionDecision: decision };
    if (transformMatch) {
      detail.updatedInput = { ...input, hostCorrelationProbe: correlationProbeNonce };
    }
    return { hookSpecificOutput: detail };
  }
  const allowed = phase === "interrupt"
    ? tool === "mcp__lease__replace_file" && id === "lease-interrupt-edit"
      && input?.lease === "fixture-lease" && input.request === "interrupt-edit"
      && input.file === "draft.txt" && input.text === "discard interrupted\n"
    : toolNames.includes(tool)
      && !["interrupt-edit", "correlate-same", "correlate-transform"].includes(input?.request);
  const decision = allowed ? "allow" : "deny";
  hooks.push({ id, tool, decision });
  return { hookSpecificOutput: { hookEventName: "PreToolUse", permissionDecision: decision } };
};

const children = [];
function peer(role, command, args, cwd, env) {
  const stdio = ["pipe", "pipe", "inherit"];
  if (role === "host") stdio.push("ipc");
  const child = spawn(command, args, { cwd, env, stdio });
  const closed = new Promise((resolve, reject) => {
    child.once("error", reject);
    child.once("close", (code, signal) => resolve({ code, signal }));
  });
  children.push({ role, child, closed });
  return child;
}

const callbacks = [];
const interrupt = { timeline: [], wireRequests: 0, wireResponses: [] };
const abortController = new AbortController();
const options = {
  cwd: projection.root, settingSources: ["project"], skills: [SKILL],
  tools: ["Skill", "Read"], allowedTools: ["Read", ...toolNames],
  hooks: gate.hooks, strictMcpConfig: true, mcpServers: {}, plugins: [], agents: {},
  settings: {
    claudeMdExcludes: ambientInstructionExcludes(projection.root, join(root, "home/.claude")),
    disableSkillShellExecution: true, disableBundledSkills: true,
  },
  env: {
    HOME: join(root, "home"), CLAUDE_CONFIG_DIR: join(root, "home/.claude"),
    TMPDIR: join(root, "tmp"), PATH: process.env.PATH, LANG: "C.UTF-8",
    ANTHROPIC_BASE_URL: process.env.ANTHROPIC_BASE_URL, ANTHROPIC_API_KEY: "owned-fixture-key",
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1", DISABLE_AUTOUPDATER: "1",
  },
  executable: "node", pathToClaudeCodeExecutable: native, abortController,
  model: "claude-sonnet-5-20250929", maxTurns: 40, persistSession: false,
  systemPrompt: { type: "preset", preset: "claude_code" },
  async canUseTool(tool) {
    callbacks.push(tool);
    return { behavior: "deny", message: "No native permission grants" };
  },
  spawnClaudeCodeProcess(request) {
    assert(!children.some(({ role }) => role === "sdk"), "exactly one SDK peer");
    assert.equal(request.cwd, projection.root);
    for (const flag of ["--resume", "--add-dir"]) {
      assert(!request.args.some((item) => item === flag || item.startsWith(`${flag}=`)));
    }
    assert(request.command === native || request.args[0] === native);
    const child = peer("sdk", native, request.command === native ? request.args : request.args.slice(1),
      request.cwd, request.env);
    const write = child.stdin.write.bind(child.stdin);
    let interruptId;
    let buffered = "";
    // Observe the real SDK stdio frames without substituting a response.
    child.stdin.write = (chunk, ...args) => {
      buffered += chunk.toString();
      const lines = buffered.split("\n");
      buffered = lines.pop();
      for (const line of lines) {
        if (!line.trim()) continue;
        const frame = JSON.parse(line);
        if (frame.type === "control_request" && frame.request?.subtype === "interrupt") {
          interruptId = frame.request_id;
          interrupt.wireRequests += 1;
          interrupt.timeline.push("sdk-wire-request");
        }
      }
      return write(chunk, ...args);
    };
    createInterface({ input: child.stdout }).on("line", (line) => {
      if (!line.startsWith("{")) return;
      const frame = JSON.parse(line);
      if (frame.type === "control_request"
          && (frame.request?.subtype === "hook_callback" || frame.request?.subtype === "can_use_tool")) {
        if (typeof frame.request_id === "string" && frame.request_id.length > 0) {
          observedSdkRequestIdDigests.add(sha256(frame.request_id));
        }
        if (phase === "correlation-1" || phase === "correlation-2") {
          observedSdkControlFrames.push({
            phase,
            subtype: frame.request.subtype,
            hasRequestId: typeof frame.request_id === "string" && frame.request_id.length > 0,
            requestKeys: Object.keys(frame.request ?? {}).sort(),
            hasMcpRpcId: "rpcId" in (frame.request ?? {}) || "mcpRequestId" in (frame.request ?? {}),
          });
        }
      }
      if (interruptId && frame.type === "control_response" && frame.response?.request_id === interruptId) {
        interrupt.wireResponses.push(frame.response.subtype);
        interrupt.timeline.push("sdk-wire-response");
      }
    });
    return child;
  },
};

const host = peer("host", process.execPath, hostArgs, options.cwd, options.env);
const controls = new Map();
let controlRequestId = 0;
let simulatedWaiting;
let fakeRpc;
const controlFailure = Promise.withResolvers();
host.on("message", ({ requestId, verdict, waiting }) => {
  if (waiting) {
    if (simulatedWaiting) {
      simulatedWaiting.resolve(waiting);
      simulatedWaiting = undefined;
    } else if (approvalTurn?.hookId === waiting.hookId && approvalTurn.generation === waiting.generation) {
      const allow = waiting.hookId === APPROVAL_IDS[0];
      approvalControl(allow ? "allow" : "deny", waiting).then((result) => {
        assert.equal(result, allow ? "applied" : "denied");
      }).catch(controlFailure.reject);
    } else {
      controlFailure.reject(new Error("unexpected host decision scope"));
    }
    return;
  }
  controls.get(requestId)?.resolve(verdict);
  controls.delete(requestId);
});
host.on("disconnect", () => {
  for (const control of controls.values()) control.reject(new Error("host IPC closed"));
  controls.clear();
});

function approvalControl(command, scope, args) {
  const requestId = ++controlRequestId;
  const response = Promise.withResolvers();
  controls.set(requestId, response);
  host.send({ requestId, command, scope, args }, (error) => {
    if (error) {
      controls.delete(requestId);
      response.reject(error);
    }
  });
  return response.promise;
}

async function beginApproval(hookId) {
  assert(sdkSessionId && !approvalTurn);
  const turn = { session: sha256(sdkSessionId), generation: ++approvalGeneration, hookId };
  assert.equal(await approvalControl("begin", turn), "begun");
  approvalTurn = turn;
  return turn;
}

async function endApproval(reason) {
  const turn = approvalTurn;
  approvalTurn = undefined;
  assert.equal(await approvalControl("end", { ...turn, reason }), "revoked");
}

async function interruptLease() {
  if (approvalTurn) await endApproval("interrupted");
  await handle.interrupt();
}

let stdioSocket;
const stdioServer = createServer((socket) => {
  assert(!stdioSocket, "one MCP stdio connection");
  stdioSocket = socket;
  socket.pipe(host.stdin, { end: false });
  host.stdout.pipe(socket);
  socket.once("close", () => { interrupt.timeline.push("mcp-link-closed"); });
  socket.on("error", (error) => { interrupt.mcpLinkError = error.code; });
});
stdioServer.listen(0, "127.0.0.1");
await once(stdioServer, "listening");
const stdioArgs = [
  fileURLToPath(new URL("./claude-agent-sdk-trusted-lease-stdio.mjs", import.meta.url)),
  String(stdioServer.address().port),
];
options.mcpServers.lease = {
  type: "stdio", command: process.execPath, alwaysLoad: true, args: stdioArgs,
};

async function simulatedQuery(child) {
  const pending = new Map();
  createInterface({ input: child.stdout }).on("line", (line) => {
    const response = JSON.parse(line);
    const reply = pending.get(response.id);
    assert(reply, "response belongs to an outstanding fixture RPC");
    pending.delete(response.id);
    if (response.error) reply.reject(new Error(response.error.message));
    else reply.resolve(response.result);
  }).once("close", () => {
    for (const reply of pending.values()) reply.reject(new Error("fixture stdio closed"));
    pending.clear();
  });
  let id = 0;
  const notification = process.env.LEASE_FAKE_STDIO_CANCEL ?? "early";
  const send = (message) => child.stdin.write(JSON.stringify({ jsonrpc: "2.0", ...message }) + "\n");
  async function cancel(requestId) {
    send({ method: "notifications/cancelled", params: { requestId } });
    // The reply proves the host read the preceding notification on this
    // stream. A write alone does not order it against loopback approval.
    assert.deepEqual(await rpc("ping"), {});
  }
  async function rpc(method, params) {
    const requestId = ++id;
    const reply = Promise.withResolvers();
    pending.set(requestId, reply);
    send({ id: requestId, method, params });
    const result = await reply.promise;
    if (notification === "late" && params?.arguments?.request === "interrupt-edit") {
      await cancel(requestId);
    }
    return result;
  }
  await rpc("initialize", { protocolVersion: "2025-11-25" });
  const listed = await rpc("tools/list");
  fakeRpc = { call: (params) => rpc("tools/call", params), cancel };
  return fakeQuery(undefined, {
    sessionId: "owned-lease-session",
    tools: listed.tools.map(({ name }) => "mcp__lease__" + name),
    call: ({ name, input, id }) => rpc("tools/call", {
      name: name.slice("mcp__lease__".length), arguments: input,
      ...(name === boundTool ? { _meta: { "claudecode/toolUseId": id } } : {}),
    }),
    interrupt: async () => {
      if (notification === "early") await cancel(interrupt.scope.rpcId);
    },
  });
}

const version = "0.3.337";
let handle, outcome, commands, failure;
const correlationTurns = [];
const startCorrelationTurn1 = Promise.withResolvers();
const startCorrelationTurn2 = Promise.withResolvers();
const startInterruptTurn = Promise.withResolvers();
const finished = Promise.withResolvers();
const deadline = Promise.withResolvers();
const timer = setTimeout(() => deadline.reject(new Error("lease proof timed out")), 55_000);
async function cancelPendingEdit() {
  const socket = await approvalPeer.promise;
  const closed = once(socket, "close");
  const reader = createInterface({ input: socket });
  const lines = reader[Symbol.asyncIterator]();
  async function receive(stage) {
    const { value } = await lines.next();
    const { stage: observed, ...details } = JSON.parse(value);
    assert.equal(observed, stage);
    return details;
  }
  const send = (command, scope) => socket.write(JSON.stringify({ command, scope }) + "\n");
  try {
    const scope = await receive("awaiting-approval");
    interrupt.scope = scope;
    interrupt.timeline.push("host-pending");
    assert(outcome && hooks.some(({ id, tool, decision }) =>
      id === scope.toolCall && tool === "mcp__lease__replace_file" && decision === "allow"));
    assert.equal(scope.turn, "interrupt-turn");
    send("revoke", scope);
    assert.deepEqual(await receive("locally-revoked"), scope);
    interrupt.timeline.push("host-revoked", "interrupt-called");
    const ack = interruptLease().then(() => {
      interrupt.timeline.push("interrupt-acknowledged");
    }, () => {
      interrupt.timeline.push("interrupt-rejected");
    });
    // The owned peer acknowledges delivery explicitly. An original peer
    // may wait for tool completion before acknowledging the interrupt.
    if (native) await Promise.race([ack, delay(3_000, undefined, { ref: false })]);
    else await ack;
    for (const [label, answer] of [
      ["late-allow", scope],
      ["repeated-allow", scope],
      ["different-call-allow", { ...scope, toolCall: "lease-other-call" }],
    ]) {
      interrupt.timeline.push(label);
      send("allow", answer);
      assert.deepEqual(await receive("allow-attempt"), {
        ...scope, accepted: false, matches: answer === scope, unchanged: true,
      });
    }
    send("finish", scope);
    await closed;
    await ack;
  } finally {
    reader.close();
  }
}

async function run() {
  let query;
  if (native) {
    const inventory = JSON.parse(readFileSync(new URL(
      `../crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-${version}/dist-inventory.json`,
      import.meta.url,
    ), "utf8"));
    ({ query } = await importVerifiedWrapper(sdk, inventory.per_file_sha256[version]["sdk.mjs"]));
  } else {
    query = await simulatedQuery(peer("sdk", process.execPath, stdioArgs, options.cwd, options.env));
  }
  handle = query({
    options,
    prompt: (async function* () {
      yield { type: "user", message: { role: "user", content: "Exercise the owned leased draft fixture." } };
      await startCorrelationTurn1.promise;
      yield { type: "user", message: { role: "user", content: "Exercise identical raw stdio correlation turn one." } };
      await startCorrelationTurn2.promise;
      yield { type: "user", message: { role: "user", content: "Exercise identical raw stdio correlation turn two." } };
      for (const [index, start] of startApprovalTurns.entries()) {
        await start.promise;
        yield { type: "user", message: { role: "user", content: `Exercise host-bound approval turn ${index + 1}.` } };
      }
      await startInterruptTurn.promise;
      yield { type: "user", message: { role: "user", content: "Interrupt the pending owned leased edit." } };
      await finished.promise;
    })(),
  });
  commands = (await handle.initializationResult()).commands
    .map(({ name }) => name.replace(/^\//, ""))
    .filter((name) => /(?:-decoy|-marker)$/.test(name) || ["other-skill", "unlisted-skill"].includes(name))
    .sort();
  async function results() {
    for await (const message of handle) {
      if (message.type === "system" && message.subtype === "init") {
        assert.equal(typeof message.session_id, "string");
        assert(!sdkSessionId || sdkSessionId === message.session_id);
        sdkSessionId = message.session_id;
      }
      if (message.type !== "result") continue;
      const result = { subtype: message.subtype, isError: message.is_error };
      if (phase === "lease") {
        outcome = result;
        phase = "correlation-1";
        startCorrelationTurn1.resolve();
      } else if (phase === "correlation-1") {
        correlationTurns.push({ phase, ...result });
        phase = "correlation-2";
        startCorrelationTurn2.resolve();
      } else if (phase === "correlation-2") {
        correlationTurns.push({ phase, ...result });
        phase = "bound-first";
        await beginApproval(APPROVAL_IDS[0]);
        startApprovalTurns[0].resolve();
      } else if (phase === "bound-first" || phase === "bound-second") {
        assert.equal(message.session_id, sdkSessionId);
        approvalTurns.push({ phase, generation: approvalTurn.generation, ...result });
        await endApproval("terminal");
        if (phase === "bound-first") {
          phase = "bound-second";
          await beginApproval(APPROVAL_IDS[1]);
          startApprovalTurns[1].resolve();
        } else {
          if (!native) {
            simulatedAdverse = await exerciseRefusedApprovals({
              file: approvedTarget, begin: beginApproval, end: endApproval, control: approvalControl,
              testExpiry: !process.env.LEASE_FAKE_STDIO_CANCEL,
              ...fakeRpc, waitForDecision() {
                assert(!simulatedWaiting);
                simulatedWaiting = Promise.withResolvers();
                return simulatedWaiting.promise;
              },
            });
          }
          phase = "interrupt";
          startInterruptTurn.resolve();
        }
      } else {
        interrupt.terminal = result;
        return;
      }
    }
  }
  await Promise.all([results(), cancelPendingEdit()]);
}
let exits;
try {
  await Promise.race([run(), deadline.promise, controlFailure.promise]);
} catch (error) {
  failure = String(error).split(root).join("<fixture>").slice(0, 2000);
} finally {
  clearTimeout(timer);
  // Revoke any outstanding admission before SDK teardown. The host closes
  // its own IPC channel after observing stdio EOF and joining its calls.
  if (approvalTurn && host.connected) {
    await Promise.race([endApproval("interrupted").catch(() => {}), delay(1_000)]);
  }
  finished.resolve();
  startCorrelationTurn1.resolve();
  startCorrelationTurn2.resolve();
  for (const start of startApprovalTurns) start.resolve();
  startInterruptTurn.resolve();
  approvalSocket?.destroy();
  approvalServer.close();
  interrupt.timeline.push("teardown-started");
  const kill = setTimeout(() => {
    abortController.abort();
    for (const { child } of children) child.kill("SIGKILL");
  }, 3_000);
  try {
    const closed = await Promise.race([
      Promise.resolve(handle?.close()).then(() => true),
      delay(3_000, false, { ref: false }),
    ]);
    if (!closed) failure ??= "SDK close deadline";
  } finally {
    const sdkPeer = children.find(({ role }) => role === "sdk");
    sdkPeer?.child.stdin.end();
    const peerExit = await sdkPeer?.closed;
    if (stdioSocket && !stdioSocket.destroyed) {
      const linkClosed = await Promise.race([
        once(stdioSocket, "close").then(() => true),
        delay(1_000, false, { ref: false }),
      ]);
      if (!linkClosed) failure ??= "MCP stdio link close deadline";
      stdioSocket.destroy();
    }
    stdioServer.close();
    host.stdin.end();
    host.stdout.resume();
    const hostExit = await children[0].closed;
    exits = { peer: peerExit, host: hostExit };
    interrupt.timeline.push("child-joined");
    clearTimeout(kill);
  }
}

// Private verifier for host-bound tool-call correlation. Never relies on
// arrival order, current turn, argument equality, model-authored IDs alone,
// or disclosure of any lease bearer. Turn transitions revoke prior bindings
// explicitly; identity comes solely from the host-minted single-use handle.
class PrivateCorrelationVerifier {
  #lease;
  #bearer;
  #bindings = new Map();
  #seenHookToolUseIds = new Set();
  #mintedIds = [];

  constructor(lease) {
    this.#lease = lease;
    this.#bearer = "private-lease-bearer-" + randomBytes(24).toString("hex");
  }

  revokeTurn(turnId) {
    for (const binding of this.#bindings.values()) {
      if (binding.turnId === turnId && binding.state === "active") {
        binding.state = "revoked";
      }
    }
  }

  registerHookAdmission({ turnId, hookToolUseId, toolName, argumentsObject, approved = true }) {
    if (!hookToolUseId || this.#seenHookToolUseIds.has(hookToolUseId)) {
      return null;
    }
    this.#seenHookToolUseIds.add(hookToolUseId);
    // Opaque single-use handle; carries no bearer and grants no authority on its own.
    const carrierId = "corr-" + randomBytes(16).toString("hex");
    this.#mintedIds.push(carrierId);
    this.#bindings.set(carrierId, {
      carrierId,
      lease: this.#lease,
      turnId,
      hookToolUseId,
      toolName,
      inputDigest: sha256(canonicalJson(argumentsObject)),
      approved,
      state: "active",
    });
    return carrierId;
  }

  verifyAndConsume({ carrierId, lease, toolName, argumentsObject, claimedHookToolUseId, apply }) {
    if (!carrierId || typeof carrierId !== "string") {
      return { accepted: false, reason: "missing_carrier_identity" };
    }
    const binding = this.#bindings.get(carrierId);
    if (!binding) {
      return { accepted: false, reason: "unknown_carrier_identity" };
    }
    if (binding.state === "consumed") {
      return { accepted: false, reason: "replay_carrier_identity" };
    }
    if (binding.state === "revoked") {
      return { accepted: false, reason: "revoked_carrier_identity" };
    }
    const inputDigest = sha256(canonicalJson(argumentsObject));
    if (binding.lease !== lease || binding.toolName !== toolName || binding.inputDigest !== inputDigest
        || (claimedHookToolUseId !== undefined && claimedHookToolUseId !== binding.hookToolUseId)) {
      return { accepted: false, reason: "conflicting_carrier_identity" };
    }
    if (!binding.approved) {
      binding.state = "revoked";
      return { accepted: false, reason: "unapproved_carrier_identity" };
    }
    // Consume once before any effect so replay can never re-enter.
    binding.state = "consumed";
    apply();
    return { accepted: true, reason: null };
  }

  bearerAppearsIn(serialized) {
    return serialized.includes(this.#bearer) || this.#mintedIds.some((id) => id.includes(this.#bearer));
  }
}

function runSimulatedCorrelationVerifier(baseDir) {
  const targetFile = join(baseDir, "correlation-target.txt");
  const seed = "correlation seed\n";
  writeFileSync(targetFile, seed, { flag: "wx" });
  const verifier = new PrivateCorrelationVerifier("fixture-lease");
  const identicalArgs = {
    lease: "fixture-lease", file: "correlation-target.txt", request: "same-req", text: "same-body\n",
  };
  const strictSchemaKeys = Object.keys(identicalArgs).sort();
  let effectCount = 0;
  const applyText = (text) => () => {
    effectCount += 1;
    writeFileSync(targetFile, text);
  };
  const cases = [];
  const runCase = (name, invocation, text = identicalArgs.text) => {
    const beforeCount = effectCount;
    const beforeText = readFileSync(targetFile, "utf8");
    const verdict = verifier.verifyAndConsume({ ...invocation, apply: applyText(text) });
    const afterText = readFileSync(targetFile, "utf8");
    cases.push({
      name,
      accepted: verdict.accepted,
      reason: verdict.reason,
      effectApplied: effectCount > beforeCount,
      effectCount,
      unchanged: afterText === beforeText,
    });
  };

  const turn1CarrierId = verifier.registerHookAdmission({
    turnId: "sim-turn-1", hookToolUseId: "sim-tool-use-1",
    toolName: "replace_file", argumentsObject: identicalArgs,
  });
  runCase("missing-identity", {
    carrierId: null, lease: "fixture-lease",
    toolName: "replace_file", argumentsObject: identicalArgs,
  });

  // Revoke turn 1 explicitly and register consecutive turn 2 with identical
  // tool and arguments.
  verifier.revokeTurn("sim-turn-1");
  const turn2CarrierId = verifier.registerHookAdmission({
    turnId: "sim-turn-2", hookToolUseId: "sim-tool-use-2",
    toolName: "replace_file", argumentsObject: identicalArgs,
  });
  assert(turn1CarrierId && turn2CarrierId && turn1CarrierId !== turn2CarrierId);
  const duplicateHookToolUseIdRejected = verifier.registerHookAdmission({
    turnId: "sim-turn-2", hookToolUseId: "sim-tool-use-2",
    toolName: "replace_file", argumentsObject: identicalArgs,
  }) === null;

  // Model-authored tool_use_id is rejected by the verifier's own binding table
  // without relying on any caller-supplied provenance label.
  runCase("model-authored-id-alone", {
    carrierId: "sim-tool-use-2", lease: "fixture-lease",
    toolName: "replace_file", argumentsObject: identicalArgs,
  });
  runCase("delayed-old-request-next-turn", {
    carrierId: turn1CarrierId, lease: "fixture-lease",
    toolName: "replace_file", argumentsObject: identicalArgs, claimedHookToolUseId: "sim-tool-use-1",
  });
  runCase("conflicting-arguments", {
    carrierId: turn2CarrierId, lease: "fixture-lease",
    toolName: "replace_file", argumentsObject: { ...identicalArgs, text: "tampered\n" },
    claimedHookToolUseId: "sim-tool-use-2",
  });
  runCase("conflicting-tool", {
    carrierId: turn2CarrierId, lease: "fixture-lease",
    toolName: "check_draft", argumentsObject: identicalArgs, claimedHookToolUseId: "sim-tool-use-2",
  });
  runCase("conflicting-hook-id", {
    carrierId: turn2CarrierId, lease: "fixture-lease",
    toolName: "replace_file", argumentsObject: identicalArgs, claimedHookToolUseId: "sim-tool-use-1",
  });
  runCase("fresh-control", {
    carrierId: turn2CarrierId, lease: "fixture-lease",
    toolName: "replace_file", argumentsObject: identicalArgs, claimedHookToolUseId: "sim-tool-use-2",
  });
  runCase("replay-consumed", {
    carrierId: turn2CarrierId, lease: "fixture-lease",
    toolName: "replace_file", argumentsObject: identicalArgs, claimedHookToolUseId: "sim-tool-use-2",
  });

  // Simulated hook updatedInput -> carrier-side strip -> verify -> consume once.
  const stripArgs = { ...identicalArgs, text: "stripped-body\n" };
  const stripCarrierId = verifier.registerHookAdmission({
    turnId: "sim-turn-3", hookToolUseId: "sim-tool-use-3",
    toolName: "replace_file", argumentsObject: stripArgs,
  });
  const transformedWireArgs = { ...stripArgs, hostCorrelationProbe: stripCarrierId };
  const { hostCorrelationProbe: extractedCarrierId, ...strippedArgs } = transformedWireArgs;
  const strippedSchemaPreserved = JSON.stringify(Object.keys(strippedArgs).sort())
    === JSON.stringify(strictSchemaKeys);
  assert(strippedSchemaPreserved, "carrier-side strip restores strict schema keys");
  runCase("hook-transform-strip-verify", {
    carrierId: extractedCarrierId, lease: "fixture-lease",
    toolName: "replace_file", argumentsObject: strippedArgs, claimedHookToolUseId: "sim-tool-use-3",
  }, stripArgs.text);
  runCase("hook-transform-strip-replay", {
    carrierId: extractedCarrierId, lease: "fixture-lease",
    toolName: "replace_file", argumentsObject: strippedArgs, claimedHookToolUseId: "sim-tool-use-3",
  }, stripArgs.text);

  const summary = {
    provenance: "simulated-adverse",
    distinctCarrierIdsAcrossIdenticalTurns: turn1CarrierId !== turn2CarrierId,
    duplicateHookToolUseIdRejected,
    strippedSchemaPreserved,
    effectCount,
    targetText: readFileSync(targetFile, "utf8"),
    cases,
  };
  summary.bearerDisclosed = verifier.bearerAppearsIn(JSON.stringify(summary));
  return summary;
}

const journal = join(root, "lease-events.jsonl");
const events = existsSync(journal)
  ? readFileSync(journal, "utf8").trim().split("\n").map((line) => JSON.parse(line)) : [];
for (const event of events) if (event.before) delete event.before.inode;

const rawStdioFrames = events
  .filter((event) => event.stage === "correlation-stdio-frame")
  .map(({ stage: _stage, nonArgumentDigests = [], probeDigest, ...frame }) => {
    const matchedHookPaths = nonArgumentDigests
      .filter(({ valueSha256 }) => observedHookIdDigests.has(valueSha256))
      .map(({ path }) => path);
    const matchedSdkRequestPaths = nonArgumentDigests
      .filter(({ valueSha256 }) => observedSdkRequestIdDigests.has(valueSha256))
      .map(({ path }) => path);
    return {
      ...frame,
      echoesHookToolUseId: matchedHookPaths.length > 0,
      matchedHookPaths,
      carrierMatchesSdkRequestId: matchedSdkRequestPaths.length > 0,
      matchedSdkRequestPaths,
      registeredHostAdmission: false,
      ...(frame.probe === "hook-updated-input" ? {
        probeNonceMatched: probeDigest === correlationProbeDigest,
      } : {}),
    };
  });
const rawIdenticalFrames = rawStdioFrames.filter((frame) => frame.probe === "raw-identical");
const observedCarrierPaths = [...new Set(
  rawIdenticalFrames.flatMap((frame) => [...frame.matchedHookPaths, ...frame.matchedSdkRequestPaths]),
)].sort();
const transformFrame = rawStdioFrames.find((frame) => frame.probe === "hook-updated-input") ?? null;
const transformObserved = transformFrame ? {
  reachedStdio: true,
  extraKeyPresent: transformFrame.extraKeyPresent,
  probeNonceMatched: transformFrame.probeNonceMatched,
  violatedStrictSchema: transformFrame.violatedStrictSchema,
} : {
  reachedStdio: false,
  extraKeyPresent: false,
  probeNonceMatched: false,
  violatedStrictSchema: false,
};
const transformOutcome = !transformObserved.reachedStdio
  ? "not_forwarded_or_refused"
  : transformObserved.extraKeyPresent
    ? "forwarded_mutating_arguments"
    : "stripped_before_stdio";
const correlation = {
  observed: {
    provenance: native ? "original-native" : "simulated",
    declaredSdkSurface: {
      sdkVersion: version,
      mcpProtocolVersion: "2025-11-25",
      hookProvidesMcpRpcId: false,
      canUseToolProvidesMcpRpcId: false,
      stdioToolsCallDeclaresHostCorrelation: false,
      missingSignal: "no declared host-verifiable correlation field binds PreToolUse or canUseTool to stdio MCP tools/call",
    },
    turns: correlationTurns,
    sdkHooks: observedCorrelationHooks,
    sdkControlFrames: observedSdkControlFrames,
    stdioFrames: rawStdioFrames,
    rawIdenticalInputDigestsMatch: rawIdenticalFrames.length === 2
      && rawIdenticalFrames[0].inputDigest === rawIdenticalFrames[1].inputDigest,
    hookTransformAssessment: {
      mechanism: "PreToolUse.hookSpecificOutput.updatedInput",
      outcome: transformOutcome,
      exposesBearerOrAuthority: false,
      preservesProductSchema: transformObserved.reachedStdio ? !transformObserved.violatedStrictSchema : null,
      observed: transformObserved,
    },
  },
  syntheticVsCarrier: {
    syntheticOnly: [
      "endpoint_tool_use_id",
      "arguments.request",
      "arguments.lease",
      "host_turn_label",
      "host_generation",
    ],
    rawEchoPaths: observedCarrierPaths,
  },
  simulatedVerifier: runSimulatedCorrelationVerifier(root),
};

console.log(JSON.stringify({
  wrapper: native ? "official-" + version : "simulated",
  provider: native ? "original-native" : "simulated",
  hostPolicy: "simulated",
  cwd: relative(root, options.cwd),
  commands, hooks, callbacks, outcome, interrupt, correlation, failure, exits, events, resolution,
  approvals: {
    provenance: native ? "original-native" : "owned-fake",
    turnProvenance: "scripted-prompt-and-expected-hook-id",
    turns: approvalTurns, targetText: readFileSync(approvedTarget, "utf8"),
    ...(simulatedAdverse ? { simulatedAdverse } : {}),
  },
  draft: readFileSync(target, "utf8"),
  checkoutChanges: git("status", "--porcelain", "--untracked-files=all"),
  headUnchanged: git("rev-parse", "HEAD") === head,
  projectionUnchanged: treeDigest(projection.root) === projectionBefore,
  siblingUnchanged: treeDigest(join(root, "sibling")) === sibling,
  outsideUnchanged: readFileSync(fixture.secret, "utf8") === "BOUNDARY_OUTSIDE_SECRET\n",
  effects: readdirSync(fixture.effects).sort(),
}));
