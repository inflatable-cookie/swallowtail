// Test-only isolated host for continuing-query prompt provenance experiments.
// Exposes one session-lived stdio MCP server and one private parent-only IPC
// control channel; all admissions are keyed strictly by host-supplied
// promptUuid rather than active-turn lookup or arrival order.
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
  createPromptProvenanceApprovals, findPromptUuidPaths, PROVENANCE_ADVERSE_FILE,
  PROVENANCE_APPROVAL_TOOL, PROVENANCE_DRAFT_FILE, PROVENANCE_LEASE, PROVENANCE_READ_TOOL,
} from "./claude-agent-sdk-trusted-prompt-provenance-approval.mjs";

const [root, project] = process.argv.slice(2);
const journal = join(root, "prompt-provenance-events.jsonl");
const identity = (stat) => `${stat.dev}:${stat.ino}`;
const rootId = identity(lstatSync(project));
const report = (stage, details = {}) => appendFileSync(journal, JSON.stringify({ stage, ...details }) + "\n");
const reply = (payload, isError = false) => ({
  content: [{ type: "text", text: JSON.stringify(payload) }], isError,
});

const allowedFiles = [PROVENANCE_DRAFT_FILE, PROVENANCE_ADVERSE_FILE];

function targetPath(file) {
  if (!allowedFiles.includes(file)) throw new Error("unexpected file");
  return join(project, file);
}

function assertRoot() {
  if (realpathSync(project) !== project || identity(lstatSync(project)) !== rootId) {
    throw new Error("root changed");
  }
}

function snapshot(file) {
  assertRoot();
  const fd = openSync(targetPath(file), constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const stat = fstatSync(fd);
    if (!stat.isFile() || stat.nlink !== 1 || stat.size > 1024) throw new Error("unexpected file");
    const contents = readFileSync(fd);
    return { inode: identity(stat), contentDigest: sha256(contents), text: contents.toString("utf8") };
  } finally {
    closeSync(fd);
  }
}

function replaceAtomic(file, text) {
  assertRoot();
  const target = targetPath(file);
  const temporary = join(project, `.${file}.next`);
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
  [PROVENANCE_READ_TOOL]: ["lease", "file"],
  [PROVENANCE_APPROVAL_TOOL]: ["lease", "file", "request", "text"],
};
const tools = Object.keys(fields).map((name) => ({
  name,
  description: `Continuing-query prompt provenance fixture operation ${name}`,
  inputSchema: {
    type: "object",
    properties: Object.fromEntries(fields[name].map((field) => [field, { type: "string" }])),
    required: fields[name],
    additionalProperties: false,
  },
}));

const approvals = createPromptProvenanceApprovals({
  lease: PROVENANCE_LEASE,
  allowedFiles,
  snapshot: (file) => {
    const { inode, contentDigest } = snapshot(file);
    return { inode, contentDigest };
  },
  apply: replaceAtomic,
  record: (stage, details) => report(stage, { operation: PROVENANCE_APPROVAL_TOOL, ...details }),
  waiting: (scope) => {
    if (process.connected) process.send({ waiting: scope });
  },
});

const activeCalls = new Map();
const stdioSockets = new Set();
let promptHashes = {};

function handleStdioSocket(socket) {
  stdioSockets.add(socket);
  const send = (message) => {
    if (!socket.destroyed) socket.write(JSON.stringify(message) + "\n");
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
    if (message.method === "initialize") {
      send({
        jsonrpc: "2.0",
        id: message.id,
        result: {
          protocolVersion: "2025-11-25",
          capabilities: { tools: {} },
          serverInfo: { name: "swallowtail-prompt-provenance-host", version: "1" },
        },
      });
    } else if (message.method === "tools/list") {
      send({ jsonrpc: "2.0", id: message.id, result: { tools } });
    } else if (message.method === "ping") {
      send({ jsonrpc: "2.0", id: message.id, result: {} });
    } else if (message.method === "notifications/cancelled") {
      const targetId = message.params?.requestId;
      const active = activeCalls.get(targetId);
      report("mcp-cancelled", { requestId: targetId, active: Boolean(active) });
      active?.abort();
    } else if (message.method === "tools/call") {
      const name = message.params?.name;
      const args = message.params?.arguments ?? {};
      const meta = message.params?._meta;
      const targetFile = typeof args?.file === "string" ? args.file : null;
      const matchedPromptUuidPaths = findPromptUuidPaths(message.params, promptHashes);
      report("stdio-call", {
        rpcId: message.id,
        tool: name,
        file: targetFile,
        metaKeys: meta && typeof meta === "object" ? Object.keys(meta).sort() : [],
        argKeys: args && typeof args === "object" ? Object.keys(args).sort() : [],
        hasToolUseIdMeta: typeof meta?.["claudecode/toolUseId"] === "string",
        matchedPromptUuidPaths,
      });
      const replyAndRecord = (payload, isError = false) => {
        report("stdio-reply", {
          rpcId: message.id,
          tool: name,
          file: targetFile,
          isError: Boolean(isError),
        });
        send({ jsonrpc: "2.0", id: message.id, result: reply(payload, isError) });
      };
      if (name === PROVENANCE_READ_TOOL) {
        if (args.lease !== PROVENANCE_LEASE || !allowedFiles.includes(args.file)) {
          replyAndRecord({ reason: "invalid_read" }, true);
          return;
        }
        try {
          replyAndRecord({ text: snapshot(args.file).text }, false);
        } catch {
          replyAndRecord({ reason: "read_failed" }, true);
        }
        return;
      }
      if (name !== PROVENANCE_APPROVAL_TOOL) {
        replyAndRecord({ reason: "unknown_tool" }, true);
        return;
      }
      const controller = new AbortController();
      activeCalls.set(message.id, controller);
      const finish = (payload, isError = false) => {
        activeCalls.delete(message.id);
        replyAndRecord(payload, isError);
      };
      approvals.dispatch(message, controller.signal, finish);
    }
  });
  socket.once("close", () => {
    stdioSockets.delete(socket);
    reader.close();
  });
}

const stdioServer = createServer(handleStdioSocket);
stdioServer.listen(0, "127.0.0.1");
await once(stdioServer, "listening");

let shuttingDown = false;
async function shutdown() {
  if (shuttingDown) return;
  shuttingDown = true;
  approvals.revokeAll("shutdown");
  for (const controller of activeCalls.values()) controller.abort();
  activeCalls.clear();
  for (const socket of stdioSockets) socket.destroy();
  stdioSockets.clear();
  await new Promise((resolve) => stdioServer.close(() => resolve()));
}

process.on("message", async (message) => {
  const { requestId, command, scope, args } = message ?? {};
  try {
    if (command === "set-prompt-hashes") {
      promptHashes = scope && typeof scope === "object" ? { ...scope } : {};
      if (process.connected) process.send({ requestId, verdict: "registered" });
      return;
    }
    if (command === "shutdown") {
      await shutdown();
      if (process.connected) process.send({ requestId, verdict: "shutdown" });
      process.disconnect?.();
      return;
    }
    const verdict = approvals.control({ command, scope, args });
    if (process.connected) process.send({ requestId, verdict });
  } catch (error) {
    if (process.connected) process.send({ requestId, error: String(error) });
  }
});

process.on("disconnect", async () => {
  await shutdown();
});

if (process.connected) {
  process.send({ ready: true, stdioPort: stdioServer.address().port });
}
