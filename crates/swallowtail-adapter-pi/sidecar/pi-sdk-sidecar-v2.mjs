// swallowtail-pi-sdk-sidecar — source-tagged Swallowtail adapter asset.
//
// This file is owned by the `swallowtail-adapter-pi` crate source tag. The
// consuming application provisions the exact approved Node runtime, this entry
// point, and the exact `@earendil-works/pi-coding-agent` SDK package through a
// host-approved launch recipe. This process speaks the private strict LF-JSON
// wire `swallowtail-pi-sdk-jsonl-v2` on stdin/stdout and nothing else. The
// exact SDK module path, agent directory, and session directory arrive through
// the application-approved environment (`PI_SDK_SIDECAR_SDK_MODULE`,
// `PI_SDK_SIDECAR_AGENT_DIR`, `PI_SDK_SIDECAR_SESSION_DIR`), never through
// ambient discovery; `process.argv` is intentionally unused.
//
// Ambient behavior is suppressed by construction: in-memory settings with
// retry, compaction, and cache warming disabled, resource loading restricted
// to explicit no-* flags, no model network, no extension/skill/prompt/theme/
// context loading, and no update checks. Unknown semantics fail closed.

import { createHash } from "node:crypto";
import { readFile, realpath } from "node:fs/promises";
import { findPackageJSON } from "node:module";
import { isAbsolute, join, relative, sep } from "node:path";
import { pathToFileURL } from "node:url";
import process from "node:process";

const WIRE = "swallowtail-pi-sdk-jsonl-v2";
const BEHAVIOR = "pi.sdk-sidecar-v2";
const SIDECAR_SOURCE = "swallowtail-pi-sdk-sidecar-v2@0.8.0";
const SDK_PACKAGE = "@earendil-works/pi-coding-agent";
const QUALIFIED_SDK_VERSIONS = new Set([
  "1.1.0",
  "1.2.0",
  "1.3.0",
  "1.4.0",
  "1.5.0",
  "1.5.1",
  "1.5.2",
  "1.6.0",
  "1.6.1",
  "1.7.0",
  "1.8.0",
]);
const QUALIFIED_NODE_VERSIONS = new Set(["22.23.2", "22.23.3"]);

// Record bounds include the LF delimiter.
const MAXIMUM_COMMAND_RECORD_BYTES = 2 * 1024 * 1024;
const MAXIMUM_OUTPUT_RECORD_BYTES = 1024 * 1024;
const MAXIMUM_COMMAND_ID_BYTES = 128;
const MAXIMUM_TURN_ID_BYTES = 1024;
const MAXIMUM_TRACKED_TURN_IDS = 4096;
const MAXIMUM_PENDING_COMMANDS = 16;
const MAXIMUM_REPLAY_ITEMS = 1024;
const MAXIMUM_IMAGE_BYTES = 1024 * 1024;
const MAXIMUM_CATALOGUE_MODELS = 256;
const MAXIMUM_CATALOGUE_TEXT_BYTES = 256;
const TOOLS = ["read", "grep", "find", "ls"];

// Application-provisioned inputs arrive through the host-approved environment,
// never through ambient discovery: the host launches this process with a
// fully cleared environment containing only approved entries.
const ENV_SDK_MODULE = "PI_SDK_SIDECAR_SDK_MODULE";
const ENV_AGENT_DIR = "PI_SDK_SIDECAR_AGENT_DIR";
const ENV_SESSION_DIR = "PI_SDK_SIDECAR_SESSION_DIR";

const COMMANDS = new Set([
  "bootstrap",
  "session_new",
  "session_switch",
  "session_replay",
  "prompt",
  "steer",
  "follow_up",
  "abort",
  "state",
  "close",
]);

const QUALIFIED_UPDATE_KINDS = new Set([
  "start",
  "text_start",
  "text_delta",
  "text_end",
  "thinking_start",
  "thinking_delta",
  "thinking_end",
  "toolcall_start",
  "toolcall_delta",
  "toolcall_end",
  "done",
  "error",
]);

const PROGRESS_EVENTS = new Set([
  "queue_update",
  "session_info_changed",
  "thinking_level_changed",
  "entry_appended",
]);

const DISABLED_FEATURE_EVENTS = new Set([
  "compaction_start",
  "compaction_end",
  "auto_retry_start",
  "auto_retry_end",
  "summarization_retry_scheduled",
  "summarization_retry_attempt_start",
  "summarization_retry_finished",
  "bash_execution_update",
]);

// Keep the stdout wire exclusive: SDK or dependency console output must never
// corrupt framing. Diagnostics belong on stderr, which the host bounds.
console.log = (...args) => process.stderr.write(`${args.join(" ")}\n`);
console.info = console.log;
console.warn = console.log;
console.error = console.log;

class SidecarFailure extends Error {
  constructor(code) {
    super(code);
    this.code = code;
  }
}

const state = {
  runtime: null,
  sessionManager: null,
  sessionDir: null,
  catalogued: false,
  unsubscribe: null,
  activeTurnId: null,
  usedTurnIds: new Set(),
  controlsInFlight: 0,
  pending: new Map(),
  usedIds: new Set(),
  closed: false,
  terminating: false,
};

let writes = Promise.resolve();

function writeRecord(record) {
  const line = `${JSON.stringify(record)}\n`;
  if (Buffer.byteLength(line) > MAXIMUM_OUTPUT_RECORD_BYTES) {
    return Promise.reject(new SidecarFailure("record_too_large"));
  }
  const write = writes.then(
    () =>
      new Promise((resolve, reject) => {
        process.stdout.write(line, (error) => (error ? reject(error) : resolve()));
      }),
  );
  // Keep the queue usable after a failed write. The rejection still reaches the
  // caller that awaits this record, but one broken write must not leave the
  // global chain rejected and silently drop every later record.
  writes = write.catch(() => {});
  return write;
}

async function respond(id, command, success, body) {
  const record = { type: "response", id, command, success };
  if (success) {
    record.data = body ?? {};
  } else {
    record.failure = body;
  }
  await writeRecord(record);
}

async function respondFailure(id, command, code) {
  await respond(id, command, false, { code, message: `sidecar command failed: ${code}` });
}

async function emitDiagnostic(level, code) {
  await writeRecord({
    type: "diagnostic",
    level,
    code,
    message: `sidecar diagnostic: ${code}`,
  });
}

async function terminal(code) {
  if (state.terminating) {
    return;
  }
  state.terminating = true;
  process.stdin.pause();
  try {
    await writeRecord({
      type: "terminal",
      failure: { code, message: `sidecar terminated: ${code}` },
    });
  } finally {
    process.exit(1);
  }
}

function usageProjection(usage) {
  if (!usage || typeof usage !== "object") {
    return undefined;
  }
  const fields = ["input", "output", "cacheRead", "cacheWrite"];
  if (!fields.every((field) => Number.isSafeInteger(usage[field]) && usage[field] >= 0)) {
    return undefined;
  }
  return {
    input: usage.input,
    output: usage.output,
    cacheRead: usage.cacheRead,
    cacheWrite: usage.cacheWrite,
  };
}

function projectMessageUpdate(event) {
  const update = event.assistantMessageEvent;
  if (!update || !QUALIFIED_UPDATE_KINDS.has(update.type)) {
    return "unknown";
  }
  switch (update.type) {
    case "text_delta":
      return { event: "output_delta", delta: String(update.delta ?? "") };
    case "thinking_delta":
      return { event: "reasoning_delta", delta: String(update.delta ?? "") };
    case "thinking_start":
      return { event: "reasoning_start" };
    case "thinking_end":
      return { event: "reasoning_end" };
    default:
      return { event: "progress" };
  }
}

function projectEvent(event) {
  switch (event.type) {
    case "agent_start":
      return { event: "agent_start" };
    case "turn_start":
      return { event: "turn_start" };
    case "turn_end":
      return { event: "turn_end" };
    case "agent_end":
      if (event.willRetry === true) {
        return "retry";
      }
      return { event: "agent_end" };
    case "agent_settled":
      return { event: "agent_settled" };
    case "message_start":
      return event.message?.role === "assistant"
        ? { event: "message_start", role: "assistant" }
        : { event: "progress" };
    case "message_update":
      return projectMessageUpdate(event);
    case "message_end": {
      const message = event.message;
      if (message?.role !== "assistant") {
        return { event: "progress" };
      }
      const record = {
        event: "message_end",
        role: "assistant",
        stopReason: String(message.stopReason ?? ""),
      };
      const usage = usageProjection(message.usage);
      if (usage) {
        record.usage = usage;
      }
      return record;
    }
    case "tool_execution_start":
    case "tool_execution_update":
      return {
        event: event.type,
        toolCallId: String(event.toolCallId ?? ""),
        toolName: String(event.toolName ?? ""),
      };
    case "tool_execution_end":
      return {
        event: "tool_execution_end",
        toolCallId: String(event.toolCallId ?? ""),
        toolName: String(event.toolName ?? ""),
        isError: event.isError === true,
      };
    default:
      if (PROGRESS_EVENTS.has(event.type)) {
        return { event: "progress" };
      }
      if (DISABLED_FEATURE_EVENTS.has(event.type)) {
        return "disabled";
      }
      return "unknown";
  }
}

function subscribeSession(session) {
  if (state.unsubscribe) {
    state.unsubscribe();
    state.unsubscribe = null;
  }
  state.unsubscribe = session.subscribe((event) => {
    const projected = projectEvent(event);
    if (projected === "unknown") {
      void terminal("unknown_event");
    } else if (projected === "disabled") {
      void terminal("unexpected_event");
    } else if (projected === "retry") {
      void terminal("retry_observed");
    } else {
      if (projected.event === "agent_settled") {
        state.activeTurnId = null;
      }
      void writeRecord({ type: "event", ...projected }).catch(() => terminal("write_failed"));
    }
  });
}

function sessionSnapshot() {
  const session = state.runtime.session;
  return {
    provider: String(session.model?.provider ?? ""),
    model: String(session.model?.id ?? ""),
    thinkingLevel: String(session.thinkingLevel ?? ""),
    cwd: state.runtime.cwd,
    sessionRef: session.sessionId ?? null,
    sessionId: session.sessionId,
    idle: session.isIdle === true,
    streaming: session.isStreaming === true,
    messages: session.messages.length,
    tools: session.getActiveToolNames(),
  };
}

function requireBootstrapped() {
  if (!state.runtime) {
    throw new SidecarFailure("not_bootstrapped");
  }
  return state.runtime;
}

function requireString(params, field) {
  const value = params[field];
  if (typeof value !== "string" || value.length === 0) {
    throw new SidecarFailure("invalid_command");
  }
  return value;
}

function requireExactParams(params, allowed) {
  if (!params || typeof params !== "object" || Array.isArray(params)) {
    throw new SidecarFailure("invalid_command");
  }
  for (const key of Object.keys(params)) {
    if (!allowed.includes(key)) {
      throw new SidecarFailure("invalid_command");
    }
  }
  return params;
}

function parseImages(params) {
  if (params.images === undefined) {
    return undefined;
  }
  if (!Array.isArray(params.images) || params.images.length > 1) {
    throw new SidecarFailure("invalid_command");
  }
  return params.images.map((image) => {
    if (
      !image ||
      typeof image !== "object" ||
      image.mimeType !== "image/png" ||
      typeof image.data !== "string" ||
      image.data.length === 0 ||
      image.data.length > Math.ceil(MAXIMUM_IMAGE_BYTES / 3) * 4
    ) {
      throw new SidecarFailure("invalid_command");
    }
    return { type: "image", data: image.data, mimeType: image.mimeType };
  });
}

function requireEnvironment(name) {
  const value = process.env[name];
  if (typeof value !== "string" || value.length === 0) {
    throw new SidecarFailure("missing_environment");
  }
  return value;
}

async function verifySdkDependencies(entry, manifest, sdkVersion, checked = new Set()) {
  const earlyRelease = sdkVersion === "1.1.0" || sdkVersion === "1.2.0";
  for (const dependency of Object.keys(manifest.dependencies ?? {})) {
    if (!dependency.startsWith("@earendil-works/")) {
      continue;
    }
    // The early SDK fixtures resolved telemetry and Chord's Pi packages to 1.8.0.
    const earlyCompanion = earlyRelease && [
      "@earendil-works/chord",
      "@earendil-works/pi-schema",
      "@earendil-works/pi-telemetry",
    ].includes(dependency);
    const expectedVersion = earlyCompanion ? "1.8.0" : sdkVersion;
    let dependencyPath;
    let resolved;
    try {
      dependencyPath = await realpath(findPackageJSON(dependency, entry));
      resolved = JSON.parse(await readFile(dependencyPath, "utf8"));
    } catch {
      throw new SidecarFailure("sdk_dependency_mismatch");
    }
    if (resolved.name !== dependency || resolved.version !== expectedVersion) {
      throw new SidecarFailure("sdk_dependency_mismatch");
    }
    if (!checked.has(dependencyPath)) {
      checked.add(dependencyPath);
      await verifySdkDependencies(pathToFileURL(dependencyPath), resolved, sdkVersion, checked);
    }
  }
}

async function importSdk(expectedVersion) {
  let sdk;
  let version;
  try {
    const entry = pathToFileURL(await realpath(requireEnvironment(ENV_SDK_MODULE)));
    const manifest = JSON.parse(await readFile(findPackageJSON(entry), "utf8"));
    if (manifest.name !== SDK_PACKAGE || manifest.version !== expectedVersion) {
      throw new SidecarFailure("sdk_version_mismatch");
    }
    await verifySdkDependencies(entry, manifest, manifest.version);
    version = manifest.version;
    sdk = await import(entry.href);
  } catch (error) {
    if (error instanceof SidecarFailure) {
      throw error;
    }
    throw new SidecarFailure("sdk_unavailable");
  }
  const required = [
    "VERSION",
    "createAgentSessionRuntime",
    "createAgentSessionServices",
    "createAgentSessionFromServices",
    "SessionManager",
    "SettingsManager",
    "ModelRuntime",
  ];
  if (!required.every((name) => sdk[name] !== undefined && sdk[name] !== null)) {
    throw new SidecarFailure("sdk_export_missing");
  }
  if (sdk.VERSION !== version) {
    throw new SidecarFailure("sdk_version_mismatch");
  }
  return sdk;
}

async function handleCatalogue(identity, sdk) {
  const agentDir = requireEnvironment(ENV_AGENT_DIR);
  const modelRuntime = await sdk.ModelRuntime.create({
    authPath: join(agentDir, "auth.json"),
    modelsPath: null,
    allowModelNetwork: false,
  });
  const models = [];
  for (const provider of modelRuntime.getProviders()) {
    let available;
    try {
      available = await modelRuntime.getAvailable(provider.id);
    } catch {
      throw new SidecarFailure("catalogue_unavailable");
    }
    for (const model of available) {
      const providerId = String(model?.provider ?? "");
      const id = String(model?.id ?? "");
      if (
        providerId.length === 0 ||
        id.length === 0 ||
        providerId.length > MAXIMUM_CATALOGUE_TEXT_BYTES ||
        id.length > MAXIMUM_CATALOGUE_TEXT_BYTES ||
        models.length >= MAXIMUM_CATALOGUE_MODELS
      ) {
        throw new SidecarFailure("catalogue_overflow");
      }
      models.push({ provider: providerId, id });
    }
  }
  state.catalogued = true;
  return {
    ...identity,
    models,
  };
}

async function handleBootstrap(params) {
  if (state.runtime || state.catalogued) {
    throw new SidecarFailure("already_bootstrapped");
  }
  requireExactParams(params, ["cwd", "provider", "model", "thinkingLevel", "catalogueOnly", "identity"]);
  const catalogueOnly = params.catalogueOnly === true;
  if (params.catalogueOnly !== undefined && (!catalogueOnly || Object.keys(params).length !== 2)) {
    throw new SidecarFailure("invalid_command");
  }
  // Match the selected wire and shipped file before importing any SDK code.
  const sourceSha256 = createHash("sha256").update(await readFile(new URL(import.meta.url))).digest("hex");
  const identity = {
    wire: WIRE,
    sidecarSource: SIDECAR_SOURCE,
    sourceSha256,
    behavior: BEHAVIOR,
    sdkPackage: SDK_PACKAGE,
    sdkVersion: params.identity?.sdkVersion,
    nodeVersion: process.versions.node,
  };
  requireExactParams(params.identity, Object.keys(identity));
  if (!Object.entries(identity).every(([key, value]) => params.identity[key] === value)) {
    throw new SidecarFailure("identity_mismatch");
  }
  if (!QUALIFIED_NODE_VERSIONS.has(identity.nodeVersion)) {
    throw new SidecarFailure("node_runtime_unsupported");
  }
  const cwd = catalogueOnly ? undefined : requireString(params, "cwd");
  const thinkingLevel = params.thinkingLevel;
  if (thinkingLevel !== undefined && typeof thinkingLevel !== "string") {
    throw new SidecarFailure("invalid_command");
  }
  process.env.PI_OFFLINE = process.env.PI_OFFLINE ?? "1";
  if (!QUALIFIED_SDK_VERSIONS.has(identity.sdkVersion)) {
    throw new SidecarFailure("sdk_version_mismatch");
  }
  const sdk = await importSdk(identity.sdkVersion);
  if (catalogueOnly) {
    return handleCatalogue(identity, sdk);
  }
  const provider = requireString(params, "provider");
  const modelId = requireString(params, "model");
  const agentDir = requireEnvironment(ENV_AGENT_DIR);
  const sessionDir = requireEnvironment(ENV_SESSION_DIR);

  const settingsManager = sdk.SettingsManager.inMemory({
    retry: { enabled: false },
    compaction: { enabled: false },
    cacheWarming: "off",
  });
  const modelRuntime = await sdk.ModelRuntime.create({
    authPath: join(agentDir, "auth.json"),
    modelsPath: null,
    allowModelNetwork: false,
  });
  const resourceLoaderOptions = {
    noExtensions: true,
    noSkills: true,
    noPromptTemplates: true,
    noThemes: true,
    noContextFiles: true,
  };
  let resolvedModel;
  const createRuntime = async ({ cwd: sessionCwd, sessionManager, sessionStartEvent }) => {
    const services = await sdk.createAgentSessionServices({
      cwd: sessionCwd,
      agentDir,
      settingsManager,
      modelRuntime,
      resourceLoaderOptions,
    });
    resolvedModel ??= await modelRuntime.getModel(provider, modelId);
    if (!resolvedModel) {
      throw new SidecarFailure("model_unknown");
    }
    const created = await sdk.createAgentSessionFromServices({
      services,
      sessionManager,
      sessionStartEvent,
      model: resolvedModel,
      tools: TOOLS,
      ...(thinkingLevel === undefined ? {} : { thinkingLevel }),
    });
    return { ...created, services, diagnostics: services.diagnostics };
  };

  let runtime;
  try {
    runtime = await sdk.createAgentSessionRuntime(createRuntime, {
      cwd,
      agentDir,
      sessionManager: sdk.SessionManager.create(cwd, sessionDir),
    });
  } catch (error) {
    if (error instanceof SidecarFailure) {
      throw error;
    }
    throw new SidecarFailure("construction_failed");
  }
  if (runtime.cwd !== cwd) {
    throw new SidecarFailure("cwd_mismatch");
  }
  state.runtime = runtime;
  state.sessionManager = sdk.SessionManager;
  state.sessionDir = sessionDir;
  runtime.setRebindSession((session) => {
    subscribeSession(session);
    return Promise.resolve();
  });
  subscribeSession(runtime.session);
  for (const diagnostic of runtime.diagnostics ?? []) {
    await emitDiagnostic(diagnostic.type === "error" ? "error" : "warning", "sdk_diagnostic");
  }
  if (runtime.modelFallbackMessage !== undefined) {
    await emitDiagnostic("warning", "model_fallback");
  }
  const snapshot = sessionSnapshot();
  if (typeof snapshot.sessionRef !== "string") {
    throw new SidecarFailure("session_reference_missing");
  }
  return {
    ...identity,
    ...snapshot,
  };
}

async function handleSessionNew() {
  const runtime = requireBootstrapped();
  await runtime.newSession();
  const snapshot = sessionSnapshot();
  if (typeof snapshot.sessionRef !== "string") {
    throw new SidecarFailure("session_reference_missing");
  }
  return { sessionRef: snapshot.sessionRef, sessionId: snapshot.sessionId, cwd: snapshot.cwd };
}

async function handleSessionSwitch(params) {
  const runtime = requireBootstrapped();
  requireExactParams(params, ["sessionRef", "expectedCwd"]);
  const sessionRef = requireString(params, "sessionRef");
  const expectedCwd = requireString(params, "expectedCwd");
  let sessions;
  try {
    sessions = await state.sessionManager.listAll(state.sessionDir);
  } catch {
    throw new SidecarFailure("session_invalid");
  }
  const matches = sessions.filter((session) => session?.id === sessionRef);
  if (matches.length === 0) {
    throw new SidecarFailure("session_not_found");
  }
  if (matches.length !== 1) {
    throw new SidecarFailure("session_ambiguous");
  }
  let sessionPath;
  try {
    const [sessionRoot, candidate] = await Promise.all([
      realpath(state.sessionDir),
      realpath(matches[0].path),
    ]);
    const contained = relative(sessionRoot, candidate);
    if (contained === "" || contained === ".." || contained.startsWith(`..${sep}`) || isAbsolute(contained)) {
      throw new SidecarFailure("session_outside_root");
    }
    sessionPath = candidate;
  } catch (error) {
    if (error instanceof SidecarFailure) {
      throw error;
    }
    throw new SidecarFailure("session_invalid");
  }
  try {
    await runtime.switchSession(sessionPath, { cwdOverride: expectedCwd });
  } catch {
    throw new SidecarFailure("session_invalid");
  }
  if (runtime.cwd !== expectedCwd) {
    throw new SidecarFailure("cwd_mismatch");
  }
  const snapshot = sessionSnapshot();
  if (snapshot.sessionRef !== sessionRef) {
    throw new SidecarFailure("session_substituted");
  }
  return {
    effectiveCwd: snapshot.cwd,
    sessionRef: snapshot.sessionRef,
    sessionId: snapshot.sessionId,
    messages: snapshot.messages,
  };
}

function projectReplayItem(message, sequence) {
  switch (message.role) {
    case "user": {
      const parts = Array.isArray(message.content) ? message.content : [];
      const text =
        typeof message.content === "string"
          ? message.content
          : parts
              .filter((part) => part?.type === "text")
              .map((part) => String(part.text ?? ""))
              .join("");
      const images = parts.filter((part) => part?.type === "image").length;
      return { sequence, item: { kind: "user", text, images } };
    }
    case "assistant": {
      const parts = (Array.isArray(message.content) ? message.content : []).map((part) => {
        switch (part?.type) {
          case "text":
            return { type: "text", text: String(part.text ?? "") };
          case "thinking":
            return { type: "thinking", thinking: String(part.thinking ?? "") };
          case "toolCall":
            return {
              type: "tool_call",
              name: String(part.name ?? ""),
              arguments: part.arguments ?? {},
            };
          default:
            throw new SidecarFailure("replay_unknown_message");
        }
      });
      const item = {
        kind: "assistant",
        parts,
        stopReason: String(message.stopReason ?? ""),
      };
      const usage = usageProjection(message.usage);
      if (usage) {
        item.usage = usage;
      }
      return { sequence, item };
    }
    case "toolResult": {
      const parts = Array.isArray(message.content) ? message.content : [];
      const text = parts
        .filter((part) => part?.type === "text")
        .map((part) => String(part.text ?? ""))
        .join("");
      return {
        sequence,
        item: {
          kind: "tool_result",
          toolName: String(message.toolName ?? ""),
          isError: message.isError === true,
          text,
        },
      };
    }
    default:
      throw new SidecarFailure("replay_unknown_message");
  }
}

async function handleSessionReplay(params) {
  const runtime = requireBootstrapped();
  requireExactParams(params, ["maxItems"]);
  const maxItems = params.maxItems ?? MAXIMUM_REPLAY_ITEMS;
  if (!Number.isSafeInteger(maxItems) || maxItems < 1 || maxItems > MAXIMUM_REPLAY_ITEMS) {
    throw new SidecarFailure("invalid_command");
  }
  const messages = [];
  for (const message of runtime.session.messages) {
    // Pi persists its system prompt and tool declarations alongside visible messages.
    if (message.role === "system") {
      continue;
    }
    if (messages.length === maxItems) {
      throw new SidecarFailure("replay_overflow");
    }
    messages.push(message);
  }
  let sequence = 0;
  for (const message of messages) {
    const record = { type: "event", event: "replay_item", ...projectReplayItem(message, sequence) };
    const line = JSON.stringify(record);
    if (Buffer.byteLength(line) + 1 > MAXIMUM_OUTPUT_RECORD_BYTES) {
      throw new SidecarFailure("replay_item_too_large");
    }
    await writeRecord(record);
    sequence += 1;
  }
  return { items: sequence, complete: true };
}

async function handlePrompt(params) {
  const runtime = requireBootstrapped();
  requireExactParams(params, ["turnId", "text", "images"]);
  const turnId = requireString(params, "turnId");
  const text = requireString(params, "text");
  const images = parseImages(params);
  const session = runtime.session;
  if (state.activeTurnId !== null || state.controlsInFlight !== 0 || session.isStreaming || !session.isIdle) {
    throw new SidecarFailure("turn_active");
  }
  // Preserve exact duplicate detection for this connection, within the host's
  // command budget. Evicting an ID could let a delayed control name a new turn.
  if (
    Buffer.byteLength(turnId) > MAXIMUM_TURN_ID_BYTES ||
    state.usedTurnIds.size >= MAXIMUM_TRACKED_TURN_IDS ||
    state.usedTurnIds.has(turnId)
  ) {
    throw new SidecarFailure("invalid_command");
  }
  state.usedTurnIds.add(turnId);
  state.activeTurnId = turnId;
  // Respond at acceptance so steering, follow-up, abort, and close stay
  // reachable while the run streams; the run's outcome arrives through the
  // subscribed event stream, never through this response.
  const accepted = await new Promise((resolve) => {
    const settleWithoutAcceptance = () => resolve(false);
    void Promise.resolve()
      .then(() => session.prompt(text, {
        images,
        expandPromptTemplates: false,
        preflightResult: (result) => resolve(result === "started"),
      }))
      .then(settleWithoutAcceptance, settleWithoutAcceptance);
  });
  if (!accepted) {
    if (state.activeTurnId === turnId) {
      state.activeTurnId = null;
    }
    throw new SidecarFailure("prompt_rejected");
  }
  return { accepted: true };
}

async function withTurnControl(params, allowed, control) {
  const { session } = requireBootstrapped();
  requireExactParams(params, allowed);
  if (requireString(params, "turnId") !== state.activeTurnId) {
    throw new SidecarFailure("turn_released");
  }
  state.controlsInFlight += 1;
  try {
    await control(session);
    return {};
  } finally {
    state.controlsInFlight -= 1;
  }
}

async function handleState() {
  requireBootstrapped();
  return sessionSnapshot();
}

async function handleClose(id, command) {
  state.closed = true;
  if (state.runtime) {
    try {
      if (state.unsubscribe) {
        state.unsubscribe();
        state.unsubscribe = null;
      }
      await state.runtime.dispose();
    } catch {
      state.runtime = null;
      state.sessionManager = null;
      state.sessionDir = null;
      await respondFailure(id, command, "dispose_failed");
      await writes;
      process.exit(1);
      return;
    }
    state.runtime = null;
    state.sessionManager = null;
    state.sessionDir = null;
  }
  await respond(id, command, true, {});
  await writes;
  process.exit(0);
}

async function dispatch(record) {
  const { id, command } = record;
  const params = record.params ?? {};
  if (command === "close") {
    await handleClose(id, command);
    return;
  }
  try {
    let data;
    switch (command) {
      case "bootstrap":
        data = await handleBootstrap(params);
        break;
      case "session_new":
        data = await handleSessionNew();
        break;
      case "session_switch":
        data = await handleSessionSwitch(params);
        break;
      case "session_replay":
        data = await handleSessionReplay(params);
        break;
      case "prompt":
        data = await handlePrompt(params);
        break;
      case "steer":
        data = await withTurnControl(params, ["turnId", "text"], (session) =>
          session.steer(requireString(params, "text")));
        break;
      case "follow_up":
        data = await withTurnControl(params, ["turnId", "text"], (session) =>
          session.followUp(requireString(params, "text")));
        break;
      case "abort":
        data = await withTurnControl(params, ["turnId"], (session) => session.abort());
        break;
      case "state":
        data = await handleState();
        break;
      default:
        throw new SidecarFailure("unknown_command");
    }
    await respond(id, command, true, data);
  } catch (error) {
    if (error instanceof SidecarFailure) {
      await respondFailure(id, command, error.code);
    } else {
      await respondFailure(id, command, "command_failed");
    }
  } finally {
    state.pending.delete(id);
  }
}

function validCommandId(id) {
  return (
    typeof id === "string" &&
    id.length > 0 &&
    Buffer.byteLength(id) <= MAXIMUM_COMMAND_ID_BYTES &&
    ![...id].some((character) => character.charCodeAt(0) < 0x20 || character.charCodeAt(0) === 0x7f)
  );
}

function handleLine(line) {
  if (line.length === 0) {
    return terminal("empty_record");
  }
  let record;
  try {
    record = JSON.parse(line);
  } catch {
    return terminal("malformed_json");
  }
  if (!record || record.type !== "command") {
    return terminal(record?.type === undefined ? "missing_type" : "unknown_record");
  }
  if (!validCommandId(record.id) || typeof record.command !== "string") {
    return terminal("invalid_command");
  }
  if (state.usedIds.has(record.id)) {
    return terminal("command_id_reused");
  }
  state.usedIds.add(record.id);
  state.pending.set(record.id, record.command);
  if (state.pending.size > MAXIMUM_PENDING_COMMANDS) {
    return terminal("too_many_pending");
  }
  return dispatch({ id: record.id, command: record.command, params: record.params });
}

const partial = Buffer.alloc(MAXIMUM_COMMAND_RECORD_BYTES - 1);
const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
let buffered = 0;
process.stdin.on("data", (chunk) => {
  let offset = 0;
  while (offset < chunk.length && !state.terminating && !state.closed) {
    const end = chunk.indexOf(0x0a, offset);
    const limit = end === -1 ? chunk.length : end;
    const bytes = limit - offset;
    if (buffered + bytes > partial.length) {
      void terminal("record_too_large");
      return;
    }
    chunk.copy(partial, buffered, offset, limit);
    buffered += bytes;
    if (end === -1) {
      return;
    }
    let line;
    try {
      line = utf8.decode(partial.subarray(0, buffered));
    } catch {
      void terminal("malformed_json");
      return;
    }
    buffered = 0;
    offset = end + 1;
    void handleLine(line);
  }
});
process.stdin.on("end", () => {
  if (state.terminating) {
    return;
  }
  if (buffered !== 0) {
    void terminal("missing_lf");
    return;
  }
  if (state.closed) {
    return;
  }
  if (state.runtime) {
    Promise.resolve(state.runtime.dispose())
      .catch(() => {
        process.exitCode = 1;
      })
      .finally(() => process.exit(process.exitCode ?? 0));
  } else {
    process.exit(0);
  }
});
process.on("unhandledRejection", () => {
  void terminal("internal_error");
});
