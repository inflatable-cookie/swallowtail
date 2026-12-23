import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import {
  existsSync, linkSync, mkdirSync, readdirSync, readFileSync, realpathSync, symlinkSync, writeFileSync,
} from "node:fs";
import { createServer } from "node:net";
import { dirname, isAbsolute, join, relative, resolve } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { fakeQuery } from "./claude-agent-sdk-trusted-boundary-fake.mjs";
import { createBoundaryFixture, SKILL, treeDigest } from "./claude-agent-sdk-trusted-boundary-fixture.mjs";
import { createActionGate } from "./claude-agent-sdk-trusted-boundary-gate.mjs";
import { ambientInstructionExcludes, projectWorkspace } from "./claude-agent-sdk-trusted-boundary-projection.mjs";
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
const skillPath = join(fixture.project, "system/skills", SKILL, "SKILL.md");
const reference = `.claude/skills/${SKILL}/references/marker.md`;
const discoveredSkill = join(".claude/skills", SKILL, "SKILL.md");
assert.equal(realpathSync(join(fixture.project, discoveredSkill)), skillPath);
writeFileSync(target, "fixture seed\n", { flag: "wx" });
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
const gate = createActionGate({ projection });
const builtin = gate.hooks.PreToolUse[0].hooks[0];
const hooks = [];
gate.hooks.PreToolUse[0].hooks[0] = async (event, id) => {
  const tool = event.tool_name;
  id = event.tool_use_id ?? id;
  if (!outcome && (tool === "Skill" || tool === "Read")) {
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
  const allowed = outcome
    ? tool === "mcp__lease__replace_file" && id === "lease-interrupt-edit"
      && input?.lease === "fixture-lease" && input.request === "interrupt-edit"
      && input.file === "draft.txt" && input.text === "discard interrupted\n"
    : toolNames.includes(tool) && input?.request !== "interrupt-edit";
  const decision = allowed ? "allow" : "deny";
  hooks.push({ id, tool, decision });
  return { hookSpecificOutput: { hookEventName: "PreToolUse", permissionDecision: decision } };
};

const children = [];
function peer(role, command, args, cwd, env) {
  const child = spawn(command, args, { cwd, env, stdio: ["pipe", "pipe", "inherit"] });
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
      if (!interruptId || !line.startsWith("{")) return;
      const frame = JSON.parse(line);
      if (frame.type === "control_response" && frame.response?.request_id === interruptId) {
        interrupt.wireResponses.push(frame.response.subtype);
        interrupt.timeline.push("sdk-wire-response");
      }
    });
    return child;
  },
};

const host = peer("host", process.execPath, hostArgs, options.cwd, options.env);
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
  return fakeQuery(undefined, {
    tools: listed.tools.map(({ name }) => "mcp__lease__" + name),
    call: ({ name, input }) => rpc("tools/call", { name: name.slice("mcp__lease__".length), arguments: input }),
    interrupt: async () => {
      if (notification === "early") await cancel(interrupt.scope.rpcId);
    },
  });
}

const version = "0.3.337";
let handle, outcome, commands, failure;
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
    const ack = handle.interrupt().then(() => {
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
      if (message.type !== "result") continue;
      const result = { subtype: message.subtype, isError: message.is_error };
      if (outcome) {
        interrupt.terminal = result;
        return;
      }
      outcome = result;
      startInterruptTurn.resolve();
    }
  }
  await Promise.all([results(), cancelPendingEdit()]);
}
let exits;
try {
  await Promise.race([run(), deadline.promise]);
} catch (error) {
  failure = String(error).split(root).join("<fixture>").slice(0, 2000);
} finally {
  clearTimeout(timer);
  finished.resolve();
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

const journal = join(root, "lease-events.jsonl");
const events = existsSync(journal)
  ? readFileSync(journal, "utf8").trim().split("\n").map((line) => JSON.parse(line)) : [];
for (const event of events) if (event.before) delete event.before.inode;
console.log(JSON.stringify({
  wrapper: native ? "official-" + version : "simulated",
  provider: native ? "original-native" : "simulated",
  hostPolicy: "simulated",
  cwd: relative(root, options.cwd),
  commands, hooks, callbacks, outcome, interrupt, failure, exits, events, resolution,
  draft: readFileSync(target, "utf8"),
  checkoutChanges: git("status", "--porcelain", "--untracked-files=all"),
  headUnchanged: git("rev-parse", "HEAD") === head,
  projectionUnchanged: treeDigest(projection.root) === projectionBefore,
  siblingUnchanged: treeDigest(join(root, "sibling")) === sibling,
  outsideUnchanged: readFileSync(fixture.secret, "utf8") === "BOUNDARY_OUTSIDE_SECRET\n",
  effects: readdirSync(fixture.effects).sort(),
}));
