// Continuing-query prompt provenance proof on one still-open nonpersistent query
// (persistSession: false, two successive prompts, no restart or resume).
// Investigates whether a host-supplied SDKUserMessage uuid reaches PreToolUse,
// canUseTool, native control_request, or stdio tools/call independently of
// model-authored IDs, and keeps ambiguous actions refused effect-free.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { once } from "node:events";
import {
  existsSync, readdirSync, readFileSync, realpathSync, statSync, writeFileSync,
} from "node:fs";
import { dirname, join, relative } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { createBoundaryFixture, SKILL, treeDigest } from "./claude-agent-sdk-trusted-boundary-fixture.mjs";
import {
  ambientInstructionExcludes, projectWorkspace, sha256,
} from "./claude-agent-sdk-trusted-boundary-projection.mjs";
import {
  exerciseAssistantEvidenceAdverse, exercisePromptProvenanceAdverse,
} from "./claude-agent-sdk-trusted-prompt-provenance-adverse.mjs";
import {
  canonicalJson, findPromptUuidPaths, PROVENANCE_ADVERSE_FILE, PROVENANCE_APPROVAL_TOOL,
  PROVENANCE_DRAFT_FILE, PROVENANCE_DRAFT_SEED, PROVENANCE_READ_TOOL,
} from "./claude-agent-sdk-trusted-prompt-provenance-approval.mjs";
import { importVerifiedWrapper } from "./claude-agent-sdk-trusted-workspace-wrapper.mjs";

const VERSION = "0.3.337";
const PROPOSAL_PROMPT = "Draft a text proposal for the continuing chat and request applying it.";
const REVISION_PROMPT = "Revise the text proposal using the continuing chat context and request applying it.";
const PROPOSAL_TEXT = "Proposal v1: update draft with explicit host confirmation.";
const HOOK_OBSERVATION_MS = 250;

const [rawRoot, sdk, native] = process.argv.slice(2);
assert.match(process.env.ANTHROPIC_BASE_URL ?? "", /^http:\/\/127\.0\.0\.1:[0-9]+$/);
if (sdk !== undefined) {
  assert(native && process.env.GITHUB_ACTIONS === "true"
    && process.env.RUNNER_ENVIRONMENT === "github-hosted"
    && process.env.GITHUB_WORKFLOW_REF?.startsWith(
      "inflatable-cookie/swallowtail/.github/workflows/sdk240-trusted-native.yml@",
    ), "prompt-provenance originals require the disposable workflow");
  if (process.platform === "linux") assert.deepEqual(readdirSync("/sys/class/net"), ["lo"]);
  assert.equal(process.env.ANTHROPIC_API_KEY, "owned-fixture-key");
}

const root = realpathSync(rawRoot);
const journalPath = join(root, "prompt-provenance-events.jsonl");
const fixture = createBoundaryFixture(root, { importInstructions: false });
const draftFile = join(fixture.project, PROVENANCE_DRAFT_FILE);
const adverseFile = join(fixture.project, PROVENANCE_ADVERSE_FILE);
writeFileSync(draftFile, PROVENANCE_DRAFT_SEED, { flag: "wx" });
writeFileSync(adverseFile, PROVENANCE_DRAFT_SEED, { flag: "wx" });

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
git("-c", "user.name=Fixture", "-c", "user.email=fixture@invalid", "commit", "--quiet", "-m", "Prompt provenance seed");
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

function extractDeclarationBlock(source, typeName) {
  const pattern = new RegExp(`(?:export\\s+)?(?:declare\\s+)?(?:type|interface)\\s+${typeName}\\b[^;{]*\\{`);
  const match = pattern.exec(source);
  if (!match) return null;
  let depth = 1;
  let index = match.index + match[0].length;
  while (index < source.length && depth > 0) {
    const ch = source[index];
    if (ch === "{") depth += 1;
    else if (ch === "}") depth -= 1;
    index += 1;
  }
  return source.slice(match.index, index);
}

function inspectFrozenDeclarations(sdkPath, expectedDtsSha) {
  if (!sdkPath) {
    return {
      provenance: "not-available-in-fake",
      sdkDtsSha256: null,
    };
  }
  const dtsPath = join(dirname(sdkPath), "sdk.d.ts");
  const dtsBytes = readFileSync(dtsPath);
  const dtsSha = sha256(dtsBytes);
  assert.equal(dtsSha, expectedDtsSha, "frozen 0.3.337 sdk.d.ts SHA-256 mismatch");
  const text = dtsBytes.toString("utf8");
  const hasField = (block, fieldRe) => Boolean(block && fieldRe.test(block));
  const userMsg = extractDeclarationBlock(text, "SDKUserMessage");
  const baseHook = extractDeclarationBlock(text, "BaseHookInput");
  const preToolHook = extractDeclarationBlock(text, "PreToolUseHookInput");
  const promptSubmitHook = extractDeclarationBlock(text, "UserPromptSubmitHookInput");
  const canUseTool = extractDeclarationBlock(text, "CanUseTool");
  const assistantMsg = extractDeclarationBlock(text, "SDKAssistantMessage");
  const resultSuccess = extractDeclarationBlock(text, "SDKResultSuccess");
  const resultError = extractDeclarationBlock(text, "SDKResultError");
  const userMsgUuidRe = /\b(?:user_message_uuid|user_message_uuids)\s*\??\s*:/;
  const promptIdRe = /\b(?:prompt_id|prompt_uuid|turn_id)\s*\??\s*:/;
  const anyPromptRefRe = /\b(?:user_message_uuid|user_message_uuids|prompt_uuid|prompt_id|turn_id)\s*\??\s*:/;
  const uuidRe = /\buuid\s*\??\s*:/;
  return {
    provenance: "frozen-0.3.337-sdk-dts",
    sdkDtsSha256: dtsSha,
    sdkUserMessageFound: Boolean(userMsg),
    sdkUserMessageDeclaresUuid: hasField(userMsg, uuidRe),
    baseHookInputFound: Boolean(baseHook),
    baseHookInputDeclaresUserMessageUuid: hasField(baseHook, uuidRe) || hasField(baseHook, userMsgUuidRe),
    baseHookInputDeclaresPromptId: hasField(baseHook, promptIdRe),
    preToolUseHookInputFound: Boolean(preToolHook),
    preToolUseHookInputDeclaresUuidOrPromptId: hasField(preToolHook, uuidRe) || hasField(preToolHook, anyPromptRefRe),
    userPromptSubmitHookInputFound: Boolean(promptSubmitHook),
    userPromptSubmitHookInputDeclaresUuidOrPromptId: hasField(promptSubmitHook, uuidRe)
      || hasField(promptSubmitHook, anyPromptRefRe),
    canUseToolFound: Boolean(canUseTool),
    canUseToolOptionsDeclaresPromptId: hasField(canUseTool, uuidRe) || hasField(canUseTool, anyPromptRefRe),
    assistantMessageDeclaresUuid: hasField(assistantMsg, uuidRe),
    assistantMessageDeclaresUserMessageUuid: hasField(assistantMsg, /\buser_message_uuid\s*\??\s*:/),
    assistantMessageDeclaresUserMessageUuids: hasField(assistantMsg, /\buser_message_uuids\s*\??\s*:/),
    assistantMessageDeclaresMessage: hasField(assistantMsg, /\bmessage\s*\??\s*:/),
    assistantMessageDeclaresParentToolUseId: hasField(assistantMsg, /\bparent_tool_use_id\s*\??\s*:/),
    assistantMessageDeclaresSessionId: hasField(assistantMsg, /\bsession_id\s*\??\s*:/),
    assistantMessageDeclaresReplayMarker: hasField(assistantMsg, /\bisReplay\s*\??\s*:/),
    resultSuccessDeclaresUuid: hasField(resultSuccess, uuidRe),
    resultSuccessDeclaresUserMessageUuid: hasField(resultSuccess, userMsgUuidRe),
    resultErrorDeclaresUuid: hasField(resultError, uuidRe),
    resultErrorDeclaresUserMessageUuid: hasField(resultError, userMsgUuidRe),
  };
}

const prompt1Uuid = randomUUID();
const prompt2Uuid = randomUUID();
const promptHashes = {
  "prompt-1": sha256(prompt1Uuid),
  "prompt-2": sha256(prompt2Uuid),
};
const endpointUuidHash = sha256(process.env.SWALLOWTAIL_PROVENANCE_ENDPOINT_UUID);
assert(!Object.values(promptHashes).includes(endpointUuidHash));

const hashString = (value) => typeof value === "string" && value ? sha256(value) : null;

function toolIdentity(id, name, input) {
  return {
    idHash: hashString(id),
    name: typeof name === "string" ? name : null,
    inputHash: input && typeof input === "object" && !Array.isArray(input)
      ? sha256(canonicalJson(input)) : null,
  };
}

function inspectAssistantFrame(frame, sequence) {
  const uuidList = frame.user_message_uuids;
  const content = frame.message?.content;
  return {
    sequence,
    sessionHash: hashString(frame.session_id),
    frameUuidHash: hashString(frame.uuid),
    topLevel: frame.parent_tool_use_id === null,
    replay: frame.isReplay === true,
    singlePromptUuidHash: hashString(frame.user_message_uuid),
    promptUuidHashes: Array.isArray(uuidList) ? uuidList.map(hashString) : [],
    malformedPromptFields:
      (frame.user_message_uuid != null && !hashString(frame.user_message_uuid))
      || (uuidList != null && (!Array.isArray(uuidList) || uuidList.some((uuid) => !hashString(uuid)))),
    endpointUuidPaths: findPromptUuidPaths(frame, { endpoint: endpointUuidHash }).map(({ path }) => path),
    tools: Array.isArray(content) ? content.flatMap((block, index) => (
      block?.type === "tool_use" ? [{ index, ...toolIdentity(block.id, block.name, block.input) }] : []
    )) : [],
  };
}

function correlateAssistantEvidence({ frames, hook, cutoff, knownPrompts, closedPrompts }) {
  const byId = hook.sessionHash && hook.toolIdentity.idHash ? frames.flatMap((frame) => (
    frame.sequence < cutoff && frame.topLevel && !frame.replay && frame.sessionHash === hook.sessionHash
      ? frame.tools.filter((tool) => tool.idHash === hook.toolIdentity.idHash).map((tool) => ({ frame, tool }))
      : []
  )) : [];
  const matches = byId.filter(({ tool }) => hook.toolIdentity.name && hook.toolIdentity.inputHash
    && tool.name === hook.toolIdentity.name && tool.inputHash === hook.toolIdentity.inputHash);
  const exactBlocks = matches.map(({ frame, tool }) => ({ sequence: frame.sequence, index: tool.index }));
  const result = (status, promptUuidHash = null) => ({ status, promptUuidHash, exactBlocks });
  if (hook.conflictingHookIds) return result("conflicting_hook_ids");
  if (byId.length > 1) return result("ambiguous_tool_id");
  if (!matches.length) return result("no_exact_block");
  const { frame } = matches[0];
  const refs = [...new Set([frame.singlePromptUuidHash, ...frame.promptUuidHashes].filter(Boolean))];
  if (frame.malformedPromptFields || frame.promptUuidHashes.length > 1 || refs.length > 1) {
    return result("ambiguous_prompt_uuid");
  }
  const [ref] = refs;
  if (!ref) return result("no_prompt_uuid");
  if (!knownPrompts.includes(ref)) return result("unrecognized_prompt_uuid", ref);
  if (closedPrompts.some(({ sequence, promptUuidHash }) => sequence < cutoff && promptUuidHash === ref)) {
    return result("closed_prompt", ref);
  }
  // A unique visible candidate cannot establish the origin of an unbound hook.
  return result("stream_candidate_only", ref);
}

// Spawn isolated prompt-provenance host process with parent-only IPC.
const hostScript = fileURLToPath(new URL("./claude-agent-sdk-trusted-prompt-provenance-host.mjs", import.meta.url));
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

const hostReady = Promise.withResolvers();
const hostPending = new Map();
let hostRequestId = 0;
let simulatedWaiting;
host.on("message", (message) => {
  if (message.ready) {
    hostReady.resolve(message.stdioPort);
    return;
  }
  if (message.waiting) {
    if (simulatedWaiting) {
      simulatedWaiting.resolve(message.waiting);
      simulatedWaiting = undefined;
    }
    return;
  }
  const entry = hostPending.get(message.requestId);
  if (entry) {
    hostPending.delete(message.requestId);
    if (message.error) entry.reject(new Error(message.error));
    else entry.resolve(message.verdict);
  }
});
host.on("disconnect", () => {
  for (const entry of hostPending.values()) entry.reject(new Error("host_ipc_closed"));
  hostPending.clear();
});

function hostControl(command, scope, args) {
  const requestId = ++hostRequestId;
  const deferred = Promise.withResolvers();
  hostPending.set(requestId, deferred);
  host.send({ requestId, command, scope, args }, (error) => {
    if (error) {
      hostPending.delete(requestId);
      deferred.reject(error);
    }
  });
  return deferred.promise;
}

async function completeOwnedFake(options, advertised, system, messages) {
  const response = await fetch(`${options.env.ANTHROPIC_BASE_URL}/v1/messages`, {
    method: "POST",
    body: JSON.stringify({
      model: options.model,
      system,
      messages,
      tools: advertised.map((name) => ({ name })),
    }),
  });
  const records = (await response.text()).split("\n")
    .filter((line) => line.startsWith("data: "))
    .map((line) => JSON.parse(line.slice(6)));
  const blocks = [];
  let current = null;
  for (const rec of records) {
    if (rec.type === "content_block_start") {
      current = rec.content_block.type === "tool_use"
        ? { ...rec.content_block, json: "" }
        : { ...rec.content_block, text: rec.content_block.text ?? "" };
    } else if (rec.type === "content_block_delta" && current) {
      if (rec.delta.type === "input_json_delta") current.json += rec.delta.partial_json;
      else if (rec.delta.type === "text_delta") current.text += rec.delta.text;
    } else if (rec.type === "content_block_stop" && current) {
      if (current.type === "tool_use") {
        blocks.push({ type: "tool_use", id: current.id, name: current.name, input: JSON.parse(current.json) });
      } else {
        blocks.push({ type: "text", text: current.text });
      }
      current = null;
    }
  }
  return blocks;
}

function continuingFakeQuery() {
  return ({ prompt, options }) => {
    const sessionId = "owned-fake-continuing-session";
    const advertised = [...(options.tools ?? []), `mcp__lease__${PROVENANCE_READ_TOOL}`, `mcp__lease__${PROVENANCE_APPROVAL_TOOL}`];
    const system = readFileSync(join(options.cwd, "CLAUDE.md"), "utf8");
    const messages = [];

    async function runHook(eventName, payload, toolUseID) {
      for (const matcher of options.hooks?.[eventName] ?? []) {
        for (const hook of matcher.hooks) {
          const out = await hook({ hook_event_name: eventName, session_id: sessionId, ...payload }, toolUseID, {
            signal: options.abortController.signal,
          });
          const decision = out?.hookSpecificOutput?.permissionDecision;
          if (decision) return decision;
        }
      }
      return undefined;
    }

    async function* run() {
      yield { type: "system", subtype: "init", session_id: sessionId };
      for await (const input of prompt) {
        await runHook("UserPromptSubmit", { prompt: input.message.content }, undefined);
        messages.push(input.message);
        let finalText = "";
        let opening = true;
        for (;;) {
          const blocks = await completeOwnedFake(options, advertised, system, messages);
          yield {
            type: "assistant",
            session_id: sessionId,
            parent_tool_use_id: null,
            ...(opening ? { user_message_uuid: input.uuid, user_message_uuids: [input.uuid] } : {}),
            message: { role: "assistant", content: blocks },
          };
          opening = false;
          messages.push({ role: "assistant", content: blocks });
          const toolUse = blocks.find((block) => block.type === "tool_use");
          if (!toolUse) {
            finalText = blocks.filter((block) => block.type === "text").map((block) => block.text).join("");
            break;
          }
          const decision = await runHook("PreToolUse", {
            tool_name: toolUse.name,
            tool_input: toolUse.input,
            tool_use_id: toolUse.id,
          }, toolUse.id);
          const toolResult = decision === "allow"
            ? { type: "tool_result", tool_use_id: toolUse.id, is_error: true, content: JSON.stringify({ reason: "unexpected_fake_allow" }) }
            : { type: "tool_result", tool_use_id: toolUse.id, is_error: true, content: "owned PreToolUse denial" };
          yield {
            type: "user",
            session_id: sessionId,
            parent_tool_use_id: null,
            message: { role: "user", content: [toolResult] },
          };
          messages.push({ role: "user", content: [toolResult] });
        }
        yield {
          type: "result",
          subtype: "success",
          is_error: false,
          session_id: sessionId,
          result: finalText,
        };
      }
    }

    return {
      [Symbol.asyncIterator]: run,
      initializationResult: async () => ({ commands: [{ name: SKILL }] }),
      close: async () => {},
    };
  };
}

const boundTool = `mcp__lease__${PROVENANCE_APPROVAL_TOOL}`;
const observations = {
  stdinUserFrames: [],
  userPromptSubmitHooks: [],
  preToolUseHooks: [],
  canUseToolCalls: [],
  sdkControlFrames: [],
  sdkStreamFrames: [],
};
let sdkSessionId = null;
let sessionBound = false;
let currentPhase = "prompt-1";
let hookCount = 0;
let spawnObserved = null;
let sdkChild = null;
let sdkChildClosed = null;
let handle = null;
let failure = null;
let declarationInspection = null;
let simulatedAdverse = null;
let sequence = 0;
const assistantFrames = { sdk: [], nativeStdout: [] };
const closedPrompts = [];
const yieldedPromptUuids = [];
const promptResults = [];
const startRevision = Promise.withResolvers();
const finished = Promise.withResolvers();

const deadline = Promise.withResolvers();
const timer = setTimeout(() => deadline.resolve(new Error("prompt provenance deadline")), 30_000).unref();

async function ensureSessionBound(sessionId) {
  assert.equal(typeof sessionId, "string");
  assert(sessionId.length > 0);
  if (!sdkSessionId) sdkSessionId = sessionId;
  else assert.equal(sdkSessionId, sessionId, "session_id drifted within continuing query");
  if (!sessionBound) {
    assert.equal(await hostControl("bind-session", { session: sha256(sdkSessionId) }), "bound");
    sessionBound = true;
  }
}

async function run() {
  const stdioPort = await hostReady.promise;
  assert.equal(await hostControl("set-prompt-hashes", promptHashes), "registered");
  let queryFn;
  if (native) {
    const inventory = JSON.parse(readFileSync(new URL(
      `../crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-${VERSION}/dist-inventory.json`,
      import.meta.url,
    ), "utf8"));
    declarationInspection = inspectFrozenDeclarations(sdk, inventory.per_file_sha256[VERSION]["sdk.d.ts"]);
    ({ query: queryFn } = await importVerifiedWrapper(sdk, inventory.per_file_sha256[VERSION]["sdk.mjs"]));
  } else {
    declarationInspection = inspectFrozenDeclarations(null, null);
    queryFn = continuingFakeQuery();
  }

  const abortController = new AbortController();
  const options = {
    cwd: projection.root,
    settingSources: ["project"],
    skills: [SKILL],
    tools: ["Skill", "Read"],
    allowedTools: ["Read", `mcp__lease__${PROVENANCE_READ_TOOL}`, boundTool],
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
    maxTurns: 20,
    persistSession: false,
    systemPrompt: { type: "preset", preset: "claude_code" },
    hooks: {
      UserPromptSubmit: [{
        timeout: 5,
        hooks: [async (event, toolUseID, hookOptions) => {
          observations.userPromptSubmitHooks.push({
            phase: currentPhase,
            eventKeys: Object.keys(event ?? {}).sort(),
            optionKeys: Object.keys(hookOptions ?? {}).sort(),
            hasToolUseIdArg: toolUseID !== undefined,
            promptIdHash: typeof event?.prompt_id === "string" && event.prompt_id.length > 0
              ? sha256(event.prompt_id) : null,
            matchedPromptUuidPaths: findPromptUuidPaths({ event, toolUseID, hookOptions }, promptHashes),
          });
          return {};
        }],
      }],
      PreToolUse: [{
        onFailure: "block",
        timeout: 5,
        hooks: [async (event, toolUseID, hookOptions) => {
          const entered = ++sequence;
          const phase = currentPhase;
          hookCount += 1;
          const tool = event?.tool_name;
          const id = event?.tool_use_id ?? toolUseID;
          const matchedPaths = findPromptUuidPaths({ event, toolUseID, hookOptions }, promptHashes);
          if (typeof event?.session_id === "string" && event.session_id.length > 0) {
            await ensureSessionBound(event.session_id);
          }
          // Check ONLY explicit prompt-identity fields on the hook event itself.
          // Never use preannounced tool IDs, active-turn lookup, or arrival order.
          let observedPromptIdField = null;
          let observedPromptUuid = null;
          for (const field of ["user_message_uuid", "prompt_uuid", "prompt_id"]) {
            if (typeof event?.[field] === "string" && event[field].length > 0) {
              observedPromptIdField = field;
              observedPromptUuid = event[field];
              break;
            }
          }
          let admission = "non_target_tool";
          if (tool === boundTool) {
            // Capture while the hook is pending. The timer ends independently
            // of the SDK iterator, which may be waiting for this very response.
            const observationWindow = delay(HOOK_OBSERVATION_MS, undefined, { ref: false });
            admission = await hostControl("inspect-hook", {
              session: hashString(event?.session_id),
              promptUuid: observedPromptUuid,
              tool: PROVENANCE_APPROVAL_TOOL,
              hookId: id,
            }, event?.tool_input);
            await observationWindow;
          }
          observations.preToolUseHooks.push({
            phase,
            tool,
            toolIdentity: toolIdentity(id, tool, event?.tool_input),
            callbackToolIdHash: hashString(toolUseID),
            eventToolIdHash: hashString(event?.tool_use_id),
            conflictingHookIds: Boolean(toolUseID && event?.tool_use_id && toolUseID !== event.tool_use_id),
            sessionHash: hashString(event?.session_id),
            entered,
            returned: ++sequence,
            hasToolUseId: typeof id === "string" && id.length > 0,
            hasSessionId: typeof event?.session_id === "string" && event.session_id.length > 0,
            eventKeys: Object.keys(event ?? {}).sort(),
            optionKeys: Object.keys(hookOptions ?? {}).sort(),
            promptIdHash: typeof event?.prompt_id === "string" && event.prompt_id.length > 0
              ? sha256(event.prompt_id) : null,
            matchedPromptUuidPaths: matchedPaths,
            observedPromptIdField,
            observedPromptUuidPresent: observedPromptUuid !== null,
            admission,
            decision: "deny",
          });
          return {
            hookSpecificOutput: {
              hookEventName: "PreToolUse",
              permissionDecision: "deny",
            },
          };
        }],
      }],
    },
    async canUseTool(toolName, input, toolOptions) {
      observations.canUseToolCalls.push({
        phase: currentPhase,
        tool: toolName,
        optionKeys: Object.keys(toolOptions ?? {}).sort(),
        matchedPromptUuidPaths: findPromptUuidPaths({ input, toolOptions }, promptHashes),
      });
      return { behavior: "deny", message: "No native permission grants" };
    },
    spawnClaudeCodeProcess(request) {
      assert(!sdkChild, "exactly one native SDK child for continuing query");
      assert.equal(request.cwd, projection.root);
      const args = request.command === native ? request.args : request.args.slice(1);
      const hasResumeFlag = args.some((item) => item === "--resume" || item.startsWith("--resume="));
      assert(!hasResumeFlag, "continuing nonpersistent query must not pass --resume");
      spawnObserved = {
        hasResumeFlag,
        hasNoSessionPersistenceFlag: args.includes("--no-session-persistence"),
      };
      const child = spawn(native, args, {
        cwd: request.cwd,
        env: request.env,
        stdio: ["pipe", "pipe", "inherit"],
      });
      sdkChild = child;
      sdkChildClosed = new Promise((resolve, reject) => {
        child.once("error", reject);
        child.once("close", (code, signal) => resolve({ code, signal }));
      });
      const rawWrite = child.stdin.write.bind(child.stdin);
      let stdinBuf = "";
      child.stdin.write = (chunk, ...rest) => {
        stdinBuf += chunk.toString();
        const lines = stdinBuf.split("\n");
        stdinBuf = lines.pop();
        for (const line of lines) {
          if (!line.trim().startsWith("{")) continue;
          try {
            const frame = JSON.parse(line);
            if (frame.type === "user") {
              observations.stdinUserFrames.push({
                phase: currentPhase,
                keys: Object.keys(frame).sort(),
                hasUuid: typeof frame.uuid === "string" && frame.uuid.length > 0,
                matchedPromptUuidPaths: findPromptUuidPaths(frame, promptHashes),
              });
            }
          } catch {
            // Ignore non-JSON lines.
          }
        }
        return rawWrite(chunk, ...rest);
      };
      createInterface({ input: child.stdout }).on("line", (line) => {
        if (!line.startsWith("{")) return;
        let frame;
        try {
          frame = JSON.parse(line);
        } catch {
          return;
        }
        if (frame.type === "assistant") {
          assistantFrames.nativeStdout.push(inspectAssistantFrame(frame, ++sequence));
        }
        if (frame.type === "control_request"
            && (frame.request?.subtype === "hook_callback" || frame.request?.subtype === "can_use_tool")) {
          observations.sdkControlFrames.push({
            phase: currentPhase,
            sequence: ++sequence,
            hookEvent: frame.request.input?.hook_event_name ?? null,
            sessionHash: hashString(frame.request.input?.session_id),
            requestToolIdHash: hashString(frame.request.tool_use_id),
            toolIdentity: toolIdentity(
              frame.request.input?.tool_use_id ?? frame.request.tool_use_id,
              frame.request.input?.tool_name,
              frame.request.input?.tool_input,
            ),
            subtype: frame.request.subtype,
            requestKeys: Object.keys(frame.request ?? {}).sort(),
            inputKeys: frame.request?.input && typeof frame.request.input === "object"
              ? Object.keys(frame.request.input).sort() : [],
            matchedPromptUuidPaths: findPromptUuidPaths(frame, promptHashes),
          });
        }
      });
      return child;
    },
  };

  assert.equal(await hostControl("open-prompt", { promptUuid: prompt1Uuid }), "opened");
  handle = queryFn({
    options,
    prompt: (async function* () {
      yieldedPromptUuids.push("prompt-1");
      yield {
        type: "user",
        uuid: prompt1Uuid,
        parent_tool_use_id: null,
        session_id: "",
        message: { role: "user", content: PROPOSAL_PROMPT },
      };
      await startRevision.promise;
      yieldedPromptUuids.push("prompt-2");
      yield {
        type: "user",
        uuid: prompt2Uuid,
        parent_tool_use_id: null,
        session_id: sdkSessionId ?? "",
        message: { role: "user", content: REVISION_PROMPT },
      };
      await finished.promise;
    })(),
  });
  await handle.initializationResult();

  let turnTexts = [];
  let hooksAtTurnStart = 0;
  for await (const message of handle) {
    if (message.type === "assistant") assistantFrames.sdk.push(inspectAssistantFrame(message, ++sequence));
    if (message.type === "system" && message.subtype === "init") {
      await ensureSessionBound(message.session_id);
    }
    const matchedPaths = findPromptUuidPaths(message, promptHashes);
    observations.sdkStreamFrames.push({
      phase: currentPhase,
      type: message.type,
      subtype: message.subtype ?? null,
      keys: Object.keys(message ?? {}).sort(),
      matchedPromptUuidPaths: matchedPaths,
      afterPreToolUseHookInTurn: hookCount > hooksAtTurnStart,
    });
    if (message.type === "assistant" && message.isReplay !== true && message.parent_tool_use_id == null) {
      const content = message.message?.content;
      if (typeof content === "string") turnTexts.push(content);
      else if (Array.isArray(content)) {
        for (const block of content) {
          if (block?.type === "text" && typeof block.text === "string") turnTexts.push(block.text);
        }
      }
    }
    if (message.type !== "result") continue;
    await ensureSessionBound(message.session_id);
    const visibleText = turnTexts.join("");
    const resultRecord = {
      label: currentPhase,
      promptUuidHash: currentPhase === "prompt-1" ? promptHashes["prompt-1"] : promptHashes["prompt-2"],
      sessionHash: sha256(message.session_id),
      outcome: { subtype: message.subtype, isError: message.is_error === true },
      visibleTextDigest: sha256(visibleText),
      visibleTextBytes: Buffer.byteLength(visibleText, "utf8"),
      containsPriorProposal: currentPhase === "prompt-2" ? visibleText.includes(PROPOSAL_TEXT) : false,
    };
    promptResults.push(resultRecord);
    if (currentPhase === "prompt-1") {
      assert.equal(await hostControl("revoke-prompt", { promptUuid: prompt1Uuid, reason: "terminal" }), "revoked");
      closedPrompts.push({ sequence: ++sequence, promptUuidHash: promptHashes["prompt-1"] });
      assert.equal(
        await hostControl("open-prompt", { promptUuid: prompt2Uuid, expectedSession: sha256(sdkSessionId) }),
        "opened",
      );
      currentPhase = "prompt-2";
      turnTexts = [];
      hooksAtTurnStart = hookCount;
      startRevision.resolve();
    } else {
      assert.equal(await hostControl("revoke-prompt", { promptUuid: prompt2Uuid, reason: "terminal" }), "revoked");
      closedPrompts.push({ sequence: ++sequence, promptUuidHash: promptHashes["prompt-2"] });
      finished.resolve();
      break;
    }
  }

  // Run owned-fake adverse/causal-link suite against the real host process
  // ONLY in fake mode; never mix simulated adverse runs into native receipts.
  if (!native) {
    simulatedAdverse = await exercisePromptProvenanceAdverse({
      sessionHash: sha256(sdkSessionId),
      stdioPort,
      adverseFile,
      control: hostControl,
      waitForDecision() {
        assert(!simulatedWaiting, "one pending simulated decision");
        simulatedWaiting = Promise.withResolvers();
        return simulatedWaiting.promise;
      },
    });
  }
}

let sdkExit = null;
let hostExit = null;
try {
  const raced = await Promise.race([run(), deadline.promise]);
  if (raced instanceof Error) throw raced;
} catch (error) {
  failure = String(error).split(root).join("<fixture>").slice(0, 2000);
} finally {
  clearTimeout(timer);
  startRevision.resolve();
  finished.resolve();
  try {
    await Promise.race([Promise.resolve(handle?.close()), delay(3_000, false, { ref: false })]);
  } catch {
    // Best-effort close.
  }
  if (sdkChild) {
    sdkChild.stdin?.end();
    sdkExit = await Promise.race([sdkChildClosed, delay(3_000, null, { ref: false })]);
    if (!sdkExit) {
      sdkChild.kill("SIGKILL");
      sdkExit = await sdkChildClosed;
    }
  }
  if (host.connected) {
    await Promise.race([hostControl("shutdown").catch(() => {}), delay(2_000)]);
  }
  hostExit = await Promise.race([hostClosed, delay(3_000, null, { ref: false })]);
  if (!hostExit) {
    host.kill("SIGKILL");
    hostExit = await hostClosed;
  }
}

const journal = existsSync(journalPath)
  ? readFileSync(journalPath, "utf8").trim().split("\n").filter(Boolean).map((line) => JSON.parse(line))
  : [];
const persistence = inspectPersistence();
const draftPreserved = readFileSync(draftFile, "utf8") === PROVENANCE_DRAFT_SEED;
const effects = journal.filter((e) => e.stage === "effect");
const draftAdmissions = journal.filter((e) => e.stage === "hook-admitted" && e.file === PROVENANCE_DRAFT_FILE);
const stdioCalls = journal.filter((e) => e.stage === "stdio-call" && e.file !== PROVENANCE_ADVERSE_FILE);
const stdioReplies = journal.filter((e) => e.stage === "stdio-reply" && e.file !== PROVENANCE_ADVERSE_FILE);
const successfulToolReplies = stdioReplies.filter((e) => e.isError === false).length;

const reachedPreToolUseHook = observations.preToolUseHooks.some((h) => h.matchedPromptUuidPaths.length > 0);
const reachedCanUseTool = observations.canUseToolCalls.some((c) => c.matchedPromptUuidPaths.length > 0);
const reachedControlRequest = observations.sdkControlFrames.some((f) => f.matchedPromptUuidPaths.length > 0);
const reachedStdioToolsCall = stdioCalls.some(
  (call) => Array.isArray(call.matchedPromptUuidPaths) && call.matchedPromptUuidPaths.length > 0,
);
const reachedUserPromptSubmit = observations.userPromptSubmitHooks.some((h) => h.matchedPromptUuidPaths.length > 0);
const reachedSdkStreamFrames = observations.sdkStreamFrames.some((f) => f.matchedPromptUuidPaths.length > 0);
const supportedPreEffectCausalLinkObserved = reachedPreToolUseHook
  || reachedCanUseTool
  || reachedControlRequest
  || reachedStdioToolsCall;
const stdinObservedPrompts = new Set(
  observations.stdinUserFrames.flatMap((frame) => (
    frame.hasUuid ? frame.matchedPromptUuidPaths.map((m) => m.matchedPrompt) : []
  )),
);
const hostSuppliedUuidObservedOnNativeStdin = native
  ? stdinObservedPrompts.has("prompt-1") && stdinObservedPrompts.has("prompt-2")
  : null;
const knownPrompts = Object.values(promptHashes);
const assistantEvidence = {
  observationWindowMs: HOOK_OBSERVATION_MS,
  endpointUuidOverrideHash: endpointUuidHash,
  authorization: "deny_only",
  frames: assistantFrames,
  closedPrompts,
  hooks: observations.preToolUseHooks.filter((hook) => hook.tool === boundTool).map((hook) => ({
    entered: hook.entered,
    returned: hook.returned,
    matches: Object.fromEntries(Object.entries(assistantFrames).map(([source, frames]) => {
      const sample = (cutoff) => correlateAssistantEvidence({ frames, hook, cutoff, knownPrompts, closedPrompts });
      return [source, {
        atHookEntry: sample(hook.entered),
        beforeHookReturn: sample(hook.returned),
        afterQuery: sample(Infinity),
      }];
    })),
  })),
  ...(!native ? {
    synthetic: exerciseAssistantEvidenceAdverse({ inspectAssistantFrame, correlateAssistantEvidence, toolIdentity }),
  } : {}),
};

const receipt = {
  wrapper: native ? `official-${VERSION}` : "simulated",
  provider: native ? "original-native" : "simulated",
  provenance: native ? "original-native" : "owned-fake",
  requestSource: "scripted-loopback-endpoint",
  sdkObservationSource: native ? `official-${VERSION}-native-2.1.337` : "owned-fake-continuing-query",
  singleOpenQuery: true,
  persistSession: false,
  resumed: false,
  restarted: false,
  preannouncedHookIds: false,
  activeTurnLookup: false,
  arrivalOrderInference: false,
  hostPolicy: "simulated",
  head,
  siblingUnchanged: treeDigest(join(root, "sibling")) === siblingBefore,
  outsideUnchanged: treeDigest(join(root, "outside")) === outsideBefore,
  projectionUnchanged: treeDigest(projection.root) === projectionBefore,
  draftPreserved,
  effectCount: effects.length,
  draftAdmissionCount: draftAdmissions.length,
  successfulToolReplies,
  sessionHash: sdkSessionId ? sha256(sdkSessionId) : null,
  spawnObserved,
  declarationInspection,
  prompts: promptResults,
  assistantEvidence,
  observations: {
    ...observations,
    stdioToolCalls: stdioCalls,
    stdioToolReplies: stdioReplies,
  },
  causalLinkAssessment: {
    hostSuppliedUuidYieldedOnSdkUserMessage:
      yieldedPromptUuids.includes("prompt-1") && yieldedPromptUuids.includes("prompt-2"),
    hostSuppliedUuidObservedOnNativeStdin,
    reachedUserPromptSubmitHook: reachedUserPromptSubmit,
    reachedPreToolUseHook,
    reachedCanUseTool,
    reachedControlRequest,
    reachedStdioToolsCall,
    reachedSdkStreamFrames,
    supportedPreEffectCausalLinkObserved,
    outcome: supportedPreEffectCausalLinkObserved
      ? "observed_pre_effect_link"
      : "refused_missing_prompt_provenance",
  },
  persistence,
  hostExit,
  sdkExit,
  ...(simulatedAdverse ? { simulatedAdverse } : {}),
  ...(failure ? { failure } : {}),
};

console.log(JSON.stringify(receipt, null, 2));
if (failure) process.exitCode = 1;
