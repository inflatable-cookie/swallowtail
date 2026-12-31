// Runs the shipped sidecar unchanged. Only fixture transport is injected into
// the exact native spawn; permission/mapping/lifecycle guards stay in product.
import cp from "node:child_process";
import { syncBuiltinESMExports } from "node:module";
import { PassThrough } from "node:stream";
import { readFileSync, writeFileSync, renameSync, existsSync } from "node:fs";
import { pathToFileURL } from "node:url";
const config = JSON.parse(readFileSync(process.argv[2], "utf8"));
const events = [], children = [];
function saveObservation(value) {
  const next = config.observation + ".next";
  writeFileSync(next, JSON.stringify(value));
  renameSync(next, config.observation);
}
function observeNativeOutput(stream, observe) {
  let pending = "";
  const push = stream.push;
  stream.push = function (chunk, encoding) {
    if (chunk === null) return push.call(this, chunk, encoding);
    pending += chunk.toString();
    let end;
    while ((end = pending.indexOf("\n")) !== -1) {
      const line = pending.slice(0, end);
      pending = pending.slice(end + 1);
      let record;
      try { record = JSON.parse(line); } catch { continue; }
      observe(record);
    }
    if (pending.length > 1048576) pending = "";
    return push.call(this, chunk, encoding);
  };
}
function observeMcpStatus(record) {
  const rows = record?.response?.response?.mcpServers;
  if (!Array.isArray(rows)) return;
  const shape = rows.map((row) => ({
    selected: row?.name === "fixture",
    keys: Object.keys(row ?? {}).sort(),
    status: ["connected", "pending", "failed", "disabled", "needs-auth"].includes(row?.status)
      ? row.status : "other",
  }));
  events.push({event:"native_mcp_status", rows:shape});
  // A rejected open can stop the sidecar before its exit observer runs.
  saveObservation({events});
}

function observeResumeInput(stream) {
  let pending = "";
  const write = stream.write;
  stream.write = function (chunk, ...args) {
    pending += chunk.toString();
    let end;
    while ((end = pending.indexOf("\n")) !== -1) {
      const line = pending.slice(0, end);
      pending = pending.slice(end + 1);
      const record = JSON.parse(line);
      if (record.type === "user") {
        events.push(config.preparedDraft
          ? { event: "native_user_frame", prompt: record.message?.content }
          : { event: "native_user_frame" });
      }
    }
    if (pending.length > 1048576) pending = "";
    return write.call(this, chunk, ...args);
  };
}

const originalSpawn = cp.spawn;
cp.spawn = (command, args, options) => {
  if (config.registeredDraft && config.ownedFake && command === config.courier) {
    return originalSpawn(command, args, options);
  }
  if (command !== config.native) throw new Error("unexpected sidecar child");
  events.push({ event: "spawn", command, args, envKeys: Object.keys(options.env).sort(),
    ...(config.preparedDraft ? { cwd: options.cwd } : {}) });
  const child = originalSpawn(command, args, { ...options, env: { ...options.env,
    ANTHROPIC_API_KEY: "owned-fixture-key",
    ANTHROPIC_BASE_URL: config.environment.ANTHROPIC_BASE_URL,
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1", DISABLE_AUTOUPDATER: "1" } });
  if (config.case.startsWith("mcp-")) observeNativeOutput(child.stdout, observeMcpStatus);
  if (config.preparedDraft) {
    observeResumeInput(child.stdin);
    observeNativeOutput(child.stdout, (record) => {
      const commands = record.response?.response?.commands;
      if (Array.isArray(commands)) {
        events.push({ event: "native_commands", commands: commands.map(({ name }) => name) });
      }
      if (config.registeredDraft && record.type === "system"
          && ["hook_started", "hook_progress", "hook_response"].includes(record.subtype)) {
        events.push({ event: "native_hook_frame", subtype: record.subtype });
      }
      if (record.type === "system" && record.subtype === "init") {
        events.push({ event: "native_init", commands: record.slash_commands ?? [],
          session: record.session_id, ...(config.registeredDraft ? {
            tools: record.tools ?? [], mcp: (record.mcp_servers ?? []).map(({ name, status }) => ({ name, status })),
          } : {}) });
      }
      if (record.type === "result") {
        events.push({ event: "native_result", session: record.session_id,
          subtype: record.subtype, isError: record.is_error });
      }
    });
  }
  if (config.case === "resume-control") {
    observeResumeInput(child.stdin);
    observeNativeOutput(child.stdout, (record) => {
      if (record.type === "system" && record.subtype === "init") {
        events.push({event:"native_init", ownedApiKeySource: record.apiKeySource === "ANTHROPIC_API_KEY"});
      }
    });
  }
  const observed = { child, closed: false, exited: false, stderr: "" };
  child.once("exit", (code, signal) => {
    observed.exited = true;
    events.push({event:"native_exit",code,signal,pid:child.pid});
  });
  observed.wait = new Promise((resolve) => child.once("close", (code, signal) => {
    observed.closed = true; events.push({ event: "native_close", code, signal, pid: child.pid }); resolve();
  }));
  child.stderr.on("data", (data) => { if (observed.stderr.length < 32768) observed.stderr += data.toString(); });
  children.push(observed);
  return child;
};
syncBuiltinESMExports();
if (process.argv[3] === "--prepared") {
  const output = process.stdout.write.bind(process.stdout);
  const savePrepared = () => saveObservation({
    events, children: children.length, allWaited: children.every((child) => child.exited),
  });
  let closed = false;
  let pending = "";
  process.stdout.write = (chunk, ...args) => {
    pending += chunk.toString();
    while (pending.includes("\n")) {
      const end = pending.indexOf("\n");
      const record = JSON.parse(pending.slice(0, end));
      pending = pending.slice(end+1);
      events.push({ event: "wire", ...record });
      // The host can reap the sidecar as soon as it reads the close receipt.
      if (record.type === "response" && record.command === "close") {
        savePrepared();
        closed = true;
      }
    }
    return output(chunk, ...args);
  };
  process.on("exit", () => { if (!closed) savePrepared(); });
  await import(pathToFileURL(config.sidecar).href);
} else {
const input = new PassThrough();
Object.defineProperty(process, "stdin", { value: input });
const output = process.stdout.write.bind(process.stdout);
let pending = "", failure, closeResponse, cancellation;
let complete;
const finished = new Promise((resolve) => { complete = resolve; });
const send = (id, command, params = {}) => input.write(JSON.stringify({ type: "command", id, command, params }) + "\n");
process.stdout.write = (chunk, ...args) => {
  pending += chunk.toString();
  while (pending.includes("\n")) {
    const end = pending.indexOf("\n");
    const record = JSON.parse(pending.slice(0, end)); pending = pending.slice(end + 1);
    events.push({ event: "wire", ...record });
    process.stderr.write(JSON.stringify(record) + "\n");
    queueMicrotask(() => {
      if (record.type === "response" && record.id === "open") {
        if (!record.success) { failure = JSON.stringify(record); send("close", "close", { joinBoundMs: 5000 }); }
        else {
          events.push({ event: "initialized" });
          const turnId = "owned-fixture-turn";
          send("query", "query", { turnId, text: "Use the owned fixture tool and continue." });
          if (config.case === "cancel") {
            cancellation = setTimeout(() => send("cancel", "interrupt", { turnId }), 1000);
          }
        }
      }
      if (record.type === "response" && !record.success && !["open", "close"].includes(record.id)) {
        failure = JSON.stringify(record); send("close", "close", { joinBoundMs: 5000 });
      }
      if (record.type === "callback") {
        const effectBeforePermission = existsSync(config.effect);
        events.push({ event: "callback", toolName: record.toolName, effectBeforePermission });
        if (effectBeforePermission) failure = "effect before permission";
        input.write(JSON.stringify({ type: "callback_response", id: record.id,
          decision: config.case === "allow" ? "allow" : "deny" }) + "\n");
      }
      if (record.type === "event" && record.event === "turn_ended") {
        clearTimeout(cancellation);
        send("close", "close", { joinBoundMs: 5000 });
      }
      if (record.type === "response" && record.id === "close") {
        closeResponse = record;
        input.end(); complete();
      }
    });
  }
  const callback = args.at(-1);
  if (typeof callback === "function") queueMicrotask(callback);
  return true;
};
process.env.CLAUDE_AGENT_SDK_SIDECAR_SDK_MODULE = config.sdk;
process.env.CLAUDE_AGENT_SDK_SIDECAR_NATIVE_BINARY = config.native;
process.env.CLAUDE_AGENT_SDK_SIDECAR_MANIFEST = config.manifest;
process.exit = (code) => { process.exitCode = code; input.end(); complete(); };
await import(pathToFileURL(config.sidecar).href);
send("open", "open", { cwd: config.workspace, model: "claude-sonnet-5-20250929",
  tools: ["Write"], permissionMode: "default", expectedSdkVersion: config.sdkVersion,
  expectedNativeVersion: config.nativeVersion });
await finished;
for (const observed of children) {
  if (!observed.closed) {
    const timer = setTimeout(() => observed.child.kill("SIGKILL"), 5000);
    await observed.wait; clearTimeout(timer);
  }
  events.push({ event: "stderr", text: observed.stderr });
}
output(JSON.stringify({ events, failure, closeResponse, children: children.length,
  allClosed: children.every((child) => child.closed) }) + "\n");
if (failure) process.exitCode = 1;

}
