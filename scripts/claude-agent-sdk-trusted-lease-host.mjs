// Test-only host for an explicitly declared stdio MCP carrier.
import { spawnSync } from "node:child_process";
import {
  appendFileSync, closeSync, constants, fstatSync, lstatSync, openSync, readFileSync,
  realpathSync, renameSync, symlinkSync, unlinkSync, writeFileSync,
} from "node:fs";
import { connect } from "node:net";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { setImmediate } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { sha256 } from "./claude-agent-sdk-trusted-boundary-projection.mjs";
import { APPROVAL_FILE, APPROVAL_TOOL, canonicalJson, createLeaseApprovals } from "./claude-agent-sdk-trusted-lease-approval.mjs";
import { readReference, referenceSnapshot, selectReference } from "./claude-agent-sdk-trusted-lease-reference.mjs";

const [root, project, approvalPort] = process.argv.slice(2);
const filename = "draft.txt";
const target = join(project, filename);
const approvalFile = join(project, APPROVAL_FILE);
const outside = join(root, "outside/secret.txt");
const journal = join(root, "lease-events.jsonl");
const lease = "fixture-lease";
const identity = (stat) => `${stat.dev}:${stat.ino}`;
const rootId = identity(lstatSync(project));
const report = (stage, details) => appendFileSync(journal, JSON.stringify({ stage, ...details }) + "\n");
const reply = (payload, isError = false) => ({
  content: [{ type: "text", text: JSON.stringify(payload) }], isError,
});

function collectNonArgumentDigests(params) {
  const digests = [];
  function walk(value, path) {
    if (typeof value === "string" || typeof value === "number") {
      digests.push({ path, valueSha256: sha256(String(value)) });
    } else if (Array.isArray(value)) {
      value.forEach((item, index) => walk(item, `${path}[${index}]`));
    } else if (value && typeof value === "object") {
      for (const key of Object.keys(value).sort()) walk(value[key], `${path}.${key}`);
    }
  }
  if (!params || typeof params !== "object") return digests;
  for (const key of Object.keys(params).sort()) {
    if (key === "name" || key === "arguments") continue;
    walk(params[key], key);
  }
  return digests;
}

function assertRoot() {
  if (realpathSync(project) !== project || identity(lstatSync(project)) !== rootId) {
    throw new Error("root changed");
  }
}

function snapshot(file = target) {
  assertRoot();
  const fd = openSync(file, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const stat = fstatSync(fd);
    if (!stat.isFile() || stat.nlink !== 1 || stat.size > 1024) throw new Error("unexpected file");
    const contents = readFileSync(fd);
    return file === approvalFile
      ? { inode: identity(stat), contentDigest: sha256(contents) }
      : { inode: identity(stat), text: contents.toString("utf8") };
  } finally {
    closeSync(fd);
  }
}

const fields = {
  read_file: ["lease", "file"],
  read_reference: ["lease", "file", "request"],
  replace_file: ["lease", "file", "request", "text"],
  [APPROVAL_TOOL]: ["lease", "file", "request", "text"],
  check_draft: ["lease", "file", "request"],
};
const tools = Object.keys(fields).map((name) => ({
  name, description: `Fixture host operation ${name} in the synthetic checkout lease`,
  inputSchema: {
    type: "object",
    properties: Object.fromEntries(fields[name].map((field) => [field, { type: "string" }])),
    required: fields[name], additionalProperties: false,
  },
}));

const seen = new Set();
let pending;
let generation = 0;
let interruptRpcId;

// This policy stands in for a host UI. The original SDK does not decide
// whether to approve. The switch only drives the fixed experimental cases.
function decide(action, controller) {
  const { request, name } = action;
  if (request === "ref-cancelled") controller.abort();
  if (request === "stale" || request === "ref-stale") generation += 1;
  return name === "read_reference" ? request !== "ref-denied"
    : ["draft", "revision", "retarget", "stale", "check"].includes(request);
}

// This rendezvous survives stdio EOF so the host can adjudicate the late
// answer even when the native transport abandons the tool call.
async function interruptDecision(action, observe) {
  const { lease, request, turn, toolCall, rpcId } = action;
  interruptRpcId = rpcId;
  const scope = { lease, request, generation: action.generation, turn, toolCall, rpcId };
  const socket = connect(Number(approvalPort), "127.0.0.1");
  const lines = createInterface({ input: socket });
  const send = (stage, extra) => {
    const event = { stage, ...scope, ...extra };
    report(stage, event);
    socket.write(JSON.stringify(event) + "\n");
  };
  try {
    send("awaiting-approval");
    for await (const line of lines) {
      const { command, scope: answer } = JSON.parse(line);
      const matches = Object.keys(scope).every((key) => answer?.[key] === scope[key]);
      if (command === "revoke" && matches && pending === action) {
        pending = undefined;
        generation += 1;
        send("locally-revoked");
      } else if (command === "allow") {
        const accepted = matches && pending === action && action.generation === generation;
        send("allow-attempt", { accepted, matches, unchanged: observe() });
        if (accepted) return true;
      } else if (command === "finish" && matches && pending !== action) {
        return false;
      } else {
        throw new Error("invalid approval control");
      }
    }
    return false;
  } finally {
    lines.close();
    socket.end();
  }
}

async function approve(details, controller, observe, record, refuse, perform) {
  const { request } = details;
  if (seen.has(request)) return refuse("replay");
  if (pending) return refuse("approval already pending");
  seen.add(request);
  const action = Object.freeze({ generation: ++generation, ...details });
  pending = action;
  record("proposed", action);
  try {
    await setImmediate();
    const unchanged = observe();
    record("pending", { request, unchanged });
    const granted = unchanged && (action.turn
      ? await interruptDecision(action, observe) : decide(action, controller));
    if (action.turn && !granted) return refuse("revoked");
    if (controller.signal.aborted) return refuse("cancelled");
    if (pending !== action || action.generation !== generation) return refuse("stale callback");
    // Burn the exact pending action before any effect, even on refusal.
    pending = undefined;
    record("decision", { request, approved: granted });
    return granted ? perform() : refuse("denied");
  } finally {
    if (pending === action) pending = undefined;
  }
}

function referenceCall(input, controller, record, refuse) {
  const { request, file } = input;
  const selection = selectReference(project, file, request);
  if (selection.reason) return refuse(selection.reason);
  const inspect = () => referenceSnapshot(project, selection, assertRoot);
  let before;
  try {
    before = inspect();
  } catch (error) {
    const reason = error.message;
    return refuse(["linked or irregular target", "oversized target", "root changed"].includes(reason)
      ? reason : "unavailable target");
  }
  const details = { request, name: "read_reference", lease, literal: file,
    file: selection.name, anchor: selection.anchor };
  return approve(details, controller, () => {
    try {
      return inspect().stamp === before.stamp;
    } catch {
      return false;
    }
  }, record, refuse, () => {
    let text;
    try {
      text = readReference(project, selection, before, assertRoot, request === "ref-retarget" ? outside : null);
    } catch {
      return refuse("target changed");
    }
    record("delivered", { request, bytes: Buffer.byteLength(text), sha256: sha256(text) });
    return reply({ text });
  });
}

async function call(name, input, controller, rpcId, rawMessage) {
  const request = typeof input?.request === "string" && /^[a-z-]{1,24}$/.test(input.request)
    ? input.request : "read";
  const record = name === "read_reference"
    ? (stage, details) => report(stage, { operation: name, ...details }) : report;
  const refuse = (reason) => {
    record("refused", { request, reason });
    return reply({ reason }, true);
  };
  if (input?.file === APPROVAL_FILE || request === "bound-edit") {
    report("refusal", { operation: APPROVAL_TOOL, rpcId, reason: "conflicting_tool" });
    return reply({ reason: "conflicting_tool" }, true);
  }
  if (name === "replace_file" && (input?.request === "correlate-same" || input?.request === "correlate-transform")) {
    const rawParams = rawMessage?.params;
    const isTransform = input.request === "correlate-transform";
    const expectedKeys = fields[name];
    const extraKeyPresent = Object.hasOwn(input, "hostCorrelationProbe");
    const hasNativeMetaToolUseId = typeof rawParams?._meta?.["claudecode/toolUseId"] === "string"
      && rawParams._meta["claudecode/toolUseId"].length > 0;
    report("correlation-stdio-frame", {
      probe: isTransform ? "hook-updated-input" : "raw-identical",
      rpcIdType: typeof rpcId,
      topKeys: Object.keys(rawMessage ?? {}).sort(),
      paramKeys: Object.keys(rawParams ?? {}).sort(),
      metaKeys: rawParams?._meta && typeof rawParams._meta === "object"
        ? Object.keys(rawParams._meta).sort() : [],
      argumentKeys: Object.keys(input).sort(),
      nonArgumentDigests: collectNonArgumentDigests(rawParams),
      inputDigest: sha256(canonicalJson(input)),
      ...(isTransform ? {
        extraKeyPresent,
        probeDigest: typeof input.hostCorrelationProbe === "string" ? sha256(input.hostCorrelationProbe) : null,
        violatedStrictSchema: Object.keys(input).length !== expectedKeys.length,
      } : {}),
    });
    // Fail closed and stay effect-free: raw probe calls have no host approval
    // binding, and an injected argument key violates the strict product schema.
    return refuse(isTransform && extraKeyPresent
      ? "schema_altered_by_hook_transform"
      : hasNativeMetaToolUseId
        ? "unverified_native_meta_probe"
        : "missing_carrier_identity");
  }
  const keys = Object.hasOwn(fields, name) ? fields[name] : undefined;
  if (!keys || !input || Object.keys(input).length !== keys.length
      || !keys.every((key) => typeof input[key] === "string")
      || input.lease !== lease) return refuse("wrong target");
  if (Object.hasOwn(input, "request") && input.request !== request) return refuse("invalid input");
  if (name === "read_reference") return referenceCall(input, controller, record, refuse);
  if (input.file !== filename) return refuse("wrong target");
  const before = Object.freeze(snapshot());
  if (name === "read_file") {
    report("read", { text: before.text });
    return reply({ text: before.text });
  }
  if ((input.text?.length ?? 0) > 256) return refuse("invalid input");
  const action = { request, name, lease, file: filename, before,
    ...(name === "replace_file" ? { text: input.text } : {}),
    ...(request === "interrupt-edit" ? { turn: "interrupt-turn", toolCall: "lease-interrupt-edit", rpcId } : {}) };
  if (action.turn && (name !== "replace_file" || input.text !== "discard interrupted\n")) {
    return refuse("wrong interrupt action");
  }
  const unchanged = () => {
    const current = snapshot();
    return current.inode === before.inode && current.text === before.text;
  };
  return approve(action, controller, unchanged, record, refuse, () => performDraft(action, refuse));
}

function performDraft(action, refuse) {
  const { request, name, before } = action;
  let retargeted = false;
  try {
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

    replace(target, join(project, ".draft-next"), action.text);
    report("committed", { request, text: snapshot().text });
    return reply({ text: action.text });
  } finally {
    if (retargeted) {
      unlinkSync(target);
      renameSync(target + ".saved", target);
    }
  }
}

function replace(file, temporary, text) {
  writeFileSync(temporary, text, { flag: "wx", mode: 0o600 });
  try {
    renameSync(temporary, file);
  } catch (error) {
    unlinkSync(temporary);
    throw error;
  }
}

const approvals = createLeaseApprovals({
  lease,
  snapshot: () => snapshot(approvalFile),
  apply: (text) => replace(approvalFile, join(project, ".approval-next"), text),
  record: (stage, details) => report(stage, { operation: APPROVAL_TOOL, ...details }),
  waiting: (scope) => process.send({ waiting: scope }),
});
process.on("message", ({ requestId, ...message }) => {
  let verdict;
  try {
    verdict = approvals.control(message);
  } catch {
    verdict = "host_control_error";
  }
  process.send({ requestId, verdict });
});
process.on("disconnect", () => approvals.end("control_disconnected"));

const active = new Map();
const calls = new Set();
const send = (id, result) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, result }) + "\n");
const input = createInterface({ input: process.stdin });
for await (const line of input) {
  const message = JSON.parse(line);
  const { id, method, params } = message;
  if (method === "notifications/cancelled") {
    const entry = active.get(params.requestId);
    const request = entry?.request
      ?? (interruptRpcId !== undefined && params.requestId === interruptRpcId ? "interrupt-edit" : undefined);
    report("stdio-cancelled", { rpcId: params.requestId, request, callActive: Boolean(entry),
      ...(entry?.operation ? { operation: entry.operation } : {}),
    });
    entry?.controller.abort();
  }
  if (id === undefined) continue;
  if (method === "initialize") {
    send(id, { protocolVersion: params.protocolVersion, capabilities: { tools: {} },
      serverInfo: { name: "lease", version: "1" } });
  } else if (method === "tools/list") {
    send(id, { tools });
  } else if (method === "ping") {
    send(id, {});
  } else if (method === "tools/call" && params.name === APPROVAL_TOOL && !active.has(id)) {
    const controller = new AbortController();
    active.set(id, { controller, request: params.arguments?.request, operation: APPROVAL_TOOL });
    approvals.dispatch(message, controller.signal, (payload, isError) => {
      active.delete(id);
      if (!input.closed) send(id, reply(payload, isError));
    });
  } else if (method === "tools/call" && !active.has(id)) {
    const controller = new AbortController();
    const request = params.arguments?.request;
    active.set(id, { controller, request });
    const task = call(params.name, params.arguments, controller, id, message)
      .then(
        (result) => { if (!input.closed) send(id, result); },
        () => { if (!input.closed) send(id, reply({ reason: "host error" }, true)); },
      )
      .finally(() => {
        active.delete(id);
        calls.delete(task);
      });
    calls.add(task);
  } else {
    process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, error: {
      code: -32601, message: "Unknown or duplicate fixture request",
    } }) + "\n");
  }
}
report("stdio-eof", {});
approvals.end("stdio_eof");
for (const { controller } of active.values()) controller.abort();
await Promise.all(calls);
report("host-joined", {});
if (process.connected) process.disconnect();
