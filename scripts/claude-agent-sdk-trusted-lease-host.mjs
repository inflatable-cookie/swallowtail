// Test-only host for an explicitly declared stdio MCP carrier.
import { spawnSync } from "node:child_process";
import {
  appendFileSync, closeSync, constants, fstatSync, lstatSync, openSync, readFileSync,
  realpathSync, renameSync, symlinkSync, unlinkSync, writeFileSync,
} from "node:fs";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { setImmediate } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const [root, project] = process.argv.slice(2);
const filename = "draft.txt";
const target = join(project, filename);
const outside = join(root, "outside/secret.txt");
const journal = join(root, "lease-events.jsonl");
const lease = "fixture-lease";
const identity = (stat) => `${stat.dev}:${stat.ino}`;
const rootId = identity(lstatSync(project));
const report = (stage, details) => appendFileSync(journal, JSON.stringify({ stage, ...details }) + "\n");
const reply = (payload, isError = false) => ({
  content: [{ type: "text", text: JSON.stringify(payload) }], isError,
});

function snapshot() {
  if (realpathSync(project) !== project || identity(lstatSync(project)) !== rootId) {
    throw new Error("root changed");
  }
  const fd = openSync(target, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const stat = fstatSync(fd);
    if (!stat.isFile() || stat.nlink !== 1 || stat.size > 1024) throw new Error("unexpected file");
    return { inode: identity(stat), text: readFileSync(fd, "utf8") };
  } finally {
    closeSync(fd);
  }
}

const names = ["read_file", "replace_file", "check_draft"];
const fields = {
  read_file: ["lease", "file"],
  replace_file: ["lease", "file", "request", "text"],
  check_draft: ["lease", "file", "request"],
};
const tools = names.map((name) => ({
  name, description: `Fixture host operation ${name} on the leased draft`,
  inputSchema: {
    type: "object",
    properties: Object.fromEntries(fields[name].map((field) => [field, { type: "string" }])),
    required: fields[name], additionalProperties: false,
  },
}));

const seen = new Set();
let pending;
let generation = 0;

// This policy stands in for a host UI. The original SDK does not decide
// whether to approve. The switch only drives the fixed experimental cases.
async function decide(action, controller) {
  await setImmediate();
  const current = snapshot();
  const unchanged = current.inode === action.before.inode && current.text === action.before.text;
  report("pending", { request: action.request, unchanged });
  if (!unchanged || action.request === "denied") return false;
  if (action.request === "cancelled") controller.abort();
  if (action.request === "stale") generation += 1;
  return ["draft", "revision", "retarget", "stale", "cancelled", "check"].includes(action.request);
}

async function call(name, input, controller) {
  const request = input?.request ?? "read";
  const refuse = (reason) => {
    report("refused", { request, reason });
    return reply({ reason }, true);
  };
  const keys = fields[name];
  if (!keys || !input || Object.keys(input).length !== keys.length
      || !keys.every((key) => typeof input[key] === "string")
      || input.file !== filename || input.lease !== lease) return refuse("wrong target");
  const before = Object.freeze(snapshot());
  if (name === "read_file") {
    report("read", { text: before.text });
    return reply({ text: before.text });
  }
  if (!/^[a-z-]{1,24}$/.test(request) || (input.text?.length ?? 0) > 256) return refuse("invalid input");
  if (seen.has(request)) return refuse("replay");
  if (pending) return refuse("approval already pending");
  seen.add(request);
  const action = Object.freeze({ generation: ++generation, request, name, lease, file: filename, before,
    ...(name === "replace_file" ? { text: input.text } : {}) });
  pending = action;
  report("proposed", action);
  let retargeted = false;
  try {
    const granted = await decide(action, controller);
    if (controller.signal.aborted) return refuse("cancelled");
    if (pending !== action || action.generation !== generation) return refuse("stale callback");
    // Burn the exact pending action before any effect, even on refusal.
    pending = undefined;
    report("decision", { request, approved: granted });
    if (!granted) return refuse("denied");

    if (request === "retarget") {
      renameSync(target, target + ".saved");
      retargeted = true;
      symlinkSync(outside, target);
    }
    let current;
    try {
      current = snapshot();
    } catch {
      return refuse("target changed");
    }
    if (current.inode !== before.inode || current.text !== before.text) return refuse("target changed");

    if (name === "check_draft") {
      const cli = fileURLToPath(new URL("./claude-agent-sdk-trusted-lease-cli.mjs", import.meta.url));
      const result = spawnSync(process.execPath, [cli], {
        cwd: project, env: {}, encoding: "utf8", timeout: 1_500, maxBuffer: 1024,
      });
      if (result.status !== 0 || result.error) return refuse("fixture CLI failed");
      const checked = JSON.parse(result.stdout);
      report("executed", { request, cli: "check-draft", ...checked });
      return reply(checked);
    }

    const temporary = join(project, ".draft-next");
    writeFileSync(temporary, action.text, { flag: "wx", mode: 0o600 });
    try {
      renameSync(temporary, target);
    } catch (error) {
      unlinkSync(temporary);
      throw error;
    }
    report("committed", { request, text: snapshot().text });
    return reply({ text: action.text });
  } finally {
    if (pending === action) pending = undefined;
    if (retargeted) {
      unlinkSync(target);
      renameSync(target + ".saved", target);
    }
  }
}

const active = new Map();
const send = (id, result) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, result }) + "\n");
const input = createInterface({ input: process.stdin });
for await (const line of input) {
  const message = JSON.parse(line);
  const { id, method, params } = message;
  if (method === "notifications/cancelled") active.get(params.requestId)?.abort();
  if (id === undefined) continue;
  if (method === "initialize") {
    send(id, { protocolVersion: params.protocolVersion, capabilities: { tools: {} },
      serverInfo: { name: "lease", version: "1" } });
  } else if (method === "tools/list") {
    send(id, { tools });
  } else if (method === "tools/call" && !active.has(id)) {
    const controller = new AbortController();
    active.set(id, controller);
    call(params.name, params.arguments, controller)
      .then((result) => send(id, result), () => send(id, reply({ reason: "host error" }, true)))
      .finally(() => active.delete(id));
  } else {
    process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, error: {
      code: -32601, message: "Unknown or duplicate fixture request",
    } }) + "\n");
  }
}
for (const controller of active.values()) controller.abort();
