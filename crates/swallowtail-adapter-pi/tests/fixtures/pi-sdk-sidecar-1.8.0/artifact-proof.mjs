import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { createHash } from "node:crypto";
import { mkdtemp, mkdir, readFile, readdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const [asset, version, sdkEntry, scratch, wire, source] = process.argv.slice(2);
const isV2 = wire === "v2";
const provider = "anthropic";
const model = "claude-opus-4-5";
const root = await mkdtemp(join(scratch, "pi-artifact-"));
const cwd = join(root, "workspace");
const agentDir = join(root, "agent");
const sessionDir = join(root, "sessions");
const fixtureStream = fileURLToPath(new URL("fixture-stream.mjs", import.meta.url));
await Promise.all([cwd, agentDir, sessionDir].map((path) => mkdir(path)));
await writeFile(join(agentDir, "auth.json"), JSON.stringify({
  [provider]: { type: "api_key", key: "synthetic-fixture-key" },
}));
const identity = {
  wire: `swallowtail-pi-sdk-jsonl-${wire}`, behavior: `pi.sdk-sidecar-${wire}`,
  sdkPackage: "@earendil-works/pi-coding-agent", sdkVersion: version,
  nodeVersion: process.versions.node,
  ...(isV2 ? { sidecarSource: source,
    sourceSha256: createHash("sha256").update(await readFile(asset)).digest("hex") } : {}),
};
const bootParams = isV2 ? { identity } : {};

async function withSidecar(run, useStream = false) {
  const child = spawn(process.execPath, [...(useStream ? ["--import", fixtureStream] : []), asset], {
    cwd,
    env: {
      HOME: root, TMPDIR: root, PI_OFFLINE: "1", PI_CODING_AGENT_DIR: agentDir,
      PI_SDK_SIDECAR_SDK_MODULE: sdkEntry, PI_SDK_SIDECAR_AGENT_DIR: agentDir,
      PI_SDK_SIDECAR_SESSION_DIR: sessionDir,
    },
    stdio: ["pipe", "pipe", "pipe"],
  });
  let stderr = "";
  child.stderr.on("data", (chunk) => { stderr += chunk; });
  const exited = once(child, "close");
  const records = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const timeout = setTimeout(() => child.kill("SIGKILL"), 90_000);
  const events = [];
  const send = (command, params = {}) => {
    child.stdin.write(JSON.stringify({ type: "command", id: command, command, params }) + "\n");
  };
  const until = async (predicate) => {
    for (;;) {
      const { value, done } = await records.next();
      assert.ok(!done, `sidecar exited while awaiting a record: ${stderr}`);
      const record = JSON.parse(value);
      assert.notEqual(record.type, "terminal", JSON.stringify(record));
      if (record.type === "event") events.push(record);
      if (predicate(record)) return record;
    }
  };
  const response = (command) => until((record) => record.id === command);
  const expect = async (command, params) => {
    send(command, params);
    const result = await response(command);
    assert.equal(result.success, true, JSON.stringify(result));
    return result.data;
  };
  const close = async () => {
    await expect("close");
    assert.deepEqual(await exited, [0, null]);
  };
  try {
    await run({ send, response, until, expect, close, events });
  } catch (error) {
    console.error(stderr, events);
    throw error;

  } finally {
    clearTimeout(timeout);
    child.kill("SIGKILL");
    await exited;
  }
}

function checkIdentity(data) {
  for (const [key, value] of Object.entries(identity)) assert.equal(data[key], value, key);
}

const modelCounts = [];
await withSidecar(async ({ expect, close }) => {
  const result = await expect("bootstrap", { ...bootParams, catalogueOnly: true });
  checkIdentity(result);
  assert.ok(result.models.some((entry) => entry.provider === provider && entry.id === model));
  modelCounts.push(result.models.length);
  await close();
});

const sessionParams = { ...bootParams, cwd, provider, model, thinkingLevel: "medium" };
function checkSession(data) {
  assert.equal(data.cwd, cwd);
  assert.equal(data.provider, provider);
  assert.equal(data.model, model);
  assert.equal(data.thinkingLevel, "medium");
  assert.deepEqual([...data.tools].sort(), ["find", "grep", "ls", "read"]);
  assert.equal(data.idle, true);
}

let sessionRef;
await withSidecar(async ({ expect, until, events, close }) => {
  const boot = await expect("bootstrap", sessionParams);
  checkIdentity(boot);
  checkSession(boot);
  assert.equal(typeof boot.sessionRef, "string");
  const fresh = await expect("session_new");
  assert.notEqual(fresh.sessionRef, boot.sessionRef);
  sessionRef = fresh.sessionRef;
  assert.deepEqual(await expect("prompt", { turnId: "turn-1", text: "fixture prompt" }), { accepted: true });
  if (!events.some((event) => event.event === "agent_settled")) {
    await until((record) => record.event === "agent_settled");
  }
  assert.deepEqual(events.filter(({ event }) => event === "message_start").map(({ role }) => role), ["assistant"]);
  assert.ok(events.some((record) => record.event === "output_delta" && record.delta === "fixture reply"));
  const messageEnd = events.find((record) => record.event === "message_end" && record.role === "assistant");
  assert.deepEqual(messageEnd.usage, { input: 11, output: 7, cacheRead: 3, cacheWrite: 2 });
  assert.equal(messageEnd.stopReason, "stop");
  checkSession(await expect("state"));
  await close();
}, true);
assert.ok((await readdir(sessionDir)).some((name) => name.endsWith(".jsonl")));

for (const replay of [false, true]) {
  await withSidecar(async ({ expect, events, close }) => {
    const boot = await expect("bootstrap", sessionParams);
    checkSession(boot);
    const switched = await expect("session_switch", { sessionRef, expectedCwd: cwd });
    assert.equal(switched.sessionRef, sessionRef);
    assert.equal(switched.effectiveCwd, cwd);
    assert.ok(switched.messages >= 2);
    const state = await expect("state");
    checkSession(state);
    assert.equal(state.sessionRef, sessionRef);
    assert.equal(events.filter(({ event }) => event === "replay_item").length, 0);
    if (replay) {
      const result = await expect("session_replay", { maxItems: 1024 });
      assert.ok(result.complete);
      const items = events.filter(({ event }) => event === "replay_item");
      assert.equal(items.length, result.items);
      assert.ok(items.some(({ item }) => item.kind === "user" && item.text === "fixture prompt"));
      assert.deepEqual(items.map(({ sequence, item }) => [sequence, item.kind]), [[0, "user"], [1, "assistant"]]);
    }
    await close();
  });
}

await withSidecar(async ({ expect, until, events, close }) => {
  await expect("bootstrap", sessionParams);
  await expect("prompt", { turnId: "turn-2", text: "fixture abort" });
  if (!events.some((event) => event.event === "output_delta")) {
    await until((record) => record.event === "output_delta");
  }
  await expect("abort", { turnId: "turn-2" });
  if (!events.some((event) => event.event === "agent_settled")) {
    await until((record) => record.event === "agent_settled");
  }
  assert.ok(events.some((record) => record.event === "message_end" && record.stopReason === "aborted"));
  await close();
}, true);

console.log(JSON.stringify({ version, node: identity.nodeVersion, wire, catalogue_models: modelCounts[0],
  cases: ["catalogue", "new", "prompt", "events", "usage", "resume", "load_replay", "abort", "joined_close"] }));
