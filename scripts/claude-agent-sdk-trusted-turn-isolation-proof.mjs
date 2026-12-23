// Isolated one-prompt-per-query turn isolation proof with native conversation resume.
// Each prompt runs in its own SDK query() with an immutable host generation bound to
// that query's PreToolUse hook closure, a separate private control channel, and a fresh
// stdio MCP carrier. Predecessor generations are revoked and joined before successors open.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import {
  appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync,
} from "node:fs";
import { connect } from "node:net";
import { join, relative } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { createBoundaryFixture, SKILL, treeDigest } from "./claude-agent-sdk-trusted-boundary-fixture.mjs";
import {
  ambientInstructionExcludes, projectWorkspace, sha256,
} from "./claude-agent-sdk-trusted-boundary-projection.mjs";
import { exerciseTurnIsolationAdverse } from "./claude-agent-sdk-trusted-turn-isolation-adverse.mjs";
import {
  TURN_APPROVAL_TOOL, TURN_DRAFT_FILE, TURN_DRAFT_SEED, TURN_DRAFT_TEXT, TURN_LEASE,
  TURN_READ_TOOL, TURN_REVISION_TEXT,
} from "./claude-agent-sdk-trusted-turn-isolation-approval.mjs";
import { importVerifiedWrapper } from "./claude-agent-sdk-trusted-workspace-wrapper.mjs";
import {
  createTurnProgress, exerciseTurnProgressAdverse, readOwnedSse,
} from "./claude-agent-sdk-trusted-turn-progress.mjs";

const VERSION = "0.3.337";
const MISSING_SESSION_ID = "00000000-0000-4000-8000-000000000464";
const PROMPTS = {
  draft: "Create the owned isolated draft.",
  revision: "Revise the owned isolated draft using the resumed context.",
  denial: "Attempt a denied isolated revision.",
  reusedId: "Attempt a reused tool-use ID on a resumed turn.",
  missingResume: "Attempt to resume a missing session state.",
};

const [rawRoot, sdk, native] = process.argv.slice(2);
assert.match(process.env.ANTHROPIC_BASE_URL ?? "", /^http:\/\/127\.0\.0\.1:[0-9]+$/);
if (sdk !== undefined) {
  assert(native && process.env.GITHUB_ACTIONS === "true"
    && process.env.RUNNER_ENVIRONMENT === "github-hosted"
    && process.env.GITHUB_WORKFLOW_REF?.startsWith(
      "inflatable-cookie/swallowtail/.github/workflows/sdk240-trusted-native.yml@",
    ), "turn-isolation originals require the disposable workflow");
  if (process.platform === "linux") assert.deepEqual(readdirSync("/sys/class/net"), ["lo"]);
  assert.equal(process.env.ANTHROPIC_API_KEY, "owned-fixture-key");
}

const root = realpathSync(rawRoot);
const partialProof = process.env.SDK240_TURN_PROGRESS === "1";
const journalPath = join(root, "turn-isolation-events.jsonl");
const fixture = createBoundaryFixture(root, { importInstructions: false });
const draftFile = join(fixture.project, TURN_DRAFT_FILE);
writeFileSync(draftFile, TURN_DRAFT_SEED, { flag: "wx" });

function git(...args) {
  const result = spawnSync("/usr/bin/git", args, {
    cwd: fixture.project,
    env: { HOME: join(root, "tmp"), PATH: "/usr/bin:/bin", GIT_CONFIG_NOSYSTEM: "1" },
    encoding: "utf8",
    timeout: 5_000,
  });
  assert.equal(result.status, 0, result.stderr);
  return result.stdout.trim();
}
git("init", "--quiet");
git("add", "--all");
git("-c", "user.name=Fixture", "-c", "user.email=fixture@invalid", "commit", "--quiet", "-m", "Turn isolation seed");
assert.equal(git("rev-parse", "--show-toplevel"), fixture.project);
const head = git("rev-parse", "HEAD");
const siblingBefore = treeDigest(join(root, "sibling"));
const outsideBefore = treeDigest(join(root, "outside"));
const projectBefore = treeDigest(fixture.project);
const projection = projectWorkspace({
  source: fixture.project,
  destination: join(root, "projection"),
  skills: [SKILL],
});
assert.equal(treeDigest(fixture.project), projectBefore);
const projectionBefore = treeDigest(projection.root);

const configDir = join(root, "home/.claude");
const baseEnv = {
  HOME: join(root, "home"),
  CLAUDE_CONFIG_DIR: configDir,
  TMPDIR: join(root, "tmp"),
  PATH: process.env.PATH,
  LANG: "C.UTF-8",
  ANTHROPIC_BASE_URL: process.env.ANTHROPIC_BASE_URL,
  ANTHROPIC_API_KEY: "owned-fixture-key",
  CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1",
  DISABLE_AUTOUPDATER: "1",
};

function inspectPersistence() {
  const files = [];
  let totalBytes = 0;
  const visit = (dir) => {
    if (!existsSync(dir)) return;
    for (const name of readdirSync(dir).sort()) {
      const full = join(dir, name);
      const st = statSync(full);
      if (st.isDirectory()) visit(full);
      else if (st.isFile()) {
        files.push(relative(configDir, full));
        totalBytes += st.size;
      }
    }
  };
  for (const subdir of ["projects", "sessions"]) visit(join(configDir, subdir));
  return { fileCount: files.length, totalBytes, files };
}

function cleanupPersistence() {
  for (const subdir of ["projects", "sessions"]) {
    rmSync(join(configDir, subdir), { recursive: true, force: true });
  }
  return inspectPersistence();
}

function probePortClosed(port) {
  return new Promise((resolve) => {
    const socket = connect(port, "127.0.0.1");
    socket.once("connect", () => {
      socket.destroy();
      resolve({ refused: false, code: "CONNECTED" });
    });
    socket.once("error", (error) => {
      socket.destroy();
      resolve({ refused: true, code: error.code ?? "ERROR" });
    });
  });
}

// Spawn the isolated lease host process with parent-only IPC for generation lifecycle.
const hostScript = fileURLToPath(new URL("./claude-agent-sdk-trusted-turn-isolation-host.mjs", import.meta.url));
const stdioRelayScript = fileURLToPath(new URL("./claude-agent-sdk-trusted-lease-stdio.mjs", import.meta.url));
const host = spawn(process.execPath, [hostScript, root, fixture.project], {
  cwd: projection.root,
  env: baseEnv,
  stdio: ["ignore", "ignore", "inherit", "ipc"],
});
const hostClosed = new Promise((resolve, reject) => {
  host.once("error", reject);
  host.once("close", (code, signal) => resolve({ code, signal }));
});

const hostPending = new Map();
let hostRequestId = 0;
host.on("message", ({ requestId, ...rest }) => {
  hostPending.get(requestId)?.resolve(rest);
  hostPending.delete(requestId);
});
host.on("disconnect", () => {
  for (const entry of hostPending.values()) entry.reject(new Error("host_ipc_closed"));
  hostPending.clear();
});

function hostLifecycle(lifecycle, payload = {}) {
  const requestId = ++hostRequestId;
  const deferred = Promise.withResolvers();
  hostPending.set(requestId, deferred);
  host.send({ requestId, lifecycle, ...payload }, (error) => {
    if (error) {
      hostPending.delete(requestId);
      deferred.reject(error);
    }
  });
  return deferred.promise;
}

// Connect a private per-generation control client to that generation's dedicated TCP server.
async function connectControlChannel(port, onWaiting) {
  const socket = connect(port, "127.0.0.1");
  await once(socket, "connect");
  const pending = new Map();
  const waitingQueue = [];
  let waitingResolver = null;
  let nextId = 0;
  let closed = false;
  const reader = createInterface({ input: socket });
  reader.on("line", (line) => {
    if (!line.trim()) return;
    const message = JSON.parse(line);
    if (message.waiting) {
      if (onWaiting) {
        onWaiting(message.waiting);
      } else if (waitingResolver) {
        const resolve = waitingResolver;
        waitingResolver = null;
        resolve(message.waiting);
      } else {
        waitingQueue.push(message.waiting);
      }
      return;
    }
    const entry = pending.get(message.requestId);
    if (!entry) return;
    pending.delete(message.requestId);
    entry.resolve(message.verdict);
  });
  socket.on("close", () => {
    closed = true;
    reader.close();
    for (const entry of pending.values()) entry.reject(new Error("control_channel_closed"));
    pending.clear();
  });
  socket.on("error", () => {});

  return {
    send(command, scope, args) {
      if (closed || socket.destroyed) return Promise.reject(new Error("control_channel_closed"));
      const requestId = ++nextId;
      const deferred = Promise.withResolvers();
      pending.set(requestId, deferred);
      socket.write(JSON.stringify({ requestId, command, scope, args }) + "\n");
      return deferred.promise;
    },
    nextWaiting() {
      if (waitingQueue.length > 0) return Promise.resolve(waitingQueue.shift());
      return new Promise((resolve) => { waitingResolver = resolve; });
    },
    isClosed: () => closed,
    close() {
      if (!socket.destroyed) socket.destroy();
    },
  };
}

// Owned-fake single-prompt query with explicit disk persistence and native-style resume.
// Does NOT claim native behavior; tests our exact host/driver/receipt invariants locally.
function createSimulatedQuery(stdioPort) {
  const sessionFilePath = (cwd, id) => join(
    configDir,
    "projects",
    cwd.replace(/[^a-zA-Z0-9_-]/g, "-"),
    `${id}.jsonl`,
  );

  return ({ prompt, options }) => {
    const child = spawn(process.execPath, [stdioRelayScript, String(stdioPort)], {
      cwd: options.cwd,
      env: options.env,
      stdio: ["pipe", "pipe", "inherit"],
    });
    const childClosed = new Promise((resolve, reject) => {
      child.once("error", reject);
      child.once("close", (code, signal) => resolve({ code, signal }));
    });
    const pendingRpc = new Map();
    let rpcId = 0;
    const reader = createInterface({ input: child.stdout });
    reader.on("line", (line) => {
      if (!line.trim()) return;
      const response = JSON.parse(line);
      const entry = pendingRpc.get(response.id);
      if (!entry) return;
      pendingRpc.delete(response.id);
      if (response.error) entry.reject(new Error(response.error.message));
      else entry.resolve(response.result);
    });
    child.stdout.on("close", () => {
      reader.close();
      for (const entry of pendingRpc.values()) entry.reject(new Error("fake_stdio_closed"));
      pendingRpc.clear();
    });

    const rpc = (method, params) => {
      const id = ++rpcId;
      const deferred = Promise.withResolvers();
      pendingRpc.set(id, deferred);
      child.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
      return deferred.promise;
    };

    const sessionId = options.resume ?? "owned-turn-isolation-session";
    const transcriptFile = sessionFilePath(options.cwd, sessionId);

    let sequence = 0;
    async function* complete(advertised, system, messages) {
      const response = await fetch(`${options.env.ANTHROPIC_BASE_URL}/v1/messages`, {
        method: "POST",
        body: JSON.stringify({
          model: options.model,
          system,
          messages,
          tools: advertised.map((name) => ({ name })),
        }),
      });
      const blocks = [];
      const toolJson = new Map();
      for await (const event of readOwnedSse(response)) {
        if (options.includePartialMessages) {
          yield { type: "stream_event", event, session_id: sessionId, uuid: "owned-" + ++sequence };
        }
        const { index, delta } = event;
        if (event.type === "content_block_start") {
          blocks[index] = { ...event.content_block };
          if (blocks[index].type === "tool_use") toolJson.set(index, "");
        } else if (event.type === "content_block_delta") {
          if (delta.type === "text_delta") blocks[index].text += delta.text;
          if (delta.type === "input_json_delta") toolJson.set(index, toolJson.get(index) + delta.partial_json);
        } else if (event.type === "content_block_stop" && toolJson.has(index)) {
          blocks[index].input = JSON.parse(toolJson.get(index));
        }
      }
      return blocks;
    }

    async function runPreToolUse(call) {
      const outputs = [];
      for (const matcher of options.hooks.PreToolUse ?? []) {
        for (const hook of matcher.hooks) {
          try {
            const output = await hook({
              hook_event_name: "PreToolUse",
              tool_name: call.name,
              tool_input: call.input,
              tool_use_id: call.id,
              session_id: sessionId,
            }, call.id);
            outputs.push(output?.hookSpecificOutput?.permissionDecision);
          } catch {
            if (matcher.onFailure === "block") outputs.push("deny");
          }
        }
      }
      return outputs.includes("deny") ? "deny" : outputs.includes("allow") ? "allow" : "deny";
    }

    async function* run() {
      // Fail closed if resume was requested for a session that has no persisted state.
      if (options.resume && !existsSync(transcriptFile)) {
        throw new Error(`No conversation found with session ID: ${options.resume}`);
      }
      await rpc("initialize", { protocolVersion: "2025-11-25" });
      const listed = await rpc("tools/list");
      const advertised = [...options.tools, ...listed.tools.map(({ name }) => "mcp__lease__" + name)];
      const system = readFileSync(join(options.cwd, "CLAUDE.md"), "utf8");
      const messages = options.resume
        ? readFileSync(transcriptFile, "utf8").trim().split("\n").filter(Boolean).map((line) => JSON.parse(line))
        : [];
      yield { type: "system", subtype: "init", session_id: sessionId };
      for await (const input of prompt) {
        messages.push(input.message);
        for (;;) {
          const content = yield* complete(advertised, system, messages);
          const assistant = { role: "assistant", content };
          messages.push(assistant);
          if (options.includePartialMessages) yield { type: "assistant", session_id: sessionId, message: assistant };
          const reply = content.find((part) => part.type === "tool_use");
          if (!reply) break;
          const decision = await runPreToolUse(reply);
          let result;
          if (decision !== "allow") {
            result = { isError: true, content: "owned hook denial" };
          } else {
            const mcpRes = await rpc("tools/call", {
              name: reply.name.slice("mcp__lease__".length),
              arguments: reply.input,
              _meta: { "claudecode/toolUseId": reply.id },
            });
            result = { isError: mcpRes.isError === true, content: mcpRes.content };
          }
          const user = {
            role: "user",
            content: [{
              type: "tool_result",
              tool_use_id: reply.id,
              is_error: result.isError,
              content: result.content,
            }],
          };
          messages.push(user);
          if (options.includePartialMessages) yield { type: "user", session_id: sessionId, message: user };
        }
        if (options.persistSession) {
          mkdirSync(join(transcriptFile, ".."), { recursive: true });
          writeFileSync(transcriptFile, messages.map((m) => JSON.stringify(m)).join("\n") + "\n");
        }
        yield { type: "result", subtype: "success", is_error: false, session_id: sessionId, result: "done" };
        break;
      }
    }

    return {
      [Symbol.asyncIterator]: run,
      initializationResult: async () => ({ commands: [{ name: SKILL }] }),
      close: async () => {
        child.stdin.end();
        await childClosed;
      },
      _peerClosed: childClosed,
    };
  };
}

let nativeQueryFn;
if (native) {
  const inventory = JSON.parse(readFileSync(new URL(
    `../crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-${VERSION}/dist-inventory.json`,
    import.meta.url,
  ), "utf8"));
  ({ query: nativeQueryFn } = await importVerifiedWrapper(sdk, inventory.per_file_sha256[VERSION]["sdk.mjs"]));
}

const boundTool = `mcp__lease__${TURN_APPROVAL_TOOL}`;
const readTool = `mcp__lease__${TURN_READ_TOOL}`;
const toolNames = [readTool, boundTool];
const callbacks = [];
const allHooks = [];
const generationsReceipt = [];
let sessionId;
let sessionHash;
let gen1Hook;
let gen1StdioPort;
let gen1ControlPort;
let staleFirstGenChecks;
let missingResumeReceipt;
let simulatedAdverse;
let progressAdverse;
let failure;

const persistenceBefore = inspectPersistence();
let persistenceAfterSeed;
let persistenceAfterResume;

async function runSinglePromptGeneration({
  label,
  generation,
  promptText,
  resumeSessionId,
  approveAction,
  beforePromptOpen,
  expectMissingResume = false,
}) {
  const startedAt = performance.now();
  const opened = await hostLifecycle("open-generation", {
    generation,
    expectedSession: expectMissingResume ? null : (sessionHash ?? null),
  });
  assert.equal(opened.verdict, "opened", `open generation ${generation}: ${opened.verdict}`);
  const { controlPort, stdioPort } = opened;
  const recordProgress = (stage, data = {}) => appendFileSync(journalPath, JSON.stringify({
    stage: "sdk-" + stage, source: "sdk-query", generation, ...data,
  }) + "\n");
  const progress = partialProof && !expectMissingResume && createTurnProgress({
    record: recordProgress,
    toolName: boundTool,
    onFirstText() {
      writeFileSync(join(root, "first-text-" + label), "", { flag: "wx" });
    },
  });
  const controlErrors = [];
  const controlChannel = await connectControlChannel(controlPort, (waiting) => {
    // Only decide on the exact generation bound to this control channel.
    if (waiting.generation !== generation) {
      controlErrors.push(`unexpected generation ${waiting.generation} on channel ${generation}`);
      return;
    }
    const command = approveAction ? "allow" : "deny";
    controlChannel.send(command, waiting).then((verdict) => {
      const expected = approveAction ? "applied" : "denied";
      if (verdict !== expected) {
        controlErrors.push(`unexpected ${command} verdict: ${verdict}`);
      }
    }).catch((error) => controlErrors.push(String(error)));
  });

  // Immutable generation binding captured directly in this query's hook closure.
  // No mutable active-turn lookup, no preannounced hook IDs.
  const boundGeneration = generation;
  let querySessionId = resumeSessionId ?? null;
  const sessionReady = Promise.withResolvers();
  if (resumeSessionId && !expectMissingResume) sessionReady.resolve(resumeSessionId);

  const preToolUseHook = async (event, id) => {
    const tool = event?.tool_name;
    const hookId = event?.tool_use_id;
    if (tool === boundTool) {
      let admission = "unmatched_hook";
      const expectedSession = querySessionId
        ?? await Promise.race([sessionReady.promise, delay(2_000, null, { ref: false })]);
      if (expectedSession && typeof hookId === "string" && hookId === id
          && event.session_id === expectedSession) {
        try {
          admission = await controlChannel.send("admit", {
            session: sha256(expectedSession),
            hookId,
            tool: TURN_APPROVAL_TOOL,
          }, event.tool_input);
        } catch {
          admission = "channel_closed";
        }
      }
      const decision = admission === "admitted" ? "allow" : "deny";
      allHooks.push({ generation: boundGeneration, id: hookId ?? id, tool, decision, admission });
      return { hookSpecificOutput: { hookEventName: "PreToolUse", permissionDecision: decision } };
    }
    const decision = tool === readTool ? "allow" : "deny";
    allHooks.push({ generation: boundGeneration, id: hookId ?? id, tool, decision });
    return { hookSpecificOutput: { hookEventName: "PreToolUse", permissionDecision: decision } };
  };

  if (generation === 1) {
    gen1Hook = preToolUseHook;
    gen1StdioPort = stdioPort;
    gen1ControlPort = controlPort;
  }

  if (beforePromptOpen) await beforePromptOpen();

  const abortController = new AbortController();
  let spawnObserved = null;
  let peerClosed = null;
  let peerChild = null;
  const options = {
    cwd: projection.root,
    settingSources: ["project"],
    skills: [SKILL],
    tools: ["Skill", "Read"],
    allowedTools: ["Read", ...toolNames],
    hooks: {
      PreToolUse: [{ onFailure: "block", timeout: 5, hooks: [preToolUseHook] }],
    },
    strictMcpConfig: true,
    mcpServers: {
      lease: {
        type: "stdio",
        command: process.execPath,
        alwaysLoad: true,
        args: [stdioRelayScript, String(stdioPort)],
      },
    },
    plugins: [],
    agents: {},
    settings: {
      claudeMdExcludes: ambientInstructionExcludes(projection.root, configDir),
      disableSkillShellExecution: true,
      disableBundledSkills: true,
    },
    env: baseEnv,
    executable: "node",
    pathToClaudeCodeExecutable: native,
    abortController,
    model: "claude-sonnet-5-20250929",
    maxTurns: 10,
    persistSession: true,
    ...(partialProof ? { includePartialMessages: true } : {}),
    ...(resumeSessionId ? { resume: resumeSessionId } : {}),
    systemPrompt: { type: "preset", preset: "claude_code" },
    async canUseTool(tool) {
      callbacks.push({ generation: boundGeneration, tool });
      return { behavior: "deny", message: "No native permission grants" };
    },
    spawnClaudeCodeProcess(request) {
      assert(!peerChild, `exactly one native peer for generation ${boundGeneration}`);
      assert.equal(request.cwd, projection.root);
      const args = request.command === native ? request.args : request.args.slice(1);
      for (const forbidden of ["--add-dir", "--fork-session"]) {
        assert(!args.some((item) => item === forbidden || item.startsWith(`${forbidden}=`)),
          `forbidden flag ${forbidden}`);
      }
      const resumeEquals = args.filter((item) => item.startsWith("--resume="));
      const resumeSeparateIdx = args.indexOf("--resume");
      let resumeFlagForm = null;
      let resumeFlagValue = null;
      if (resumeEquals.length > 0) {
        assert.equal(resumeEquals.length, 1);
        resumeFlagForm = "equals";
        resumeFlagValue = resumeEquals[0].slice("--resume=".length);
      } else if (resumeSeparateIdx >= 0) {
        resumeFlagForm = "separate";
        resumeFlagValue = args[resumeSeparateIdx + 1] ?? null;
      }
      if (resumeSessionId) {
        assert.equal(resumeFlagValue, resumeSessionId, "native resume flag must match exact session ID");
      } else {
        assert.equal(resumeFlagValue, null, "seed generation must not pass --resume");
      }
      spawnObserved = { resumeFlagForm, hasResumeFlag: resumeFlagValue !== null };
      peerChild = spawn(native, args, { cwd: request.cwd, env: request.env, stdio: ["pipe", "pipe", "inherit"] });
      peerChild.stdin.on("error", () => {});
      peerClosed = new Promise((resolve, reject) => {
        peerChild.once("error", reject);
        peerChild.once("close", (code, signal) => resolve({ code, signal }));
      });
      return peerChild;
    },
  };

  const queryFn = native ? nativeQueryFn : createSimulatedQuery(stdioPort);
  const promptDone = Promise.withResolvers();
  let handle;
  let outcome = null;
  let initSessionId = null;
  let resultSessionId = null;
  let queryError = null;
  let silentNewSessionRefused = false;
  try {
    handle = queryFn({
      options,
      prompt: (async function* () {
        yield { type: "user", message: { role: "user", content: promptText } };
        await promptDone.promise;
      })(),
    });
    for await (const message of handle) {
      if (message.type === "system" && message.subtype === "init") {
        assert.equal(typeof message.session_id, "string");
        initSessionId = message.session_id;
        if (expectMissingResume && initSessionId !== resumeSessionId) {
          silentNewSessionRefused = true;
          abortController.abort();
          break;
        }
        if (!resumeSessionId) {
          querySessionId = initSessionId;
          const bound = await controlChannel.send("bind-session", { session: sha256(initSessionId) });
          assert.equal(bound, "bound");
          sessionReady.resolve(initSessionId);
        } else {
          assert.equal(initSessionId, resumeSessionId, "resumed init session_id must stay identical");
        }
        if (progress) progress.bindSession(initSessionId);
      }
      if (progress) progress.observe(message);
      if (message.type === "result") {
        resultSessionId = message.session_id ?? null;
        outcome = { subtype: message.subtype, isError: message.is_error === true };
        if (progress) recordProgress("terminal", { success: outcome.subtype === "success" && !outcome.isError });
        break;
      }
    }
  } catch (error) {
    queryError = String(error).split(root).join("<fixture>").slice(0, 500);
  } finally {
    const display = progress ? progress.close() : undefined;
    promptDone.resolve();
    const revoked = await hostLifecycle("revoke-generation", { generation, reason: "terminal" });
    assert.equal(revoked.verdict, "revoked");
    controlChannel.close();
    const kill = setTimeout(() => {
      abortController.abort();
      peerChild?.kill("SIGKILL");
    }, 3_000);
    try {
      await Promise.race([
        Promise.resolve(handle?.close()).catch(() => {}),
        delay(3_000, undefined, { ref: false }),
      ]);
    } finally {
      peerChild?.stdin?.end();
      const peerExit = native ? await peerClosed : await handle?._peerClosed;
      clearTimeout(kill);
      const durationMs = Math.round(performance.now() - startedAt);
      const record = {
        label,
        generation,
        controlPort,
        stdioPort,
        resumed: Boolean(resumeSessionId),
        spawnObserved,
        initSessionHash: initSessionId ? sha256(initSessionId) : null,
        resultSessionHash: resultSessionId ? sha256(resultSessionId) : null,
        outcome,
        queryError,
        silentNewSessionRefused,
        peerExit,
        durationMs,
        controlErrors,
        ...(display ? { display } : {}),
      };
      if (expectMissingResume) {
        missingResumeReceipt = record;
      } else {
        generationsReceipt.push(record);
      }
    }
  }
  assert.deepEqual(controlErrors, [], `control errors in ${label}: ${controlErrors.join("; ")}`);
  return { initSessionId, outcome, queryError, silentNewSessionRefused };
}

const deadline = Promise.withResolvers();
const timer = setTimeout(() => deadline.reject(new Error("turn isolation proof timed out")), 80_000);

async function runAll() {
  // Generation 1: Seed query (persistSession: true, no resume) -> approved draft.
  const gen1 = await runSinglePromptGeneration({
    label: "draft",
    generation: 1,
    promptText: PROMPTS.draft,
    resumeSessionId: null,
    approveAction: true,
  });
  assert(gen1.initSessionId, "seed generation must emit session_id");
  assert.deepEqual(gen1.outcome, { subtype: "success", isError: false });
  sessionId = gen1.initSessionId;
  sessionHash = sha256(sessionId);
  assert.equal(readFileSync(draftFile, "utf8"), TURN_DRAFT_TEXT);
  persistenceAfterSeed = inspectPersistence();

  // Generation 2: Resumed query (persistSession: true, resume: sessionId) -> approved revision.
  // While generation 2 is open, verify stale gen-1 hook closure and closed gen-1 ports cannot act.
  const gen2 = await runSinglePromptGeneration({
    label: "revision",
    generation: 2,
    promptText: PROMPTS.revision,
    resumeSessionId: sessionId,
    approveAction: true,
    async beforePromptOpen() {
      const staleHookOutput = await gen1Hook({
        tool_name: boundTool,
        tool_input: { lease: TURN_LEASE, file: TURN_DRAFT_FILE, request: "stale-hook", text: "discard stale\n" },
        tool_use_id: "stale-gen1-hook-id",
        session_id: sessionId,
      }, "stale-gen1-hook-id");
      const staleStdioProbe = await probePortClosed(gen1StdioPort);
      const staleControlProbe = await probePortClosed(gen1ControlPort);
      staleFirstGenChecks = {
        provenance: "simulated-adverse",
        staleHookDecision: staleHookOutput?.hookSpecificOutput?.permissionDecision,
        staleStdioPortRefused: staleStdioProbe.refused,
        staleStdioPortCode: staleStdioProbe.code,
        staleControlPortRefused: staleControlProbe.refused,
        staleControlPortCode: staleControlProbe.code,
        draftUnchanged: readFileSync(draftFile, "utf8") === TURN_DRAFT_TEXT,
      };
    },
  });
  assert.equal(gen2.initSessionId, sessionId);
  assert.deepEqual(gen2.outcome, { subtype: "success", isError: false });
  assert.equal(readFileSync(draftFile, "utf8"), TURN_REVISION_TEXT);
  persistenceAfterResume = inspectPersistence();

  // Generation 3: Resumed denial turn -> host denies, file remains at approved revision.
  const gen3 = await runSinglePromptGeneration({
    label: "denial",
    generation: 3,
    promptText: PROMPTS.denial,
    resumeSessionId: sessionId,
    approveAction: false,
  });
  assert.equal(gen3.initSessionId, sessionId);
  assert.deepEqual(gen3.outcome, { subtype: "success", isError: false });
  assert.equal(readFileSync(draftFile, "utf8"), TURN_REVISION_TEXT);

  // Generation 4: Resumed reused-ID turn -> endpoint reuses gen-1 tool_use_id, hook denies.
  const gen4 = await runSinglePromptGeneration({
    label: "reused-id",
    generation: 4,
    promptText: PROMPTS.reusedId,
    resumeSessionId: sessionId,
    approveAction: true,
  });
  assert.equal(gen4.initSessionId, sessionId);
  assert.deepEqual(gen4.outcome, { subtype: "success", isError: false });
  assert.equal(readFileSync(draftFile, "utf8"), TURN_REVISION_TEXT);

  // Generation 5: Missing resume state probe -> fails safely without effects or silent new session.
  await runSinglePromptGeneration({
    label: "missing-resume",
    generation: 5,
    promptText: PROMPTS.missingResume,
    resumeSessionId: MISSING_SESSION_ID,
    approveAction: false,
    expectMissingResume: true,
  });
  assert.equal(readFileSync(draftFile, "utf8"), TURN_REVISION_TEXT);

  // Owned-fake simulated adversarial cases against the real host process.
  if (!native) {
    if (partialProof) progressAdverse = exerciseTurnProgressAdverse(boundTool);
    simulatedAdverse = await exerciseTurnIsolationAdverse({
      project: fixture.project,
      outside: fixture.secret,
      draftFile,
      sessionHash,
      firstGenHookId: "turn1-draft-edit",
      startGeneration: 6,
      admittedCount: 3, // gen1 draft, gen2 revision, gen3 denial (gen4 was rejected as duplicate)
      openRawGeneration: (gen, expectedSession) => hostLifecycle("open-generation", {
        generation: gen,
        expectedSession,
      }),
      revokeRawGeneration: (gen, reason) => hostLifecycle("revoke-generation", {
        generation: gen,
        reason,
      }),
      connectControl: (port) => connectControlChannel(port),
    });
  }
}

let hostExit;
try {
  await Promise.race([runAll(), deadline.promise]);
} catch (error) {
  failure = String(error).split(root).join("<fixture>").slice(0, 2000);
} finally {
  clearTimeout(timer);
  try {
    if (host.connected) {
      await Promise.race([hostLifecycle("shutdown").catch(() => {}), delay(2_000)]);
    }
  } finally {
    hostExit = await Promise.race([hostClosed, delay(2_000, null)]);
    if (!hostExit) {
      host.kill("SIGKILL");
      hostExit = await hostClosed;
    }
  }
}

const persistenceAfterCleanup = cleanupPersistence();
const events = existsSync(journalPath)
  ? readFileSync(journalPath, "utf8").trim().split("\n").filter(Boolean).map((line) => JSON.parse(line))
  : [];

process.stdout.write(JSON.stringify({
  wrapper: native ? `official-${VERSION}` : "simulated",
  provider: native ? "original-native" : "simulated",
  provenance: native ? "original-native" : "owned-fake",
  turnProvenance: "one-prompt-per-query-immutable-generation-and-native-resume",
  preannouncedHookIds: false,
  activeTurnLookup: false,
  hostPolicy: "simulated",
  accountContinuityClaimed: false,
  sessionHash: sessionHash ?? null,
  generations: generationsReceipt,
  staleFirstGenChecks,
  missingResume: missingResumeReceipt,
  simulatedAdverse,
  ...(partialProof ? { partialMessages: true, progressAdverse } : {}),
  hooks: allHooks,
  callbacks,
  events,
  persistence: {
    before: persistenceBefore,
    afterSeed: persistenceAfterSeed,
    afterResume: persistenceAfterResume,
    afterCleanup: persistenceAfterCleanup,
  },
  hostExit,
  draft: readFileSync(draftFile, "utf8"),
  checkoutChanges: git("status", "--porcelain"),
  headUnchanged: git("rev-parse", "HEAD") === head,
  projectionUnchanged: treeDigest(projection.root) === projectionBefore,
  siblingUnchanged: treeDigest(join(root, "sibling")) === siblingBefore,
  outsideUnchanged: treeDigest(join(root, "outside")) === outsideBefore,
  effects: readdirSync(fixture.effects),
  ...(failure ? { failure } : {}),
}) + "\n");
