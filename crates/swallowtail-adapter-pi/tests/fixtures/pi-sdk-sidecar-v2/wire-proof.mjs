import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { provisionSdk } from "./provision-sdk.mjs";

const [v2Asset, scratch, v1Asset] = process.argv.slice(2);
const corpus = JSON.parse(await readFile(new URL("protocol.json", import.meta.url)));
const results = (await readFile(new URL("results.jsonl", import.meta.url), "utf8"))
  .trimEnd().split("\n").map((line) => JSON.parse(line));
const result = (key) => results.find((record) => (record.failure?.code ?? record.id) === key);
const identity = { ...corpus.bootstrap_identity, nodeVersion: process.versions.node };
assert.ok(corpus.node_versions.includes(identity.nodeVersion));

function command(id, name, params = {}) {
  if (name === "prompt") params = { ...params, turnId: id };
  return Buffer.from(JSON.stringify({ type: "command", id, command: name, params }) + "\n");
}

function boundedPrompt(extra = "") {
  const overhead = command("prompt", "prompt", { text: "" }).length;
  const budget = corpus.command_record_bytes - overhead;
  const text = "x".repeat(budget % 2) + "é".repeat(Math.floor(budget / 2)) + extra;
  return command("prompt", "prompt", { text });
}

async function withSidecar(run, {
  split = false,
  asset = v2Asset,
  sdkVersion = identity.sdkVersion,
  sdkOptions,
  failure,
} = {}) {
  const root = await mkdtemp(join(scratch, "pi-framing-"));
  try {
    const cwd = join(root, "workspace");
    await mkdir(cwd);
    const sdk = await provisionSdk(root, sdkOptions);
    const child = spawn(process.execPath, [asset], {
      cwd,
      env: {
        PI_SDK_SIDECAR_SDK_MODULE: sdk,
        PI_SDK_SIDECAR_AGENT_DIR: root,
        PI_SDK_SIDECAR_SESSION_DIR: root,
        PI_FIXTURE_SPLIT: split ? "1" : "",
      },
      stdio: ["pipe", "pipe", "pipe"],
    });
    const exited = once(child, "close");
    const stdout = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
    const stderr = createInterface({ input: child.stderr })[Symbol.asyncIterator]();
    const guard = setTimeout(() => child.kill("SIGKILL"), 10_000);
    const next = async () => {
      const line = await stdout.next();
      assert.equal(line.done, false, "expected one sidecar record");
      assert.ok(Buffer.byteLength(line.value) + 1 <= corpus.output_record_bytes);
      return JSON.parse(line.value);
    };
    const write = (bytes) => new Promise((resolve, reject) => {
      child.stdin.write(bytes, (error) => error ? reject(error) : resolve());
    });
    try {
      await write(command("bootstrap", "bootstrap", {
        cwd, provider: "fixture-provider", model: "fixture-model",
        ...(asset === v2Asset ? { identity: { ...identity, sdkVersion } } : {}),
      }));
      const boot = await next();
      if (failure) {
        assert.equal(boot.success, false);
        assert.equal(boot.failure.code, failure);
        await run({ root });
        return;
      }
      assert.equal(boot.success, true, JSON.stringify(boot));
      assert.equal(boot.data.sdkVersion, sdkVersion);
      if (asset === v2Asset) {
        for (const [key, value] of Object.entries({ ...identity, sdkVersion })) {
          assert.equal(boot.data[key], value, key);
        }
      }
      await run({ write, next, stdout, stderr, exited, root });
    } finally {
      clearTimeout(guard);
      child.kill("SIGKILL");
      await exited;
    }
  } finally {
    await rm(root, { recursive: true, force: true });
  }
}

async function writeSplit(process, bytes) {
  const at = bytes.lastIndexOf(0xc3) + 1;
  await process.write(bytes.subarray(0, at));
  // The owned SDK observes a real stdin data event ending mid-codepoint.
  assert.deepEqual(await process.stderr.next(), { value: "split", done: false });
  await process.write(bytes.subarray(at));
}

async function closeCleanly(process) {
  await process.write(command("close", "close"));
  for (;;) {
    const record = await process.next();
    if (record.id === "close") {
      assert.deepEqual(record, result("close"));
      break;
    }
  }
  assert.deepEqual(await process.exited, [0, null]);
  assert.equal((await readFile(join(process.root, "effects"), "utf8")).endsWith("dispose\n"), true);
}

async function terminalOnly(process, code) {
  const terminal = await process.next();
  assert.deepEqual(terminal, result(code));
  assert.equal((await process.stdout.next()).done, true);
  assert.deepEqual(await process.exited, [1, null]);
}

await withSidecar(async (process) => {
  const limit = boundedPrompt();
  assert.equal(limit.length, corpus.command_record_bytes);
  await writeSplit(process, limit);
  for (;;) {
    const record = await process.next();
    if (record.id === "prompt") {
      assert.deepEqual(record, result("prompt"));
      break;
    }
  }
  await closeCleanly(process);
}, { split: true });

for (const includeLf of [true, false]) {
  await withSidecar(async (process) => {
    const over = boundedPrompt("x");
    assert.equal(over.length, corpus.command_record_bytes + 1);
    await writeSplit(process, includeLf ? over : over.subarray(0, -1));
    await terminalOnly(process, "record_too_large");
    assert.equal((await readFile(join(process.root, "effects"), "utf8")).includes("prompt"), false);
  }, { split: true });
}

await withSidecar(async (process) => {
  await process.write(Buffer.from("{bad json}\n\n{}\n"));
  await terminalOnly(process, "malformed_json");
});

await withSidecar(async (process) => {
  await process.write(command("prompt", "prompt", { text: "output over limit" }));
  // A response can race the oversized event's failure. The event itself
  // must never reach the wire.
  const first = await process.next();
  const terminal = first.type === "response" ? await process.next() : first;
  assert.deepEqual(terminal, result("write_failed"));
  assert.equal((await process.stdout.next()).done, true);
  assert.deepEqual(await process.exited, [1, null]);
});

await withSidecar(async (process) => {
  await process.write(command("prompt", "prompt", { text: "replay over limit" }));
  while ((await process.next()).id !== "prompt") {
    // Consume the settled-turn events before the prompt acknowledgement.
  }
  await process.write(command("replay", "session_replay", { maxItems: corpus.replay_items }));
  assert.deepEqual(await process.next(), result("replay_item_too_large"));
  await closeCleanly(process);
});

await withSidecar(async (process) => {
  await process.write(command("prompt", "prompt", { text: "reject before preflight" }));
  assert.deepEqual(await process.next(), result("prompt_rejected"));
  await closeCleanly(process);
});

for (const asset of [v1Asset, v2Asset]) {
  for (const [sdkOptions, sdkVersion] of [
    [{ coreVersion: "1.8.0", version: "1.2.0" }, "1.2.0"],
    [{ nestedAiVersion: "1.8.0", version: "1.2.0" }, "1.2.0"],
  ]) {
    await withSidecar(async ({ root }) => {
      await assert.rejects(readFile(join(root, "effects")), { code: "ENOENT" });
    }, { asset, sdkOptions, sdkVersion, failure: "sdk_dependency_mismatch" });
  }

  for (const [text, count] of [
    ["replay at item limit", corpus.replay_items],
    ["replay too many items", 0],
  ]) {
    await withSidecar(async (process) => {
      await process.write(command("prompt", "prompt", { text }));
      while ((await process.next()).id !== "prompt") {
        // Drain prompt events before checking the replay.
      }
      await process.write(command("replay", "session_replay", { maxItems: corpus.replay_items }));
      for (let sequence = 0; sequence < count; sequence += 1) {
        assert.deepEqual(await process.next(), {
          type: "event", event: "replay_item", sequence, item: { kind: "user", text: "x", images: 0 },
        });
      }
      const response = await process.next();
      if (count === 0) {
        assert.deepEqual(response, result("replay_overflow"));
      } else {
        assert.deepEqual(response, {
          type: "response", id: "replay", command: "session_replay", success: true,
          data: { items: count, complete: true },
        });
      }
      await closeCleanly(process);
    }, { asset });
  }
}

for (const asset of [v1Asset, v2Asset]) {
  await withSidecar(async (process) => {
    async function until(predicate) {
      for (;;) {
        const record = await process.next();
        if (predicate(record)) return record;
      }
    }

    await process.write(command("first", "prompt", { text: "hold-abort" }));
    assert.equal((await until((record) => record.id === "first")).success, true);
    await process.write(command("abort", "abort", { turnId: "first" }));
    await until((record) => record.event === "agent_settled");
    await process.write(command("too-early", "prompt", { text: "complete" }));
    assert.equal((await until((record) => record.id === "too-early")).failure.code, "turn_active");
    await writeFile(join(process.root, "release-abort"), "");
    assert.equal((await until((record) => record.id === "abort")).success, true);

    await process.write(command("second", "prompt", { text: "hold-successor" }));
    assert.equal((await until((record) => record.id === "second")).success, true);
    for (const name of ["abort", "steer", "follow_up"]) {
      const id = `stale-${name}`;
      const params = name === "abort" ? {} : { text: "stale" };
      await process.write(command(id, name, { ...params, turnId: "first" }));
      assert.equal((await until((record) => record.id === id)).failure.code, "turn_released");
    }
    await writeFile(join(process.root, "finish-successor"), "");
    await until((record) => record.event === "agent_settled");
    await closeCleanly(process);
    assert.equal(await readFile(join(process.root, "effects"), "utf8"),
      "import\nmodel-runtime\nprompt\nabort\nprompt\ndispose\n");
  }, { asset });
}

await withSidecar(async ({ root }) => {
  assert.equal(await readFile(join(root, "effects"), "utf8"), "import\n");
}, { sdkOptions: { reportedVersion: "1.7.0" }, failure: "sdk_version_mismatch" });

for (const sdkVersion of ["1.2.0", "1.8.1"]) {
  await withSidecar(async ({ root }) => {
    await assert.rejects(readFile(join(root, "effects")), { code: "ENOENT" });
  }, { sdkVersion, failure: "sdk_version_mismatch" });
}
