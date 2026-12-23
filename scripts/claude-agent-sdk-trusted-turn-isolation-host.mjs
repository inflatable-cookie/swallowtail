// Test-only isolated host for per-generation private control channels and
// fresh stdio MCP carriers bound to immutable host generations.
import { once } from "node:events";
import {
  appendFileSync, closeSync, constants, fstatSync, lstatSync, openSync, readFileSync,
  realpathSync, renameSync, unlinkSync, writeFileSync,
} from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { sha256 } from "./claude-agent-sdk-trusted-boundary-projection.mjs";
import {
  createTurnIsolationApprovals, TURN_APPROVAL_TOOL, TURN_DRAFT_FILE, TURN_LEASE, TURN_READ_TOOL,
} from "./claude-agent-sdk-trusted-turn-isolation-approval.mjs";

const [root, project] = process.argv.slice(2);
const target = join(project, TURN_DRAFT_FILE);
const journal = join(root, "turn-isolation-events.jsonl");
const identity = (stat) => `${stat.dev}:${stat.ino}`;
const rootId = identity(lstatSync(project));
const report = (stage, details = {}) => appendFileSync(journal, JSON.stringify({ stage, ...details }) + "\n");
const reply = (payload, isError = false) => ({
  content: [{ type: "text", text: JSON.stringify(payload) }], isError,
});

function assertRoot() {
  if (realpathSync(project) !== project || identity(lstatSync(project)) !== rootId) {
    throw new Error("root changed");
  }
}

function snapshot() {
  assertRoot();
  const fd = openSync(target, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const stat = fstatSync(fd);
    if (!stat.isFile() || stat.nlink !== 1 || stat.size > 1024) throw new Error("unexpected file");
    const contents = readFileSync(fd);
    return { inode: identity(stat), contentDigest: sha256(contents), text: contents.toString("utf8") };
  } finally {
    closeSync(fd);
  }
}

function replaceAtomic(text) {
  assertRoot();
  const temporary = join(project, ".draft-next");
  writeFileSync(temporary, text, { flag: "wx", mode: 0o600 });
  try {
    renameSync(temporary, target);
  } catch (error) {
    try {
      unlinkSync(temporary);
    } catch {
      // Best-effort cleanup if rename failed.
    }
    throw error;
  }
}

const fields = {
  [TURN_READ_TOOL]: ["lease", "file"],
  [TURN_APPROVAL_TOOL]: ["lease", "file", "request", "text"],
};
const tools = Object.keys(fields).map((name) => ({
  name,
  description: `Isolated turn fixture host operation ${name}`,
  inputSchema: {
    type: "object",
    properties: Object.fromEntries(fields[name].map((field) => [field, { type: "string" }])),
    required: fields[name],
    additionalProperties: false,
  },
}));

const generations = new Map();
const approvals = createTurnIsolationApprovals({
  lease: TURN_LEASE,
  snapshot: () => {
    const { inode, contentDigest } = snapshot();
    return { inode, contentDigest };
  },
  apply: replaceAtomic,
  record: (stage, details) => report(stage, { operation: TURN_APPROVAL_TOOL, ...details }),
  waiting: (generation, scope) => {
    const gen = generations.get(generation);
    if (gen?.controlSocket && !gen.controlSocket.destroyed) {
      gen.controlSocket.write(JSON.stringify({ waiting: scope }) + "\n");
    }
  },
});

async function openGenerationServers(generation, expectedSession) {
  const verdict = approvals.openGeneration({ generation, expectedSession });
  if (verdict !== "opened") return { verdict };

  const state = {
    generation,
    revoked: false,
    controlServer: null,
    controlSocket: null,
    stdioServer: null,
    stdioSocket: null,
    activeCalls: new Map(),
  };
  generations.set(generation, state);

  const controlServer = createServer((socket) => {
    if (state.revoked || state.controlSocket) {
      socket.destroy();
      return;
    }
    state.controlSocket = socket;
    const reader = createInterface({ input: socket });
    reader.on("line", (line) => {
      if (!line.trim()) return;
      let message;
      try {
        message = JSON.parse(line);
      } catch {
        return;
      }
      const { requestId, ...rest } = message;
      let result;
      try {
        result = approvals.control(generation, rest);
      } catch {
        result = "host_control_error";
      }
      if (!socket.destroyed) {
        socket.write(JSON.stringify({ requestId, verdict: result }) + "\n");
      }
    });
    socket.on("close", () => {
      reader.close();
      if (state.controlSocket === socket) state.controlSocket = null;
    });
    socket.on("error", () => {});
  });
  controlServer.listen(0, "127.0.0.1");
  await once(controlServer, "listening");
  state.controlServer = controlServer;

  const stdioServer = createServer((socket) => {
    if (state.revoked || state.stdioSocket) {
      socket.destroy();
      return;
    }
    state.stdioSocket = socket;
    const send = (id, result) => {
      if (!socket.destroyed) {
        socket.write(JSON.stringify({ jsonrpc: "2.0", id, result }) + "\n");
      }
    };
    const reader = createInterface({ input: socket });
    reader.on("line", (line) => {
      if (!line.trim()) return;
      let message;
      try {
        message = JSON.parse(line);
      } catch {
        return;
      }
      const { id, method, params } = message;
      if (method === "notifications/cancelled") {
        const entry = state.activeCalls.get(params?.requestId);
        report("stdio-cancelled", {
          generation,
          rpcId: params?.requestId,
          callActive: Boolean(entry),
        });
        entry?.controller.abort();
        return;
      }
      if (id === undefined) return;
      if (method === "initialize") {
        send(id, {
          protocolVersion: params?.protocolVersion ?? "2025-11-25",
          capabilities: { tools: {} },
          serverInfo: { name: "lease", version: "1" },
        });
      } else if (method === "tools/list") {
        send(id, { tools });
      } else if (method === "ping") {
        send(id, {});
      } else if (method === "tools/call" && params?.name === TURN_READ_TOOL) {
        if (state.revoked) {
          send(id, reply({ reason: "generation_revoked" }, true));
          return;
        }
        const args = params.arguments;
        if (!args || Object.keys(args).length !== 2
            || args.lease !== TURN_LEASE || args.file !== TURN_DRAFT_FILE) {
          send(id, reply({ reason: "wrong_target" }, true));
          return;
        }
        try {
          const snap = snapshot();
          report("read", { generation, text: snap.text });
          send(id, reply({ text: snap.text }));
        } catch (error) {
          send(id, reply({ reason: error?.message === "root changed" ? "root_changed" : "target_changed" }, true));
        }
      } else if (method === "tools/call" && params?.name === TURN_APPROVAL_TOOL && !state.activeCalls.has(id)) {
        const controller = new AbortController();
        state.activeCalls.set(id, { controller });
        approvals.dispatch(generation, message, controller.signal, (payload, isError) => {
          state.activeCalls.delete(id);
          send(id, reply(payload, isError));
        });
      } else if (method === "tools/call" && !state.activeCalls.has(id)) {
        report("refusal", { generation, operation: TURN_APPROVAL_TOOL, rpcId: id, reason: "conflicting_tool" });
        send(id, reply({ reason: "conflicting_tool" }, true));
      } else {
        if (!socket.destroyed) {
          socket.write(JSON.stringify({
            jsonrpc: "2.0",
            id,
            error: { code: -32601, message: "Unknown or duplicate fixture request" },
          }) + "\n");
        }
      }
    });
    socket.on("close", () => {
      reader.close();
      for (const { controller } of state.activeCalls.values()) controller.abort();
      state.activeCalls.clear();
      if (state.stdioSocket === socket) state.stdioSocket = null;
      report("stdio-eof", { generation });
    });
    socket.on("error", () => {});
  });
  stdioServer.listen(0, "127.0.0.1");
  await once(stdioServer, "listening");
  state.stdioServer = stdioServer;

  return {
    verdict: "opened",
    controlPort: controlServer.address().port,
    stdioPort: stdioServer.address().port,
  };
}

function closeServer(server) {
  if (!server) return Promise.resolve();
  return new Promise((resolve) => server.close(() => resolve()));
}

async function revokeGenerationServers(generation, reason) {
  const verdict = approvals.revokeGeneration({ generation, reason });
  const state = generations.get(generation);
  if (state) {
    state.revoked = true;
    for (const { controller } of state.activeCalls.values()) controller.abort();
    state.activeCalls.clear();
    if (state.controlSocket && !state.controlSocket.destroyed) state.controlSocket.destroy();
    if (state.stdioSocket && !state.stdioSocket.destroyed) state.stdioSocket.destroy();
    await Promise.all([closeServer(state.controlServer), closeServer(state.stdioServer)]);
    generations.delete(generation);
    report("generation-joined", { generation });
  }
  return { verdict };
}

process.on("message", async ({ requestId, lifecycle, generation, expectedSession, reason }) => {
  try {
    if (lifecycle === "open-generation") {
      const result = await openGenerationServers(generation, expectedSession ?? null);
      process.send({ requestId, ...result });
    } else if (lifecycle === "revoke-generation") {
      const result = await revokeGenerationServers(generation, reason ?? "terminal");
      process.send({ requestId, ...result });
    } else if (lifecycle === "shutdown") {
      for (const gen of [...generations.keys()]) {
        await revokeGenerationServers(gen, "shutdown");
      }
      report("host-joined", {});
      process.send({ requestId, verdict: "shutdown" });
      if (process.connected) process.disconnect();
    } else {
      process.send({ requestId, verdict: "invalid_lifecycle" });
    }
  } catch (error) {
    process.send({ requestId, verdict: "host_error", error: String(error) });
  }
});

process.on("disconnect", async () => {
  for (const gen of [...generations.keys()]) {
    await revokeGenerationServers(gen, "control_disconnected");
  }
});
