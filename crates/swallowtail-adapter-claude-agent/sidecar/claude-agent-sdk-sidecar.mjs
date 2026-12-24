// swallowtail-claude-agent-sdk-sidecar — source-tagged Swallowtail adapter asset.
//
// This file is owned by the `swallowtail-adapter-claude-agent` crate source
// tag. The consuming application provisions the exact approved Node runtime,
// this entry point, the exact `@anthropic-ai/claude-agent-sdk` package, its
// peer dependencies, and the exact platform package that carries the native
// `claude` binary. Swallowtail never installs, vendors, updates, repairs, or
// redistributes any of them.
//
// This process speaks the private strict LF-JSON wire
// `swallowtail-claude-agent-sdk-jsonl-v1` on stdin/stdout and nothing else.
// The provisioned SDK module, native binary, and shipped manifest arrive
// through the application-approved environment
// (`CLAUDE_AGENT_SDK_SIDECAR_SDK_MODULE`,
// `CLAUDE_AGENT_SDK_SIDECAR_NATIVE_BINARY`,
// `CLAUDE_AGENT_SDK_SIDECAR_MANIFEST`), never through ambient discovery;
// `process.argv` is intentionally unused.
//
// Credential non-custody is structural, not incidental. Only the `.` entry
// point is imported. The `/bridge` and `/browser` subpaths, which declare raw
// access tokens, minted worker credentials, and OAuth credential messages,
// are never imported and never named here as reachable module specifiers.
// No API-key helper, cloud auth refresh, or token field is ever set, read, or
// forwarded, and `env` is always passed explicitly so the native binary can
// never silently inherit an API key and switch away from the user's
// subscription.
//
// Ambient behavior is suppressed by construction: empty setting sources, an
// explicit empty SDK skill list, MCP servers only from the host's declared
// stdio set, no plugins, no hooks, no subagents, and no ambient system prompt.
// A selected bundle, when present, is the one explicit labelled system-prompt
// append below; provider-owned session persistence is opt-in, and the tool set
// is explicit. Unknown semantics fail closed.
//
// The admitted tool set and the permission mode are decided by the host and
// arrive on `open`. This process never widens either: an unadmitted tool is
// denied without asking, an unknown tool name is refused before the SDK is
// constructed, and `bypassPermissions` — along with every other
// auto-approving upstream mode — is refused the same way and can never reach
// the SDK.
//
// The SDK supplies no joined stop: its cleanup races a bounded timer and
// discards the outcome, and its own escalation is unref'd and reaches only
// the direct child. This sidecar therefore holds its own native child handle
// through `spawnClaudeCodeProcess`, joins that handle independently of SDK
// cleanup, and reports an explicit three-valued close state. `unconfirmed` is
// a cleanup failure that the host escalates through its descendant-tree
// termination authority; it is never a slow success.

import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { realpathSync } from "node:fs";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { pathToFileURL } from "node:url";
import process from "node:process";

const WIRE = "swallowtail-claude-agent-sdk-jsonl-v1";
const BEHAVIOR = "claude-agent.sdk-v1";
const SDK_PACKAGE = "@anthropic-ai/claude-agent-sdk";
const MAINTAINED_NATIVE_BY_SDK = new Map([
  ["0.3.284", "2.1.284"],
  ["0.3.285", "2.1.285"],
  ["0.3.286", "2.1.286"],
  ["0.3.287", "2.1.287"],
  ["0.3.288", "2.1.288"],
  ["0.3.289", "2.1.289"],
  ["0.3.290", "2.1.290"],
  ["0.3.291", "2.1.291"],
  ["0.3.292", "2.1.292"],
  ["0.3.293", "2.1.293"],
  ["0.3.294", "2.1.294"],
  ["0.3.295", "2.1.295"],
  ["0.3.296", "2.1.296"],
  ["0.3.299", "2.1.299"],
  ["0.3.300", "2.1.300"],
  ["0.3.301", "2.1.301"],
  ["0.3.302", "2.1.302"],
  ["0.3.303", "2.1.303"],
  ["0.3.304", "2.1.304"],
  ["0.3.305", "2.1.305"],
  ["0.3.306", "2.1.306"],
  ["0.3.307", "2.1.307"],
  ["0.3.308", "2.1.308"],
  ["0.3.309", "2.1.309"],
  ["0.3.310", "2.1.310"],
  ["0.3.311", "2.1.311"],
  ["0.3.312", "2.1.312"],
  ["0.3.314", "2.1.314"],
  ["0.3.315", "2.1.315"],
  ["0.3.316", "2.1.316"],
  ["0.3.317", "2.1.317"],
  ["0.3.318", "2.1.318"],
  ["0.3.319", "2.1.319"],
  ["0.3.321", "2.1.321"],
  ["0.3.322", "2.1.322"],
  ["0.3.323", "2.1.323"],
  ["0.3.324", "2.1.324"],
  ["0.3.325", "2.1.325"],
  ["0.3.326", "2.1.326"],
  ["0.3.327", "2.1.327"],
  ["0.3.328", "2.1.328"],
  ["0.3.329", "2.1.329"],
  ["0.3.330", "2.1.330"],
  ["0.3.331", "2.1.331"],
  ["0.3.332", "2.1.332"],
  ["0.3.333", "2.1.333"],
  ["0.3.334", "2.1.334"],
  ["0.3.335", "2.1.335"],
  ["0.3.336", "2.1.336"],
  ["0.3.337", "2.1.337"],
  ["0.3.339", "2.1.339"],
  ["0.3.340", "2.1.340"],
  ["0.3.341", "2.1.341"],
  ["0.3.345", "2.1.345"],
  ["0.3.346", "2.1.346"],
  ["0.3.347", "2.1.347"],
  ["0.3.348", "2.1.348"],
  ["0.3.349", "2.1.349"],
  ["0.3.350", "2.1.350"],
  ["0.3.351", "2.1.351"],
  ["0.3.352", "2.1.352"],
  ["0.3.353", "2.1.353"],
  ["0.3.354", "2.1.354"],
  ["0.3.355", "2.1.355"],
  ["0.3.356", "2.1.356"],
]);
const NODE_FLOOR = [22, 19, 0];

const MAXIMUM_RECORD_BYTES = 1024 * 1024;
const MAXIMUM_COMMAND_ID_BYTES = 128;
const MAXIMUM_TURN_ID_BYTES = 1024;
const MAXIMUM_TRACKED_TURN_IDS = 4096;
const MAXIMUM_PENDING_COMMANDS = 16;
const MAXIMUM_PENDING_CALLBACKS = 8;
const MAXIMUM_CAPABILITIES = 64;
const MAXIMUM_CAPABILITY_BYTES = 96;
const MAXIMUM_SUPPORTED_MODELS = 64;
const MAXIMUM_MODEL_BYTES = 128;
const MAXIMUM_IDENTITY_BYTES = 128;
const MAXIMUM_SELECTED_SKILL_CONTENT_BYTES = 64 * 1024;
const MAXIMUM_SELECTED_SKILL_REQUIRED_REFERENCES = 32;
const MAXIMUM_SELECTED_SKILL_LABEL_BYTES = 256;
// Keep callback text aligned with the runtime's existing
// MAX_CONSUMER_ROUTE_EXTENSION_TEXT_BYTES bound.
const MAXIMUM_CALLBACK_TEXT_BYTES = 128;
const MAXIMUM_PROMPT_BYTES = 256 * 1024;
const MAXIMUM_MCP_SERVERS = 16;
const MAXIMUM_MCP_ARGS = 32;
const MAXIMUM_MCP_ENV_KEYS = 32;
const MAXIMUM_MCP_TOOLS = 32;
const MAXIMUM_MCP_NAME_BYTES = 64;
const MAXIMUM_MCP_COMMAND_BYTES = 512;
const MAXIMUM_MCP_ARG_BYTES = 256;
const WATCHER_SERVER_NAME = "swallowtail-watchers";
const MINIMUM_JOIN_BOUND_MS = 100;
const MAXIMUM_JOIN_BOUND_MS = 60_000;
const SDK_CONTROL_BOUND_MS = 60_000;
const READINESS_REQUESTED = "requested-with-supported-list";
const READINESS_CONFIRMED = "confirmed";
const MODEL_QUALIFICATION_PHASE = "first-turn-model-qualification";
const MODEL_QUALIFICATION_SOURCE = "sdk.query";

// Every tool this route can admit, in the exact order the host sends them.
// Background shells, terminal, notebook, and network tools stay outside this
// route. Bash is admitted only through the explicit Contract 023/041-mediated
// path below.
//
// The admitted subset is passed as `tools`, which restricts availability. It
// is never passed as `allowedTools`, which auto-allows a tool without
// prompting and would bypass the host's per-use admission decision.
const ADMISSIBLE_TOOLS = ["Read", "Glob", "Grep", "Edit", "Write", "MultiEdit", "Bash"];
const TRUSTED_PROJECT_SKILL_TOOL = "Skill";
const DEFAULT_TOOLS = ["Read", "Glob", "Grep"];
// Never available on this route, whatever the host admits. Anything
// admissible but not admitted is added to this list at open.
const NEVER_AVAILABLE_TOOLS = [
  "BashOutput",
  "KillShell",
  "NotebookEdit",
  "WebFetch",
  "WebSearch",
  "Task",
];

// The only three modes this route represents. `bypassPermissions`, `auto`,
// and `dontAsk` auto-approve tool use, so they are refused by name rather
// than merely omitted, and the refusal happens before the SDK is loaded.
const PERMISSION_MODES = ["default", "plan", "acceptEdits"];
const REJECTED_PERMISSION_MODES = ["bypassPermissions", "auto", "dontAsk"];

const ENV_SDK_MODULE = "CLAUDE_AGENT_SDK_SIDECAR_SDK_MODULE";
const ENV_NATIVE_BINARY = "CLAUDE_AGENT_SDK_SIDECAR_NATIVE_BINARY";
const ENV_MANIFEST = "CLAUDE_AGENT_SDK_SIDECAR_MANIFEST";

// Keep the native child useful for its local runtime and locale without
// inheriting credentials, provider switches, Claude configuration, or other
// ambient application state. LC_* is the only prefix allowlist; every other
// accepted name is explicit, including the macOS process essentials.
const CHILD_ENV_EXACT_KEYS = new Set([
  "HOME",
  "PATH",
  "TMPDIR",
  "LANG",
  "USER",
  "SHELL",
  "TERM",
  "COLORTERM",
  "__CF_USER_TEXT_ENCODING",
  "XPC_FLAGS",
  "XPC_SERVICE_NAME",
  "MallocNanoZone",
  "COMMAND_MODE",
]);

// Names from the frozen 0.3.270 SDKResultSuccess/SDKResultError union. The
// sidecar records only presence booleans; values such as result text, usage,
// UUIDs, paths, and provider errors never cross the wire.
const SDK_RESULT_FIELD_NAMES = [
  "type",
  "subtype",
  "duration_ms",
  "duration_api_ms",
  "ttft_ms",
  "ttft_stream_ms",
  "time_to_request_ms",
  "user_message_uuid",
  "user_message_uuids",
  "request_sent_wall_ms",
  "time_to_request_from_spawn_ms",
  "warm_spare_claimed",
  "time_origin_ms",
  "is_error",
  "api_error_status",
  "error",
  "num_turns",
  "result",
  "stop_reason",
  "total_cost_usd",
  "usage",
  "modelUsage",
  "permission_denials",
  "queued_turn_count",
  "structured_output",
  "deferred_tool_use",
  "terminal_reason",
  "fast_mode_state",
  "fast_mode_disabled_reason",
  "origin",
  "uuid",
  "session_id",
  "errors",
];

function safeTokenCount(value) {
  return Number.isSafeInteger(value) && value >= 0 ? value : undefined;
}

// SDKResultSuccess and SDKResultError carry one main-loop usage snapshot for
// the completed turn. Keep only provider-neutral counters; modelUsage is a
// cumulative per-model query-pipeline snapshot and is not a turn delta.
function projectTurnUsage(value) {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  const inputTokens = safeTokenCount(value.input_tokens);
  const outputTokens = safeTokenCount(value.output_tokens);
  if (inputTokens === undefined || outputTokens === undefined) {
    return null;
  }
  const cacheReadInputTokens = Object.prototype.hasOwnProperty.call(value, "cache_read_input_tokens")
    ? safeTokenCount(value.cache_read_input_tokens)
    : null;
  const cacheCreationInputTokens = Object.prototype.hasOwnProperty.call(value, "cache_creation_input_tokens")
    ? safeTokenCount(value.cache_creation_input_tokens)
    : null;
  if (cacheReadInputTokens === undefined || cacheCreationInputTokens === undefined) {
    return null;
  }
  return {
    inputTokens,
    outputTokens,
    cacheReadInputTokens,
    cacheWriteInputTokens: cacheCreationInputTokens,
  };
}

function childEnvironment() {
  return Object.fromEntries(
    Object.entries(process.env).filter(
      ([key, value]) =>
        typeof value === "string" && (CHILD_ENV_EXACT_KEYS.has(key) || key.startsWith("LC_")),
    ),
  );
}

const COMMANDS = new Set([
  "open",
  "query",
  "interrupt",
  "set_permission_mode",
  "set_model",
  "list_sessions",
  "close",
]);
const COMMAND_FAILURE_CODES = new Set([
  "missing_environment",
  "invalid_command",
  "tools_invalid",
  "permission_mode_invalid",
  "permission_mode_rejected",
  "sdk_unavailable",
  "sdk_export_missing",
  "sdk_version_mismatch",
  "sdk_identity_unverifiable",
  "native_manifest_unavailable",
  "native_version_mismatch",
  "capabilities_overflow",
  "capabilities_invalid",
  "account_not_first_party",
  // Retired compatibility label: subscription evidence is observation-only,
  // so the sidecar no longer rejects when subscriptionType is absent.
  "account_not_subscription",
  "already_open",
  "node_runtime_unsupported",
  "construction_failed",
  "initialization_failed",
  "init_missing",
  "session_rejected_terminal",
  "cwd_mismatch",
  "model_mismatch",
  "model_missing",
  "supported_model_rejected",
  "account_unavailable",
  "resume_cwd_mismatch",
  "resume_account_mismatch",
  "resume_session_unknown",
  "resume_boundary_invalid",
  "resume_persistence_disabled",
  "listing_failed",
  "listing_invalid",
  "native_child_unavailable",
  "not_open",
  "turn_active",
  "turn_released",
  "prompt_too_large",
  "interrupt_failed",
  "permission_mode_unsupported",
  "permission_mode_failed",
  "permission_mode_unconfirmed",
  "model_change_unsupported",
  "model_change_failed",
  "model_change_unconfirmed",
  "effort_unconfirmed",
  "mcp_servers_invalid",
  "mcp_server_undeclared",
  "mcp_server_failed",
  "mcp_server_needs_auth",
  "mcp_status_invalid",
  "selected_skill_invalid",
  "selected_skill_digest_mismatch",
  "selected_skill_limit_exceeded",
  "selected_skill_reference_invalid",
  "selected_skill_payload_not_text",
  "unknown_command",
  "command_failed",
]);

// Keep the stdout wire exclusive: SDK or dependency console output must never
// corrupt framing. Diagnostics belong on stderr, which the host bounds.
console.log = (...args) => process.stderr.write(`${args.join(" ")}\n`);
console.info = console.log;
console.warn = console.log;
console.error = console.log;

class SidecarFailure extends Error {
  constructor(code, originalCode = null) {
    super(code);
    this.code = code;
    this.originalCode = originalCode;
  }
}

const state = {
  sdk: null,
  query: null,
  cwd: null,
  requestedModel: null,
  tools: DEFAULT_TOOLS,
  permissionMode: "default",
  capabilities: [],
  native: null,
  reader: null,
  closeTimeline: [],
  initialized: false,
  effectiveModel: null,
  supportedModels: [],
  supportedModelsAvailable: false,
  requestedEffort: null,
  effectiveEffort: null,
  activeTurnId: null,
  incrementalText: null,
  usedTurnIds: new Set(),
  interruptsInFlight: 0,
  // Latest validated `rate_limit_event` status observed while a turn owns it.
  // Reset at each turn boundary; idle notifications never set it, so one
  // turn's advisory state cannot contaminate the next result.
  activeTurnRateLimitStatus: null,
  pending: new Map(),
  usedIds: new Set(),
  callbacks: new Map(),
  nextCallbackId: 0,
  closed: false,
  sdkTransportCloseRan: false,
  persistSession: false,
  resuming: false,
  resumeSessionId: null,
  resumeSessionAt: null,
  providerSessionId: null,
  account: null,
  loadedSdkPackage: null,
  loadedSdkVersion: null,
  expectedSdkVersion: null,
  expectedNativeVersion: null,
  firstTurnRejection: null,
};

let writes = Promise.resolve();

function writeRecord(record) {
  const line = `${JSON.stringify(record)}\n`;
  writes = writes.then(
    () =>
      new Promise((resolve, reject) => {
        process.stdout.write(line, (error) => (error ? reject(error) : resolve()));
      }),
  );
  return writes;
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

async function respondFailure(id, command, code, originalCode = null) {
  const safeCode = COMMAND_FAILURE_CODES.has(code) ? code : "command_failed";
  const failure = {
    code: safeCode,
    message: `sidecar command failed: ${safeCode}`,
  };
  if (safeCode === "session_rejected_terminal" && COMMAND_FAILURE_CODES.has(originalCode)) {
    failure.originalCode = originalCode;
  }
  await respond(id, command, false, failure);
}

async function emitDiagnostic(level, code, evidence) {
  try {
    const record = {
      type: "diagnostic",
      level,
      code,
      message: `sidecar diagnostic: ${code}`,
    };
    if (evidence !== undefined) {
      record.evidence = evidence;
    }
    await writeRecord(record);
  } catch {
    // Debug evidence is best-effort. Restore the queue so a following public
    // response keeps its existing code and shape after a failed diagnostic.
    writes = Promise.resolve();
  }
}

async function emitEvent(event) {
  await writeRecord({ type: "event", ...event });
}

async function terminal(code) {
  try {
    await writeRecord({
      type: "terminal",
      failure: { code, message: `sidecar terminated: ${code}` },
    });
  } finally {
    process.exit(1);
  }
}

function checkNodeFloor() {
  const parts = process.versions.node.split(".").map((part) => Number.parseInt(part, 10));
  for (let index = 0; index < NODE_FLOOR.length; index += 1) {
    const actual = parts[index] || 0;
    if (actual !== NODE_FLOOR[index]) {
      return actual > NODE_FLOOR[index];
    }
  }
  return true;
}

function requireEnvironment(name) {
  const value = process.env[name];
  if (typeof value !== "string" || value.length === 0) {
    throw new SidecarFailure("missing_environment");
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

function requireString(params, field) {
  const value = params[field];
  if (typeof value !== "string" || value.length === 0) {
    throw new SidecarFailure("invalid_command");
  }
  return value;
}

/// Parses the host's admitted tool set. An unknown name, a repeat, an empty
/// set, or a non-array fails closed before the SDK exists.
function admittedTools(values) {
  if (values === undefined) {
    return DEFAULT_TOOLS;
  }
  if (!Array.isArray(values) || values.length === 0) {
    throw new SidecarFailure("tools_invalid");
  }
  const admitted = [];
  for (const value of values) {
    if (typeof value !== "string" || !ADMISSIBLE_TOOLS.includes(value) || admitted.includes(value)) {
      throw new SidecarFailure("tools_invalid");
    }
    admitted.push(value);
  }
  return admitted;
}

/// Parses the host's permission mode. An auto-approving upstream mode is
/// refused by name, so it can never reach the SDK.
function admittedPermissionMode(value) {
  if (value === undefined) {
    return "default";
  }
  if (typeof value !== "string") {
    throw new SidecarFailure("permission_mode_invalid");
  }
  if (REJECTED_PERMISSION_MODES.includes(value)) {
    throw new SidecarFailure("permission_mode_rejected");
  }
  if (!PERMISSION_MODES.includes(value)) {
    throw new SidecarFailure("permission_mode_invalid");
  }
  return value;
}

function admittedEffort(value) {
  if (value === undefined) {
    return undefined;
  }
  if (!["low", "medium", "high", "xhigh", "max"].includes(value)) {
    throw new SidecarFailure("invalid_command");
  }
  return value;
}

function isMcpIdentifier(value) {
  return (
    typeof value === "string" &&
    value.length > 0 &&
    value.length <= MAXIMUM_MCP_NAME_BYTES &&
    /^[A-Za-z0-9][A-Za-z0-9_-]*$/.test(value)
  );
}

function mcpToolName(server, tool) {
  return `mcp__${server}__${tool}`;
}

function mcpServerEnvironment(allowlistKeys) {
  const child = childEnvironment();
  const env = {};
  for (const key of allowlistKeys) {
    if (!(CHILD_ENV_EXACT_KEYS.has(key) || key.startsWith("LC_"))) {
      throw new SidecarFailure("mcp_servers_invalid");
    }
    if (typeof child[key] === "string") {
      env[key] = child[key];
    }
  }
  return env;
}

function admittedMcpServers(value) {
  if (value === undefined) {
    return [];
  }
  if (!Array.isArray(value) || value.length > MAXIMUM_MCP_SERVERS) {
    throw new SidecarFailure("mcp_servers_invalid");
  }
  const servers = [];
  const names = [];
  for (const entry of value) {
    if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
      throw new SidecarFailure("mcp_servers_invalid");
    }
    for (const key of Object.keys(entry)) {
      if (!["name", "command", "args", "envAllowlistKeys", "env", "tools", "optional"].includes(key)) {
        throw new SidecarFailure("mcp_servers_invalid");
      }
    }
    const name = entry.name;
    if (!isMcpIdentifier(name) || name === WATCHER_SERVER_NAME || names.includes(name)) {
      throw new SidecarFailure("mcp_servers_invalid");
    }
    if (typeof entry.command !== "string" || entry.command.length === 0 || entry.command.length > MAXIMUM_MCP_COMMAND_BYTES) {
      throw new SidecarFailure("mcp_servers_invalid");
    }
    const args = entry.args === undefined ? [] : entry.args;
    if (!Array.isArray(args) || args.length > MAXIMUM_MCP_ARGS || args.some((argument) => typeof argument !== "string" || argument.length === 0 || argument.length > MAXIMUM_MCP_ARG_BYTES)) {
      throw new SidecarFailure("mcp_servers_invalid");
    }
    const envAllowlistKeys = entry.envAllowlistKeys === undefined ? [] : entry.envAllowlistKeys;
    if (!Array.isArray(envAllowlistKeys) || envAllowlistKeys.length > MAXIMUM_MCP_ENV_KEYS || envAllowlistKeys.some((key) => typeof key !== "string" || envAllowlistKeys.indexOf(key) !== envAllowlistKeys.lastIndexOf(key))) {
      throw new SidecarFailure("mcp_servers_invalid");
    }
    const env = admittedMcpEnv(entry.env);
    const tools = entry.tools;
    if (!Array.isArray(tools) || tools.length === 0 || tools.length > MAXIMUM_MCP_TOOLS || tools.some((tool) => !isMcpIdentifier(tool) || tools.indexOf(tool) !== tools.lastIndexOf(tool))) {
      throw new SidecarFailure("mcp_servers_invalid");
    }
    const optional = entry.optional === undefined ? false : entry.optional;
    if (typeof optional !== "boolean") {
      throw new SidecarFailure("mcp_servers_invalid");
    }
    names.push(name);
    servers.push({
      name,
      command: entry.command,
      args,
      envAllowlistKeys,
      env,
      tools,
      optional,
      admitted: tools.map((tool) => mcpToolName(name, tool)),
    });
  }
  return servers;
}

function admittedToolsWithMcp(values, servers, trustedProject = false) {
  const mcpTools = new Set(servers.flatMap((server) => server.admitted));
  if (values === undefined) {
    if (mcpTools.size > 0) {
      throw new SidecarFailure("mcp_server_undeclared");
    }
    if (trustedProject) {
      throw new SidecarFailure("tools_invalid");
    }
    return DEFAULT_TOOLS;
  }
  // Empty remains invalid: registered-only still sends its selected carrier
  // spellings, and native profiles still require at least one SDK tool.
  if (!Array.isArray(values) || values.length === 0) {
    throw new SidecarFailure("tools_invalid");
  }
  const admitted = [];
  for (const value of values) {
    if (typeof value !== "string" || admitted.includes(value)) {
      throw new SidecarFailure("tools_invalid");
    }
    if (
      ADMISSIBLE_TOOLS.includes(value) ||
      (trustedProject && value === TRUSTED_PROJECT_SKILL_TOOL) ||
      mcpTools.has(value)
    ) {
      admitted.push(value);
      continue;
    }
    if (value.startsWith("mcp__")) {
      throw new SidecarFailure("mcp_server_undeclared");
    }
    throw new SidecarFailure("tools_invalid");
  }
  if (trustedProject && !admitted.includes(TRUSTED_PROJECT_SKILL_TOOL)) {
    throw new SidecarFailure("tools_invalid");
  }
  return admitted;
}

function admittedMcpEnv(value) {
  if (value === undefined) {
    return undefined;
  }
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new SidecarFailure("mcp_servers_invalid");
  }
  const env = {};
  const keys = Object.keys(value);
  if (keys.length > MAXIMUM_MCP_ENV_KEYS) {
    throw new SidecarFailure("mcp_servers_invalid");
  }
  for (const key of keys) {
    if (!(CHILD_ENV_EXACT_KEYS.has(key) || key.startsWith("LC_")) || key.startsWith("SWALLOWTAIL_")) {
      throw new SidecarFailure("mcp_servers_invalid");
    }
    if (typeof value[key] !== "string") {
      throw new SidecarFailure("mcp_servers_invalid");
    }
    env[key] = value[key];
  }
  return env;
}

function sdkMcpServers(servers) {
  const config = {};
  for (const server of servers) {
    config[server.name] = {
      type: "stdio",
      command: server.command,
      args: server.args,
      env: server.env === undefined ? mcpServerEnvironment(server.envAllowlistKeys) : server.env,
      alwaysLoad: !server.optional,
    };
  }
  return config;
}

// Exact 0.3.284 `McpServerStatus` rows (package/sdk.d.ts:1226) carry
// `name` and `status` plus declared optional `serverInfo`, `error`, `config`,
// `scope`, `source`, and `tools`. The shipped 0.3.284 `mcpServerStatus` is a
// passthrough of the native `mcp_status` rows, so any declared combination is
// lawful producer output. Card 146: the safe projection admits every declared
// key and discards the metadata; any row key the declaration does not permit
// stays fail-closed (`mcp_status_invalid`), so an unknown shape is never
// accepted. Research 367: `source` is a new declared optional key and is
// discarded, not projected.
const MCP_STATUS_DECLARED_KEYS = new Set([
  "name",
  "status",
  "serverInfo",
  "error",
  "config",
  "scope",
  "source",
  "tools",
]);

function projectMcpStatuses(reported, servers, sdkVersion) {
  if (!Array.isArray(reported) || reported.length !== servers.length) {
    throw new SidecarFailure("mcp_status_invalid");
  }
  // The frozen 0.3.323–0.3.337 originals add only transport: "stdio" to
  // the SDK-declared row keys for the selected MCP cases.
  const supportsNativeStdioTransport = Number(sdkVersion.split(".")[2]) >= 323;
  const projected = [];
  for (const server of servers) {
    const row = reported.find((entry) => entry && entry.name === server.name);
    if (!row || typeof row !== "object") {
      throw new SidecarFailure("mcp_status_invalid");
    }
    for (const key of Object.keys(row)) {
      if (
        !MCP_STATUS_DECLARED_KEYS.has(key) &&
        !(supportsNativeStdioTransport && key === "transport" && row.transport === "stdio")
      ) {
        throw new SidecarFailure("mcp_status_invalid");
      }
    }
    const status = row.status;
    let kind;
    let failureCode;
    if (status === "connected") {
      kind = "connected";
    } else if (status === "pending") {
      kind = "pending";
    } else if (status === "failed" || status === "disabled") {
      kind = "failed";
      failureCode = "mcp_server_failed";
    } else if (status === "needs-auth") {
      kind = "failed";
      failureCode = "mcp_server_needs_auth";
    } else {
      throw new SidecarFailure("mcp_status_invalid");
    }
    if (!server.optional && kind !== "connected") {
      throw new SidecarFailure(failureCode ?? "mcp_server_failed");
    }
    const evidence = { name: server.name, status: kind };
    if (failureCode) {
      evidence.failureCode = failureCode;
    }
    projected.push(evidence);
  }
  const reportedNames = reported.map((entry) => entry && entry.name);
  if (reportedNames.some((name) => !servers.some((server) => server.name === name))) {
    throw new SidecarFailure("mcp_server_undeclared");
  }
  return projected;
}

function isMaintainedPackageNativePair(sdkVersion, nativeVersion) {
  return MAINTAINED_NATIVE_BY_SDK.get(sdkVersion) === nativeVersion;
}

function expectedPackageNativePair(params) {
  const sdkVersion = requireString(params, "expectedSdkVersion");
  const nativeVersion = requireString(params, "expectedNativeVersion");
  if (!isMaintainedPackageNativePair(sdkVersion, nativeVersion)) {
    throw new SidecarFailure("sdk_version_mismatch");
  }
  return { sdkVersion, nativeVersion };
}

async function importSdk(expectedSdkVersion) {
  const modulePath = requireEnvironment(ENV_SDK_MODULE);
  const identity = await readSdkIdentity(modulePath);
  if (identity.name !== SDK_PACKAGE || identity.version !== expectedSdkVersion) {
    await emitDiagnostic(
      "error",
      "sdk_version_mismatch",
      sdkIdentityEvidence(identity, expectedSdkVersion),
    );
    throw new SidecarFailure("sdk_version_mismatch");
  }

  let sdk;
  try {
    // The default entry point only. `/bridge` and `/browser` declare raw
    // credential parameters and are never reachable from this process.
    sdk = await import(pathToFileURL(modulePath).href);
  } catch (error) {
    if (error instanceof SidecarFailure) {
      throw error;
    }
    throw new SidecarFailure("sdk_unavailable");
  }
  if (typeof sdk.query !== "function") {
    throw new SidecarFailure("sdk_export_missing");
  }
  return { module: sdk, identity };
}

async function readNativeVersion(expectedNativeVersion) {
  let manifest;
  try {
    manifest = JSON.parse(await readFile(requireEnvironment(ENV_MANIFEST), "utf8"));
  } catch (error) {
    if (error instanceof SidecarFailure) {
      throw error;
    }
    throw new SidecarFailure("native_manifest_unavailable");
  }
  const version = manifest?.version;
  if (typeof version !== "string" || version !== expectedNativeVersion) {
    throw new SidecarFailure("native_version_mismatch");
  }
  return version;
}

/// One shared bound for every await inside close. The timer is unreferenced,
/// so a resolved close never keeps the event loop alive.
function boundedWait(boundMs) {
  let timer;
  const expiry = new Promise((resolve) => {
    timer = setTimeout(resolve, boundMs);
    if (typeof timer.unref === "function") {
      timer.unref();
    }
  });
  return { expiry, cancel: () => clearTimeout(timer) };
}

/// Bounds one SDK control exchange. The SDK's control methods can wait on the
/// native process, so open never inherits an unbounded await from the wrapper.
async function boundedControl(operation, failureCode) {
  let timer;
  const timeout = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new SidecarFailure(failureCode)), SDK_CONTROL_BOUND_MS);
  });
  try {
    return await Promise.race([Promise.resolve().then(operation), timeout]);
  } catch (error) {
    if (error instanceof SidecarFailure) {
      throw error;
    }
    throw new SidecarFailure(failureCode);
  } finally {
    clearTimeout(timer);
  }
}

/// Retains the native child independently of SDK cleanup. The SDK's own
/// bounded wait discards its outcome, so only this handle may be joined.
class NativeChild {
  constructor(child) {
    this.child = child;
    this.exited = false;
    this.exitEvent = null;
    this.exitCode = null;
    this.exitSignal = null;
    this.exitObserved = new Promise((resolve) => {
      child.once("error", () => {
        if (this.exitEvent === null) {
          this.exitEvent = "error";
        }
      });
      child.once("exit", (code, signal) => {
        this.exited = true;
        this.exitEvent = "exit";
        this.exitCode = code;
        this.exitSignal = signal;
        resolve();
      });
    });
  }

  evidence() {
    return {
      event: this.exitEvent,
      code: this.exitCode,
      signal: this.exitSignal,
    };
  }

  /// Joins the retained handle to `boundMs`. Returns true only on an
  /// observed exit; an elapsed bound is never evidence of exit.
  async join(boundMs) {
    if (this.exited) {
      return true;
    }
    let timer;
    const expiry = new Promise((resolve) => {
      timer = setTimeout(() => resolve(false), boundMs);
    });
    try {
      return await Promise.race([this.exitObserved.then(() => true), expiry]);
    } finally {
      clearTimeout(timer);
    }
  }
}

function spawnNative({ command, args, cwd, env, signal }) {
  // The host launched this sidecar inside its own descendant-tree authority,
  // so the native child and everything it spawns stay enrolled in that tree.
  // No detachment, no new session, no new process group.
  const child = spawn(command, args, {
    cwd,
    env,
    signal,
    detached: false,
    stdio: ["pipe", "pipe", "pipe"],
  });
  state.native = new NativeChild(child);
  return child;
}

function boundedCapabilities(values) {
  if (values === undefined) {
    return [];
  }
  if (!Array.isArray(values) || values.length > MAXIMUM_CAPABILITIES) {
    throw new SidecarFailure("capabilities_overflow");
  }
  const capabilities = [];
  for (const value of values) {
    if (
      typeof value !== "string" ||
      value.length === 0 ||
      value.length > MAXIMUM_CAPABILITY_BYTES ||
      [...value].some((character) => character.charCodeAt(0) < 0x20)
    ) {
      throw new SidecarFailure("capabilities_invalid");
    }
    capabilities.push(value);
  }
  return capabilities;
}

/// Projects readiness provenance labels only. No email, organization, token,
/// or raw account value ever crosses this wire. Subscription fields are
/// observations, not gates.
function accountProjection(account, resuming = false) {
  const apiProvider = account?.apiProvider;
  if (apiProvider !== "firstParty") {
    throw new SidecarFailure(resuming ? "resume_account_mismatch" : "account_not_first_party");
  }
  return {
    apiProvider,
    subscriptionTypePresent:
      typeof account?.subscriptionType === "string" && account.subscriptionType.length > 0,
    tokenSourcePresent:
      typeof account?.tokenSource === "string" && account.tokenSource.length > 0,
    apiKeySourcePresent:
      typeof account?.apiKeySource === "string" && account.apiKeySource.length > 0,
  };
}

function supportedModelValues(values) {
  if (!Array.isArray(values) || values.length > MAXIMUM_SUPPORTED_MODELS) {
    throw new SidecarFailure("initialization_failed");
  }
  const models = [];
  for (const entry of values) {
    if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
      throw new SidecarFailure("initialization_failed");
    }
    const candidates = [entry?.value, entry?.resolvedModel];
    for (const candidate of candidates) {
      if (typeof candidate !== "string" || candidate.length === 0) {
        continue;
      }
      if (
        Buffer.byteLength(candidate, "utf8") > MAXIMUM_MODEL_BYTES ||
        [...candidate].some(isControlCharacter)
      ) {
        throw new SidecarFailure("initialization_failed");
      }
      if (!models.includes(candidate)) {
        models.push(candidate);
      }
    }
  }
  return models;
}

function isControlCharacter(character) {
  const codePoint = character.codePointAt(0);
  return codePoint <= 0x1f || (codePoint >= 0x7f && codePoint <= 0x9f);
}

function boundedIdentity(value) {
  if (
    typeof value !== "string" ||
    value.length === 0 ||
    Buffer.byteLength(value, "utf8") > MAXIMUM_IDENTITY_BYTES ||
    [...value].some(isControlCharacter)
  ) {
    return null;
  }
  return value;
}

function selectedSkillLabel(value) {
  if (
    typeof value !== "string" ||
    value.length === 0 ||
    Buffer.byteLength(value, "utf8") > MAXIMUM_SELECTED_SKILL_LABEL_BYTES ||
    [...value].some(isControlCharacter)
  ) {
    throw new SidecarFailure("selected_skill_invalid");
  }
  return value;
}

function selectedSkillPayload(value) {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new SidecarFailure("selected_skill_payload_not_text");
  }
  const keys = Object.keys(value).sort();
  if (keys.length !== 2 || keys[0] !== "content" || keys[1] !== "mediaType") {
    throw new SidecarFailure("selected_skill_invalid");
  }
  if (
    typeof value.mediaType !== "string" ||
    value.mediaType.length === 0 ||
    Buffer.byteLength(value.mediaType, "utf8") > MAXIMUM_SELECTED_SKILL_LABEL_BYTES ||
    [...value.mediaType].some(isControlCharacter)
  ) {
    throw new SidecarFailure("selected_skill_invalid");
  }
  if (typeof value.content !== "string") {
    throw new SidecarFailure("selected_skill_payload_not_text");
  }
  const bytes = Buffer.byteLength(value.content, "utf8");
  if (bytes > MAXIMUM_SELECTED_SKILL_CONTENT_BYTES) {
    throw new SidecarFailure("selected_skill_limit_exceeded");
  }
  return { mediaType: value.mediaType, content: value.content, bytes };
}

function selectedSkillDigest(value) {
  if (
    typeof value !== "string" ||
    value.length !== 71 ||
    !/^sha256:[0-9a-f]{64}$/.test(value)
  ) {
    throw new SidecarFailure("selected_skill_invalid");
  }
  return value;
}

function selectedSkillBundle(value) {
  if (value === undefined) {
    return undefined;
  }
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new SidecarFailure("selected_skill_invalid");
  }
  const keys = Object.keys(value).sort();
  if (
    keys.length !== 6 ||
    JSON.stringify(keys) !==
      JSON.stringify(["body", "digest", "identity", "provenance", "requiredReferences", "revision"])
  ) {
    throw new SidecarFailure("selected_skill_invalid");
  }
  const identity = selectedSkillLabel(value.identity);
  const revision = selectedSkillLabel(value.revision);
  if (!["host-approved-global", "project-bound", "harness-distribution"].includes(value.provenance)) {
    throw new SidecarFailure("selected_skill_invalid");
  }
  const digest = selectedSkillDigest(value.digest);
  const body = selectedSkillPayload(value.body);
  if (
    digest !== `sha256:${createHash("sha256").update(body.content, "utf8").digest("hex")}`
  ) {
    throw new SidecarFailure("selected_skill_digest_mismatch");
  }
  if (!Array.isArray(value.requiredReferences) || value.requiredReferences.length > MAXIMUM_SELECTED_SKILL_REQUIRED_REFERENCES) {
    throw new SidecarFailure("selected_skill_limit_exceeded");
  }
  const seen = new Set();
  const references = [];
  let bytes = body.bytes;
  for (const reference of value.requiredReferences) {
    if (!reference || typeof reference !== "object" || Array.isArray(reference)) {
      throw new SidecarFailure("selected_skill_reference_invalid");
    }
    const referenceKeys = Object.keys(reference).sort();
    if (
      referenceKeys.length !== 3 ||
      JSON.stringify(referenceKeys) !== JSON.stringify(["content", "digest", "id"])
    ) {
      throw new SidecarFailure("selected_skill_reference_invalid");
    }
    const id = selectedSkillLabel(reference.id);
    if (seen.has(id)) {
      throw new SidecarFailure("selected_skill_reference_invalid");
    }
    seen.add(id);
    const referenceDigest = selectedSkillDigest(reference.digest);
    const content = selectedSkillPayload(reference.content);
    if (
      referenceDigest !==
      `sha256:${createHash("sha256").update(content.content, "utf8").digest("hex")}`
    ) {
      throw new SidecarFailure("selected_skill_digest_mismatch");
    }
    bytes += content.bytes;
    if (bytes > MAXIMUM_SELECTED_SKILL_CONTENT_BYTES) {
      throw new SidecarFailure("selected_skill_limit_exceeded");
    }
    references.push({ id, digest: referenceDigest, content: { mediaType: content.mediaType, content: content.content } });
  }
  return {
    identity,
    provenance: value.provenance,
    revision,
    digest,
    body: { mediaType: body.mediaType, content: body.content },
    requiredReferences: references,
  };
}

function selectedSkillSystemPrompt(bundle) {
  return [
    "<swallowtail-selected-skill-bundle>",
    JSON.stringify(bundle),
    "</swallowtail-selected-skill-bundle>",
  ].join("\n");
}

async function readSdkIdentity(modulePath) {
  let resolvedModulePath;
  try {
    resolvedModulePath = realpathSync.native(modulePath);
  } catch {
    throw new SidecarFailure("sdk_identity_unverifiable");
  }

  const moduleDirectory = path.dirname(resolvedModulePath);
  const packageBoundary = sdkPackageBoundary(moduleDirectory);
  if (packageBoundary === null) {
    throw new SidecarFailure("sdk_identity_unverifiable");
  }

  let directory = moduleDirectory;
  while (true) {
    let manifestText;
    try {
      manifestText = await readFile(path.join(directory, "package.json"), "utf8");
    } catch (error) {
      if (error?.code !== "ENOENT") {
        throw new SidecarFailure("sdk_identity_unverifiable");
      }
      if (directory === packageBoundary) {
        throw new SidecarFailure("sdk_identity_unverifiable");
      }
      directory = path.dirname(directory);
      continue;
    }

    let manifest;
    try {
      manifest = JSON.parse(manifestText);
    } catch {
      throw new SidecarFailure("sdk_identity_unverifiable");
    }
    const name = boundedIdentity(manifest?.name);
    const version = boundedIdentity(manifest?.version);
    if (name === null || version === null) {
      throw new SidecarFailure("sdk_identity_unverifiable");
    }
    return { name, version };
  }
}

function sdkPackageBoundary(moduleDirectory) {
  let nodeModulesDirectory = moduleDirectory;
  while (true) {
    if (path.basename(nodeModulesDirectory) === "node_modules") {
      break;
    }
    const parent = path.dirname(nodeModulesDirectory);
    if (parent === nodeModulesDirectory) {
      return moduleDirectory;
    }
    nodeModulesDirectory = parent;
  }

  const relative = path.relative(nodeModulesDirectory, moduleDirectory);
  const segments = relative.split(path.sep).filter((segment) => segment.length > 0);
  if (segments.length === 0) {
    return null;
  }
  if (segments[0].startsWith("@")) {
    return segments.length >= 2
      ? path.join(nodeModulesDirectory, segments[0], segments[1])
      : null;
  }
  return path.join(nodeModulesDirectory, segments[0]);
}

function sdkIdentityEvidence(identity, expectedSdkVersion) {
  return {
    declaredSdkPackage: SDK_PACKAGE,
    declaredSdkVersion: expectedSdkVersion,
    loadedSdkPackage: identity.name,
    loadedSdkVersion: identity.version,
  };
}

function boundedModelEvidence(value) {
  if (
    typeof value !== "string" ||
    value.length === 0 ||
    Buffer.byteLength(value, "utf8") > MAXIMUM_MODEL_BYTES ||
    [...value].some(isControlCharacter)
  ) {
    return null;
  }
  return value;
}

function modelCatalogueDigest(models) {
  const canonical = [...new Set(models)].sort().join("\n");
  return `sha256:${createHash("sha256").update(canonical, "utf8").digest("hex").slice(0, 32)}`;
}

function modelQualificationEvidence(effectiveModel) {
  const requestedModel = boundedModelEvidence(state.requestedModel);
  const boundedEffectiveModel = boundedModelEvidence(effectiveModel);
  const loadedSdkVersion = boundedIdentity(state.loadedSdkVersion);
  if (
    requestedModel === null ||
    boundedEffectiveModel === null ||
    loadedSdkVersion === null ||
    state.supportedModels.length > MAXIMUM_SUPPORTED_MODELS
  ) {
    return undefined;
  }
  return {
    requestedModel,
    effectiveModel: boundedEffectiveModel,
    catalogueSize: state.supportedModels.length,
    catalogueDigest: modelCatalogueDigest(state.supportedModels),
    requestedMembership: state.supportedModels.includes(state.requestedModel),
    effectiveMembership: state.supportedModels.includes(effectiveModel),
    querySource: MODEL_QUALIFICATION_SOURCE,
    phase: MODEL_QUALIFICATION_PHASE,
    declaredSdkVersion: state.expectedSdkVersion,
    loadedSdkVersion,
    nativeVersion: state.expectedNativeVersion,
  };
}

function boundedCallbackText(value) {
  const text = typeof value === "string" ? value : "";
  const bytes = Buffer.from(text, "utf8");
  if (bytes.length <= MAXIMUM_CALLBACK_TEXT_BYTES) {
    return { text, byteLength: bytes.length, truncated: false };
  }
  let safeLength = MAXIMUM_CALLBACK_TEXT_BYTES;
  while (safeLength > 0 && (bytes[safeLength] & 0xc0) === 0x80) {
    safeLength -= 1;
  }
  return {
    text: bytes.subarray(0, safeLength).toString("utf8"),
    byteLength: bytes.length,
    truncated: true,
  };
}

function callbackRecord(toolName, callbackId, input) {
  const record = {
    type: "callback",
    id: callbackId,
    callback: "can_use_tool",
    toolName: String(toolName ?? ""),
  };
  if (record.toolName === "Bash") {
    const command = boundedCallbackText(input?.command);
    const description = boundedCallbackText(input?.description);
    record.command = command.text;
    record.commandByteLength = command.byteLength;
    record.description = description.text;
    record.truncated = command.truncated || description.truncated;
  }
  return record;
}

/// Bridges one SDK `canUseTool` request onto the private wire and blocks on
/// the correlated host decision.
///
/// Three rules hold together. The host's admitted set is enforced here
/// first, so an unadmitted tool is denied without ever reaching the consumer.
/// Bash exposes only a bounded command view; every tool's full input remains
/// private and is returned unchanged on allow, because `updatedInput` replaces
/// the input the provider would otherwise use. Admission is never inferred
/// locally: an allowed tool always waits for the host's decision.
function canUseTool(toolName, input) {
  const name = String(toolName ?? "");
  if (!state.tools.includes(name)) {
    return Promise.resolve({ behavior: "deny", message: "tool is outside the admitted set" });
  }
  if (state.callbacks.size >= MAXIMUM_PENDING_CALLBACKS) {
    return Promise.resolve({ behavior: "deny", message: "callback capacity exceeded" });
  }
  state.nextCallbackId += 1;
  const callbackId = `cb-${state.nextCallbackId}`;
  return new Promise((resolve) => {
    state.callbacks.set(callbackId, { resolve, input });
    void writeRecord(callbackRecord(name, callbackId, input));
  });
}

function resolveCallback(record) {
  const pending = state.callbacks.get(record.id);
  if (!pending) {
    return terminal("callback_unknown");
  }
  if (record.decision !== "allow" && record.decision !== "deny") {
    return terminal("callback_invalid");
  }
  state.callbacks.delete(record.id);
  // An allow returns the provider's own input unchanged. Returning an empty
  // object here would silently destroy the path or pattern the tool needs.
  pending.resolve(
    record.decision === "allow"
      ? { behavior: "allow", updatedInput: pending.input }
      : { behavior: "deny", message: "host denied tool use" },
  );
  return Promise.resolve();
}

function projectMessage(message) {
  switch (message.type) {
    case "assistant": {
      const parts = Array.isArray(message.message?.content) ? message.message.content : [];
      const events = [];
      for (const part of parts) {
        if (part?.type === "text") {
          events.push({ event: "output_delta", delta: String(part.text ?? "") });
        } else if (part?.type === "tool_use") {
          events.push({
            event: "tool_started",
            toolCallId: String(part.id ?? ""),
            toolName: String(part.name ?? ""),
          });
        } else if (part?.type !== "thinking") {
          return "unknown";
        }
      }
      return events;
    }
    case "user": {
      const parts = Array.isArray(message.message?.content) ? message.message.content : [];
      const events = [];
      for (const part of parts) {
        if (part?.type === "tool_result") {
          events.push({
            event: "tool_ended",
            toolCallId: String(part.tool_use_id ?? ""),
            isError: part.is_error === true,
          });
        }
      }
      return events;
    }
    case "result": {
      const usage = projectTurnUsage(message.usage);
      if (usage === null) {
        return "unknown";
      }
      const resultFieldPresence = Object.fromEntries(
        SDK_RESULT_FIELD_NAMES.map((key) => [
          key,
          Object.prototype.hasOwnProperty.call(message, key),
        ]),
      );
      const subtype =
        typeof message.subtype === "string" && /^[A-Za-z0-9_.-]{1,96}$/.test(message.subtype)
          ? message.subtype
          : null;
      // Structured provider-failure facts. Only the safe numeric status, the
      // bounded terminal reason, and the already-validated active-turn rate
      // state cross the wire; provider prose and every other payload stay
      // behind. A present but malformed value fails closed like any unmapped
      // message. Absent (or explicitly null) stays null and classifies
      // generic downstream.
      let apiErrorStatus = null;
      if (Object.prototype.hasOwnProperty.call(message, "api_error_status")) {
        const status = message.api_error_status;
        if (status !== null) {
          if (!Number.isSafeInteger(status) || status < 100 || status > 599) {
            return "unknown";
          }
          apiErrorStatus = status;
        }
      }
      let terminalReason = null;
      if (Object.prototype.hasOwnProperty.call(message, "terminal_reason")) {
        const reason = message.terminal_reason;
        if (reason !== null) {
          if (typeof reason !== "string" || !/^[A-Za-z0-9_.-]{1,96}$/.test(reason)) {
            return "unknown";
          }
          terminalReason = reason;
        }
      }
      const errorField = Object.prototype.hasOwnProperty.call(message, "errors")
        ? "errors"
        : Object.prototype.hasOwnProperty.call(message, "error")
          ? "error"
          : message.is_error === true && Object.prototype.hasOwnProperty.call(message, "result")
            ? "result"
            : null;
      const errorTextPresent = errorField !== null;
      const errorText = errorTextPresent ? message[errorField] : undefined;
      let errorTextType = "absent";
      if (errorTextPresent) {
        if (errorText === null) {
          errorTextType = "null";
        } else if (Array.isArray(errorText)) {
          errorTextType = "array";
        } else {
          errorTextType = typeof errorText;
        }
      }
      const numTurns =
        Number.isSafeInteger(message.num_turns) && message.num_turns >= 0
          ? message.num_turns
          : null;
      const durationMs =
        Number.isSafeInteger(message.duration_ms) && message.duration_ms >= 0
          ? message.duration_ms
          : null;
      return [
        {
          event: "turn_ended",
          subtype,
          isError: message.is_error === true,
          numTurns,
          durationMs,
          errorTextPresent,
          errorTextType,
          resultFieldPresence,
          usage,
          apiErrorStatus,
          terminalReason,
          rateLimitStatus: state.activeTurnRateLimitStatus,
          // Keep the existing route field while making the SDK result fields
          // explicit and separately inspectable. Never forward error text.
          stopReason: subtype ?? "",
        },
      ];
    }
    case "rate_limit_event": {
      // SDK 0.3.270: a rate-limit information update, not a turn result.
      // Even rejected may describe changing quota/overage state; the SDK's
      // result (or thrown query error) still owns success/failure. Forward no
      // quota, account, timing, or session payload.
      const info = message.rate_limit_info;
      if (
        !info || typeof info !== "object" || Array.isArray(info) ||
        !["allowed", "allowed_warning", "rejected"].includes(info.status) ||
        typeof message.uuid !== "string" || message.uuid.length === 0 ||
        typeof message.session_id !== "string" || message.session_id.length === 0
      ) {
        return "unknown";
      }
      // The iterator is session-long. Validate idle notifications too, but
      // never send a turn-scoped event when no turn owns it, and never let
      // idle state contaminate the next turn's result.
      if (state.activeTurnId === null) {
        return [];
      }
      state.activeTurnRateLimitStatus = info.status;
      return [{ event: "progress" }];
    }
    case "stream_event":
    case "system":
      return [{ event: "progress" }];
    default:
      return "unknown";
  }
}

// This projector consumes the selected SDK's serial stream. Completed
// assistant records can be block-sized, including while a message is open.
// No native event shape escapes this projector.
const INCREMENTAL_TEXT_V1 = "claude-agent.sdk.incremental-text-v1";
const TRUSTED_PROJECT_V1 = "claude-agent.sdk.trusted-project-v1";
const MAX_INCREMENTAL_TURN_RECORDS = 4096;
const MAX_INCREMENTAL_SESSION_IDENTITIES = 65536;
const MAX_INCREMENTAL_MESSAGES = 128;
const MAX_INCREMENTAL_BLOCKS = 64;
const MAX_INCREMENTAL_TEXT_BYTES = 64 * 1024;

function incrementalId(value) {
  return typeof value === "string" && /^[A-Za-z0-9_-]{1,128}$/.test(value);
}

function incrementalText(value) {
  return typeof value === "string" && value.isWellFormed();
}

function incrementalDrift() {
  throw new SidecarFailure("unknown_message");
}

class IncrementalAssistantText {
  #sessionId = null;
  #seenEnvelopes = new Set();
  #retiredMessages = new Set();
  #turn = null;

  bindSession(id) {
    if (!incrementalId(id)) {
      throw new SidecarFailure("init_missing");
    }
    this.#sessionId = id;
  }

  begin() {
    this.#turn = {
      messages: new Map(),
      stream: null,
      records: 0,
      textBytes: 0,
      truncated: false,
      pendingText: "",
      lastTextBlock: null,
      cancelled: false,
      tools: new Map(),
    };
  }

  cancel() {
    if (this.#turn) {
      this.#turn.cancelled = true;
      this.#turn.stream = null;
    }
  }

  allowsOutput() {
    return this.#turn && !this.#turn.cancelled;
  }

  end() {
    if (!this.#turn) return;
    for (const id of this.#turn.messages.keys()) this.#retiredMessages.add(id);
    this.#turn = null;
  }

  project(message) {
    const turn = this.#turn;
    if (!turn || message.isReplay === true || message.parent_tool_use_id != null ||
        message.session_id !== this.#sessionId) return [];
    // SDK user records may omit the envelope ID. Tool results still
    // settle against the active turn's observed tool identifier.
    if (++turn.records > MAX_INCREMENTAL_TURN_RECORDS) incrementalDrift();
    if (message.type !== "user" || message.uuid !== undefined) {
      if (!incrementalId(message.uuid)) incrementalDrift();
      if (this.#seenEnvelopes.has(message.uuid)) return [];
      if (this.#seenEnvelopes.size >= MAX_INCREMENTAL_SESSION_IDENTITIES) incrementalDrift();
      this.#seenEnvelopes.add(message.uuid);
    }
    switch (message.type) {
      case "stream_event":
        return turn.cancelled ? [] : this.#partial(message.event);
      case "assistant":
        return this.#snapshot(message.message);
      case "user":
        return this.#toolResults(message);
      case "result": {
        const projected = projectMessage(message);
        if (projected === "unknown" || projected[0].isError || turn.cancelled) return projected;
        for (const { blocks } of turn.messages.values()) {
          for (const block of blocks.values()) {
            if (block.visible && !block.snapshot) incrementalDrift();
          }
        }
        if (turn.pendingText) incrementalDrift();
        return projected;
      }
      default:
        return "unknown";
    }
  }

  #message(id) {
    const messages = this.#turn.messages;
    if (!messages.has(id)) {
      if (messages.size >= MAX_INCREMENTAL_MESSAGES) incrementalDrift();
      messages.set(id, { blocks: new Map() });
    }
    return messages.get(id);
  }

  #partial(event) {
    const turn = this.#turn;
    if (!event || typeof event.type !== "string") incrementalDrift();
    if (event.type === "message_start") {
      const id = event.message?.id;
      if (!incrementalId(id)) incrementalDrift();
      if (turn.stream !== null && turn.stream !== id) incrementalDrift();
      if (turn.messages.has(id) || this.#retiredMessages.has(id)) return [];
      this.#message(id);
      turn.stream = id;
      return [];
    }

    if (!["message_stop", "message_delta", "content_block_start",
      "content_block_delta", "content_block_stop"].includes(event.type)) incrementalDrift();
    // No implicit reattachment of blocks arriving outside a message.
    if (turn.stream === null) return [];
    const message = turn.messages.get(turn.stream);
    if (event.type === "message_stop") {
      turn.stream = null;
      return [];
    }
    if (event.type === "message_delta") return [];

    const index = event.index;
    if (!Number.isInteger(index) || index < 0 || index >= MAX_INCREMENTAL_BLOCKS) {
      incrementalDrift();
    }
    const block = message.blocks.get(index);
    if (event.type === "content_block_start") {
      if (block) return [];
      const part = event.content_block;
      const started = this.#newBlock(part);
      message.blocks.set(index, started);
      return started.kind === "text" ? this.#append(started, part.text) : [];
    }
    if (!block) incrementalDrift();
    if (block.stopped || block.snapshot) return [];
    if (event.type === "content_block_stop") {
      block.stopped = true;
      return [];
    }
    const expected = {
      text: "text_delta",
      thinking: "thinking_delta",
      tool_use: "input_json_delta",
      redacted_thinking: null,
    }[block.kind];
    const delta = event.delta;
    if (block.kind === "thinking" && delta?.type === "signature_delta") return [];
    if (delta?.type !== expected || expected === null) incrementalDrift();
    return block.kind === "text" ? this.#append(block, delta.text) : [];
  }

  #newBlock(part) {
    const kind = part?.type;
    if (kind === "text" && !incrementalText(part.text)) incrementalDrift();
    if (kind === "tool_use" && (!incrementalId(part.id) || !boundedIdentity(part.name))) {
      incrementalDrift();
    }
    if (!["text", "thinking", "redacted_thinking", "tool_use"].includes(kind)) incrementalDrift();
    return {
      kind,
      toolId: kind === "tool_use" ? part.id : null,
      toolName: kind === "tool_use" ? part.name : null,
      visible: "",
      stopped: false,
      snapshot: null,
    };
  }

  #snapshot(snapshot) {
    const id = snapshot?.id;
    if (!incrementalId(id)) incrementalDrift();
    if (this.#retiredMessages.has(id)) return [];
    const stream = this.#turn.stream;
    if (stream !== null && stream !== id) incrementalDrift();
    const parts = snapshot.content;
    if (!Array.isArray(parts) || parts.length > MAX_INCREMENTAL_BLOCKS) incrementalDrift();
    const message = this.#message(id);
    // A multi-block snapshot exposes its full index space. One-block
    // snapshots from the CLI settle streamed blocks in index order.
    const firstPending = [...message.blocks.entries()]
      .sort(([left], [right]) => left - right)
      .find(([, block]) => !block.snapshot);
    const start = parts.length === 1 && firstPending ? firstPending[0] : 0;
    return parts.flatMap((part, offset) => this.#settle(message, start + offset, part));
  }

  #settle(message, index, part) {
    const incoming = this.#newBlock(part);
    const block = message.blocks.get(index) ?? incoming;
    if (block.kind !== incoming.kind || block.toolId !== incoming.toolId ||
        block.toolName !== incoming.toolName) incrementalDrift();
    message.blocks.set(index, block);
    if (block.kind === "text") {
      if (this.#turn.cancelled) return [];
      // Remember only the digest of the complete block, never an
      // undisplayed suffix. Empty partial streams use the same fallback.
      const digest = createHash("sha256").update(part.text).digest("hex");
      if (block.snapshot !== null) {
        if (block.snapshot !== digest) incrementalDrift();
        return [];
      }
      if (!part.text.startsWith(block.visible)) incrementalDrift();
      const suffix = part.text.slice(block.visible.length);
      const turn = this.#turn;
      if (block.visible && turn.lastTextBlock !== block && suffix && !turn.truncated) {
        incrementalDrift();
      }
      const events = this.#append(block, suffix);
      block.snapshot = digest;
      return turn.lastTextBlock === block ? events.concat(this.#flushText()) : events;
    }
    if (block.snapshot) return [];
    block.snapshot = true;
    if (block.kind !== "tool_use") return [];
    if (this.#turn.tools.has(part.id)) incrementalDrift();
    this.#turn.tools.set(part.id, null);
    return [{ event: "tool_started", toolCallId: part.id, toolName: part.name }];
  }

  #toolResults(message) {
    const events = projectMessage(message);
    return events.filter((event) => {
      if (!this.#turn.tools.has(event.toolCallId)) incrementalDrift();
      const completed = this.#turn.tools.get(event.toolCallId);
      if (completed !== null) {
        if (completed !== event.isError) incrementalDrift();
        return false;
      }
      this.#turn.tools.set(event.toolCallId, event.isError);
      return true;
    });
  }

  #append(block, text) {
    if (!incrementalText(text)) incrementalDrift();
    const turn = this.#turn;
    if (turn.truncated || !text) return [];
    turn.lastTextBlock = block;
    let prefix = "";
    for (const character of text) {
      const size = Buffer.byteLength(character);
      if (turn.textBytes + size > MAX_INCREMENTAL_TEXT_BYTES) {
        turn.truncated = true;
        break;
      }
      turn.textBytes += size;
      prefix += character;
    }
    block.visible += prefix;
    const available = turn.pendingText + prefix;
    // OperationContent requires nonblank text. Keep the final non-whitespace
    // scalar until the next fragment or snapshot so a whitespace-only delta
    // can still be delivered exactly with adjacent text.
    const tail = /[^\p{White_Space}]\p{White_Space}*$/u.exec(available);
    const ready = tail ? available.slice(0, tail.index) : "";
    if (!/[^\p{White_Space}]/u.test(ready)) {
      turn.pendingText = available;
      return [];
    }
    turn.pendingText = tail[0];
    return [{ event: "output_delta", delta: ready }];
  }

  #flushText() {
    const text = this.#turn.pendingText;
    if (!/[^\p{White_Space}]/u.test(text)) return [];
    this.#turn.pendingText = "";
    return [{ event: "output_delta", delta: text }];
  }

}

async function drainQuery() {
  try {
    for await (const message of state.query) {
      const projected = state.incrementalText &&
        ["assistant", "user", "result", "stream_event"].includes(message?.type)
        ? state.incrementalText.project(message)
        : projectMessage(message);
      if (projected === "unknown") {
        await terminal("unknown_message");
        return;
      }
      for (const event of projected) {
        if (event.event === "output_delta" && state.incrementalText && !state.incrementalText.allowsOutput()) {
          continue;
        }
        if (event.event === "turn_ended") {
          state.incrementalText?.end();
          state.activeTurnId = null;
        }
        await emitEvent(event);
      }
    }
  } catch (error) {
    state.incrementalText?.end();
    state.activeTurnId = null;
    if (error instanceof SidecarFailure && error.code === "unknown_message") {
      await terminal(error.code);
      return;
    }
    await emitEvent({ event: "turn_failed" });
  }
}

async function handleOpen(params) {
  if (state.query) {
    throw new SidecarFailure("already_open");
  }
  requireExactParams(params, [
    "cwd",
    "model",
    "expectedSdkVersion",
    "expectedNativeVersion",
    "tools",
    "permissionMode",
    "effort",
    "persistSession",
    "resume",
    "resumeSessionAt",
    "mcpServers",
    "selectedSkillBundle",
    "sidecarExtension",
    "trustedProject",
  ]);
  const expectedPair = expectedPackageNativePair(params);
  const extension = params.sidecarExtension;
  if (extension !== undefined && (
    extension !== INCREMENTAL_TEXT_V1 ||
    expectedPair.sdkVersion !== "0.3.337" || expectedPair.nativeVersion !== "2.1.337"
  )) {
    throw new SidecarFailure("invalid_command");
  }
  const trustedProject = params.trustedProject;
  if (trustedProject !== undefined && (
    trustedProject !== TRUSTED_PROJECT_V1 ||
    expectedPair.sdkVersion !== "0.3.337" || expectedPair.nativeVersion !== "2.1.337"
  )) {
    throw new SidecarFailure("invalid_command");
  }
  const trustedProjectEnabled = trustedProject === TRUSTED_PROJECT_V1;
  const cwd = requireString(params, "cwd");
  const model = requireString(params, "model");
  const mcpServers = admittedMcpServers(params.mcpServers);
  const tools = admittedToolsWithMcp(params.tools, mcpServers, trustedProjectEnabled);
  const permissionMode = admittedPermissionMode(params.permissionMode);
  const effort = admittedEffort(params.effort);
  const persistSession = params.persistSession === undefined ? false : params.persistSession;
  if (typeof persistSession !== "boolean") {
    throw new SidecarFailure("invalid_command");
  }
  const resume = params.resume === undefined ? undefined : requireString(params, "resume");
  const resumeSessionAt =
    params.resumeSessionAt === undefined ? undefined : requireString(params, "resumeSessionAt");
  if (resumeSessionAt !== undefined && resume === undefined) {
    throw new SidecarFailure("resume_boundary_invalid");
  }
  if (resume !== undefined && !persistSession) {
    throw new SidecarFailure("resume_persistence_disabled");
  }
  const selectedSkill = selectedSkillBundle(params.selectedSkillBundle);
  // Registered-only open lists only carrier spellings in `tools`, so every
  // native SDK tool lands in `disallowedTools` with the never-available set.
  const disallowed = [
    ...NEVER_AVAILABLE_TOOLS,
    ...ADMISSIBLE_TOOLS.filter((tool) => !tools.includes(tool)),
    ...mcpServers.flatMap((server) => server.admitted).filter((tool) => !tools.includes(tool)),
  ];
  state.tools = tools;
  state.permissionMode = permissionMode;
  state.expectedSdkVersion = expectedPair.sdkVersion;
  state.expectedNativeVersion = expectedPair.nativeVersion;
  if (!checkNodeFloor()) {
    throw new SidecarFailure("node_runtime_unsupported");
  }
  const nativeBinary = requireEnvironment(ENV_NATIVE_BINARY);
  const nativeVersion = await readNativeVersion(expectedPair.nativeVersion);
  const loadedSdk = await importSdk(expectedPair.sdkVersion);
  const sdk = loadedSdk.module;
  state.sdk = sdk;
  state.loadedSdkPackage = loadedSdk.identity.name;
  state.loadedSdkVersion = loadedSdk.identity.version;

  let query;
  try {
    const options = {
      prompt: inputStream(),
      options: {
        cwd,
        model,
        executable: "node",
        pathToClaudeCodeExecutable: nativeBinary,
        // Always explicit: omission would inherit `process.env` and could
        // silently select API-key authentication over the subscription.
        env: childEnvironment(),
        settingSources: [],
        skills: [],
        plugins: [],
        agents: {},
        mcpServers: sdkMcpServers(mcpServers),
        strictMcpConfig: true,
        hooks: {},
        persistSession,
        includePartialMessages: extension === INCREMENTAL_TEXT_V1,
        // `tools` restricts availability; `allowedTools` is deliberately
        // never set, because it auto-allows without prompting.
        tools,
        disallowedTools: disallowed,
        permissionMode,
        canUseTool: (toolName, input) => canUseTool(toolName, input),
        spawnClaudeCodeProcess: (options) => spawnNative(options),
      },
    };
    if (trustedProjectEnabled) {
      // Narrow project-only opt-in: select project settings/instructions and
      // omit the explicit empty skills list so native project skill discovery
      // works without an SDK-generated allowedTools grant. User and local
      // settings stay excluded, and systemPrompt stays unset (no preset).
      options.options.settingSources = ["project"];
      delete options.options.skills;
    }
    if (selectedSkill !== undefined) {
      // The plain-string systemPrompt is the frozen 0.3.270 carrier for
      // resolved text. The omitted default is empty, so this adds only the
      // private wire label: it does not select the provider's ambient preset,
      // load files, enable ambient skills, or merge with per-turn user text.
      options.options.systemPrompt = selectedSkillSystemPrompt(selectedSkill);
    }
    if (effort !== undefined) {
      options.options.effort = effort;
    }
    if (resume !== undefined) {
      options.options.resume = resume;
    }
    if (resumeSessionAt !== undefined) {
      options.options.resumeSessionAt = resumeSessionAt;
    }
    query = sdk.query(options);
  } catch (error) {
    if (error instanceof SidecarFailure) {
      throw error;
    }
    throw new SidecarFailure(resume !== undefined ? "resume_session_unknown" : "construction_failed");
  }
  state.query = query;
  state.incrementalText = extension === undefined ? null : new IncrementalAssistantText();

  // The SDK initialize exchange is the open-time handshake. It is deliberately
  // separate from the async-generator's first system/init message, which is
  // evidence for the first user turn rather than an open gate.
  const initialization = await boundedControl(
    () => query.initializationResult(),
    resume !== undefined ? "resume_session_unknown" : "initialization_failed",
  );
  if (!initialization || typeof initialization !== "object") {
    throw new SidecarFailure("initialization_failed");
  }
  const modelRows = await boundedControl(() => query.supportedModels(), "initialization_failed");
  const supportedModels = supportedModelValues(modelRows);
  const account = await boundedControl(
    () => query.accountInfo(),
    resume !== undefined ? "resume_account_mismatch" : "account_unavailable",
  );
  const readiness = accountProjection(account, resume !== undefined);
  let mcpServerStatus;
  if (mcpServers.length > 0) {
    const reported = await boundedControl(() => query.mcpServerStatus(), "mcp_status_invalid");
    mcpServerStatus = projectMcpStatuses(reported, mcpServers, expectedPair.sdkVersion);
  }
  if (!state.native) {
    throw new SidecarFailure("native_child_unavailable");
  }
  state.cwd = cwd;
  state.requestedModel = model;
  state.capabilities = [];
  state.initialized = false;
  state.firstTurnRejection = null;
  state.effectiveModel = null;
  state.supportedModels = supportedModels;
  state.supportedModelsAvailable = supportedModels.length > 0;
  state.requestedEffort = effort ?? null;
  state.effectiveEffort = null;
  state.sdkTransportCloseRan = false;
  state.closeTimeline = [];
  state.persistSession = persistSession;
  state.resuming = resume !== undefined;
  state.resumeSessionId = resume ?? null;
  state.resumeSessionAt = resumeSessionAt ?? null;
  state.providerSessionId = null;
  state.account = readiness;
  return {
    wire: WIRE,
    behavior: BEHAVIOR,
    ...(extension === undefined ? {} : { sidecarExtension: INCREMENTAL_TEXT_V1 }),
    ...(trustedProjectEnabled ? { trustedProject: TRUSTED_PROJECT_V1 } : {}),
    sdkPackage: state.loadedSdkPackage,
    sdkVersion: state.loadedSdkVersion,
    nativeVersion,
    nodeVersion: process.versions.node,
    cwd,
    requestedModel: model,
    readiness: READINESS_REQUESTED,
    persistSession,
    resuming: resume !== undefined,
    supportedModels,
    capabilities: [],
    account: readiness,
    tools,
    permissionMode,
    ...(effort === undefined ? {} : { requestedEffort: effort }),
    ...(mcpServerStatus === undefined ? {} : { mcpServerStatus }),
    ...(selectedSkill === undefined ? {} : { selectedSkillBundle: selectedSkill }),
  };
}

// The SDK's streaming-input query stays alive for the session. A generator
// that yields one queued message and then returns is a one-shot prompt, which
// lets the SDK close stdin and report an abort/code-1 result after turn one.
// Keep the source open across turns; only the sidecar close command ends it.
class SessionInput {
  constructor() {
    this.queue = [];
    this.waiters = [];
    this.closed = false;
  }

  next() {
    if (this.queue.length > 0) {
      return Promise.resolve({ value: this.queue.shift(), done: false });
    }
    if (this.closed) {
      return Promise.resolve({ value: undefined, done: true });
    }
    return new Promise((resolve) => this.waiters.push(resolve));
  }

  // Do not let an SDK consumer's per-turn iterator cleanup close the session.
  // The sidecar owns session lifetime and calls close() only from handleClose.
  return() {
    return Promise.resolve({ value: undefined, done: true });
  }

  [Symbol.asyncIterator]() {
    return this;
  }

  push(message) {
    if (this.closed) {
      return;
    }
    const resolve = this.waiters.shift();
    if (resolve) {
      resolve({ value: message, done: false });
    } else {
      this.queue.push(message);
    }
  }

  close() {
    if (this.closed) {
      return;
    }
    this.closed = true;
    while (this.waiters.length > 0) {
      this.waiters.shift()({ value: undefined, done: true });
    }
  }
}

const sessionInput = new SessionInput();

function inputStream() {
  return sessionInput;
}

function pushInput(message) {
  sessionInput.push(message);
}

function canonicalPath(value) {
  try {
    return realpathSync.native(path.resolve(value));
  } catch {
    return null;
  }
}

function cwdMatches(expected, observed) {
  const expectedCanonical = canonicalPath(expected);
  const observedCanonical = canonicalPath(observed);
  return expectedCanonical !== null && expectedCanonical === observedCanonical;
}

function endInput() {
  sessionInput.close();
}

async function handleQuery(params) {
  if (!state.query) {
    throw new SidecarFailure("not_open");
  }
  if (state.activeTurnId !== null || state.interruptsInFlight !== 0) {
    throw new SidecarFailure("turn_active");
  }
  if (state.firstTurnRejection !== null) {
    throw new SidecarFailure("session_rejected_terminal", state.firstTurnRejection);
  }
  requireExactParams(params, ["turnId", "text"]);
  const turnId = requireString(params, "turnId");
  const text = requireString(params, "text");
  if (text.length > MAXIMUM_PROMPT_BYTES) {
    throw new SidecarFailure("prompt_too_large");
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
  state.incrementalText?.begin();
  // A new turn owns no advisory state until its own rate notices arrive.
  // Idle or prior-turn state never attaches to this result.
  state.activeTurnRateLimitStatus = null;
  const alreadyInitialized = state.initialized;
  if (state.incrementalText && alreadyInitialized) {
    await emitEvent({ event: "turn_started" });
  }
  pushInput({
    type: "user",
    message: { role: "user", content: [{ type: "text", text }] },
    parent_tool_use_id: null,
    session_id: "",
  });
  if (!state.initialized) {
    try {
      let first;
      try {
        first = await state.query.next();
      } catch {
        throw new SidecarFailure(
          state.resuming ? "resume_session_unknown" : "initialization_failed",
        );
      }
      const system = first?.value;
      if (first?.done === true || system?.type !== "system" || system.subtype !== "init") {
        throw new SidecarFailure(state.resuming ? "resume_session_unknown" : "init_missing");
      }
      if (typeof system.cwd !== "string" || !cwdMatches(state.cwd, system.cwd)) {
        throw new SidecarFailure(state.resuming ? "resume_cwd_mismatch" : "cwd_mismatch");
      }
      if (
        state.resuming &&
        system.apiKeySource !== "oauth" &&
        system.apiKeySource !== "none"
      ) {
        throw new SidecarFailure("resume_account_mismatch");
      }
      if (
        state.resuming &&
        (typeof system.session_id !== "string" || system.session_id.length === 0)
      ) {
        throw new SidecarFailure("resume_session_unknown");
      }
      if (state.resuming && system.session_id !== state.resumeSessionId) {
        throw new SidecarFailure("resume_session_unknown");
      }
      if (typeof system.model !== "string" || system.model.length === 0) {
        throw new SidecarFailure("model_missing");
      }
      if (state.supportedModelsAvailable && !state.supportedModels.includes(system.model)) {
        await emitDiagnostic(
          "error",
          "supported_model_rejected",
          modelQualificationEvidence(system.model),
        );
        throw new SidecarFailure("supported_model_rejected");
      }
      const capabilities = boundedCapabilities(system.capabilities);
      const reportedEffort = system.effort;
      if (reportedEffort !== undefined) {
        admittedEffort(reportedEffort);
        if (state.requestedEffort === null || reportedEffort !== state.requestedEffort) {
          throw new SidecarFailure("effort_unconfirmed");
        }
        state.effectiveEffort = reportedEffort;
      }
      state.incrementalText?.bindSession(system.session_id);
      state.initialized = true;
      state.effectiveModel = system.model;
      state.providerSessionId =
        (state.persistSession || state.resuming) &&
        typeof system.session_id === "string" &&
        system.session_id.length > 0
          ? system.session_id
          : null;
      state.capabilities = capabilities;
      if (!state.incrementalText) state.reader = drainQuery();
    } catch (error) {
      state.incrementalText?.end();
      state.activeTurnId = null;
      state.firstTurnRejection =
        error instanceof SidecarFailure && COMMAND_FAILURE_CODES.has(error.code)
          ? error.code
          : "command_failed";
      throw error;
    }
  }
  if (!state.incrementalText || !alreadyInitialized) {
    await emitEvent({ event: "turn_started" });
  }
  if (state.incrementalText && !alreadyInitialized) state.reader = drainQuery();
  return {
    accepted: true,
    readiness: READINESS_CONFIRMED,
    cwd: state.cwd,
    requestedModel: state.requestedModel,
    model: state.effectiveModel,
    ...(state.providerSessionId === null ? {} : { sessionId: state.providerSessionId }),
    account: state.account,
    ...(state.resuming ? { accountVerified: true } : {}),
    capabilities: state.capabilities,
    ...(state.effectiveEffort === null ? {} : { effort: state.effectiveEffort }),
  };
}

/// Lists only the SDK's bounded session metadata for the leased project. The
/// provider store remains provider-owned: its paths and message bodies never
/// cross this wire, and the returned cwd is the current host lease rather than
/// metadata that could later be used as resume authority.
async function handleListSessions(params) {
  requireExactParams(params, [
    "cwd",
    "limit",
    "offset",
    "expectedSdkVersion",
    "expectedNativeVersion",
  ]);
  const expectedPair = expectedPackageNativePair(params);
  if (
    (state.expectedSdkVersion !== null && state.expectedSdkVersion !== expectedPair.sdkVersion) ||
    (state.expectedNativeVersion !== null && state.expectedNativeVersion !== expectedPair.nativeVersion)
  ) {
    throw new SidecarFailure("sdk_version_mismatch");
  }
  const cwd = requireString(params, "cwd");
  const limit = params.limit;
  const offset = params.offset;
  if (!Number.isSafeInteger(limit) || limit < 1 || limit > 1000) {
    throw new SidecarFailure("listing_invalid");
  }
  if (!Number.isSafeInteger(offset) || offset < 0 || offset > 10_000) {
    throw new SidecarFailure("listing_invalid");
  }
  await readNativeVersion(expectedPair.nativeVersion);
  const sdk = state.sdk ?? (await importSdk(expectedPair.sdkVersion)).module;
  if (typeof sdk.listSessions !== "function") {
    throw new SidecarFailure("sdk_export_missing");
  }
  let sessions;
  try {
    sessions = await boundedControl(
      () =>
        sdk.listSessions({
          dir: cwd,
          limit,
          offset,
          includeWorktrees: false,
          includeProgrammatic: true,
        }),
      "listing_failed",
    );
  } catch (error) {
    if (error instanceof SidecarFailure) {
      throw error;
    }
    throw new SidecarFailure("listing_failed");
  }
  if (!Array.isArray(sessions) || sessions.length > limit) {
    throw new SidecarFailure("listing_invalid");
  }
  const projected = sessions.map((session) => {
    if (!session || typeof session !== "object") {
      throw new SidecarFailure("listing_invalid");
    }
    const sessionId = session.sessionId;
    const title = session.customTitle ?? session.summary;
    if (
      typeof sessionId !== "string" ||
      sessionId.length === 0 ||
      sessionId.length > 4096 ||
      [...sessionId].some((character) => character.charCodeAt(0) < 0x20) ||
      (title !== undefined &&
        (typeof title !== "string" ||
          title.length > 16_384 ||
          [...title].some((character) => character.charCodeAt(0) < 0x20)))
    ) {
      throw new SidecarFailure("listing_invalid");
    }
    const lastModified = session.lastModified;
    const createdAt = session.createdAt;
    if (
      !Number.isSafeInteger(lastModified) ||
      lastModified < 0 ||
      (createdAt !== undefined && (!Number.isSafeInteger(createdAt) || createdAt < 0))
    ) {
      throw new SidecarFailure("listing_invalid");
    }
    return {
      sessionId,
      cwd,
      createdAt: createdAt ?? null,
      lastModified,
      title: title ?? null,
    };
  });
  return { cwd, sessions: projected };
}

async function handleInterrupt(params) {
  if (!state.query) {
    throw new SidecarFailure("not_open");
  }
  requireExactParams(params, ["turnId"]);
  if (requireString(params, "turnId") !== state.activeTurnId) {
    throw new SidecarFailure("turn_released");
  }
  let receipt;
  state.interruptsInFlight += 1;
  state.incrementalText?.cancel();
  try {
    receipt = await state.query.interrupt();
  } catch {
    throw new SidecarFailure("interrupt_failed");
  } finally {
    state.interruptsInFlight -= 1;
  }
  // A receipt only exists on CLIs advertising `interrupt_receipt_v1`. Absence
  // is reported, never assumed away.
  return {
    interrupted: true,
    receipt: state.capabilities.includes("interrupt_receipt_v1") && receipt !== undefined,
  };
}

/// Changes the permission mode of the live session.
///
/// The SDK's own mode change resolves without returning a value, so the
/// confirmation this reports is that the SDK accepted the change, not an
/// independent observation of provider-effective policy. A missing method, a
/// throw, or a differently-valued resolution all fail rather than report a
/// silent success, and the admitted tool set never changes here.
async function handleSetPermissionMode(params) {
  if (!state.query) {
    throw new SidecarFailure("not_open");
  }
  requireExactParams(params, ["mode"]);
  const mode = admittedPermissionMode(requireString(params, "mode"));
  if (typeof state.query.setPermissionMode !== "function") {
    throw new SidecarFailure("permission_mode_unsupported");
  }
  let confirmed;
  try {
    confirmed = await state.query.setPermissionMode(mode);
  } catch {
    throw new SidecarFailure("permission_mode_failed");
  }
  if (confirmed !== undefined && confirmed !== mode) {
    throw new SidecarFailure("permission_mode_unconfirmed");
  }
  state.permissionMode = mode;
  return { permissionMode: mode };
}

/// Changes the live model only when the SDK reports the resulting model.
/// `Query.setModel` is `Promise<void>` in the pinned SDK, so that version has
/// no confirmation signal and returns the typed unconfirmed outcome. A future
/// SDK that explicitly returns the effective model is accepted only when its
/// value exactly matches the requested supported model.
async function handleSetModel(params) {
  if (!state.query) {
    throw new SidecarFailure("not_open");
  }
  requireExactParams(params, ["model"]);
  const model = requireString(params, "model");
  if (!state.supportedModels.includes(model)) {
    throw new SidecarFailure("supported_model_rejected");
  }
  if (typeof state.query.setModel !== "function") {
    throw new SidecarFailure("model_change_unsupported");
  }
  let confirmed;
  try {
    confirmed = await state.query.setModel(model);
  } catch {
    // A provider rejection supplies no effective-model confirmation. Keep the
    // route's contract typed as unconfirmed rather than reporting a requested
    // value or a provider-specific rejection as success.
    throw new SidecarFailure("model_change_unconfirmed");
  }
  if (typeof confirmed !== "string" || confirmed !== model) {
    throw new SidecarFailure("model_change_unconfirmed");
  }
  state.effectiveModel = confirmed;
  return { model: confirmed };
}

/// Closes in contract order: interrupt a live turn, end input, dispose SDK
/// state, then join the independently retained native handle to the declared
/// bound. The SDK's own cleanup outcome is never treated as evidence.
async function handleClose(id, command, params) {
  state.closed = true;
  state.closeTimeline = ["close_requested"];
  let boundMs;
  try {
    requireExactParams(params, ["joinBoundMs"]);
    boundMs = params.joinBoundMs;
    if (
      !Number.isSafeInteger(boundMs) ||
      boundMs < MINIMUM_JOIN_BOUND_MS ||
      boundMs > MAXIMUM_JOIN_BOUND_MS
    ) {
      throw new SidecarFailure("invalid_command");
    }
  } catch (error) {
    await respondFailure(id, command, error instanceof SidecarFailure ? error.code : "invalid_command");
    await writes;
    process.exit(1);
    return;
  }
  // The declared bound governs everything after this point. The native join
  // starts first, so no SDK-side drain can consume the bound and leave the
  // join unreachable, and every remaining await is raced against the same
  // bound. An expired bound is not evidence of exit; it hands the tree to the
  // host's termination authority.
  const joinPromise = state.native ? state.native.join(boundMs) : Promise.resolve(false);
  const bound = boundedWait(boundMs);
  if (state.query) {
    if (state.activeTurnId !== null) {
      state.incrementalText?.cancel();
      state.closeTimeline.push("interrupt_requested");
      try {
        await Promise.race([state.query.interrupt(), bound.expiry]);
        state.closeTimeline.push("interrupt_completed");
      } catch {
        state.closeTimeline.push("interrupt_failed");
        await emitDiagnostic("warning", "interrupt_before_close_failed");
      }
      state.activeTurnId = null;
    }
    endInput();
    state.closeTimeline.push("session_input_closed");
    try {
      state.query.close();
      state.sdkTransportCloseRan = true;
      state.closeTimeline.push("sdk_transport_close_ran");
    } catch {
      state.closeTimeline.push("sdk_transport_close_failed");
      await emitDiagnostic("warning", "sdk_close_failed");
    }
    if (state.reader) {
      try {
        await Promise.race([state.reader, bound.expiry]);
      } catch {
        await emitDiagnostic("warning", "reader_drain_failed");
      }
    }
  }
  for (const pending of state.callbacks.values()) {
    pending.resolve({ behavior: "deny", message: "session closing" });
  }
  state.callbacks.clear();
  const joined = await joinPromise;
  state.closeTimeline.push(joined ? "native_join_exited" : "native_join_survivor");
  bound.cancel();
  const nativeEvidence = state.native?.evidence() ?? {
    event: null,
    code: null,
    signal: null,
  };
  // Report what was observed, not what is hoped. The retained handle still
  // showing an unexited child is a positive survivor observation; the host
  // treats that as cleanup failure rather than an absence of news.
  await respond(id, command, true, {
    nativeJoin: joined ? "exited" : "survivor",
    joinBoundMs: boundMs,
    nativeExitObserved: joined,
    nativeExitEvent: nativeEvidence.event,
    nativeExitCode: nativeEvidence.code,
    nativeExitSignal: nativeEvidence.signal,
    sdkTransportCloseRan: state.sdkTransportCloseRan,
    closeTimeline: state.closeTimeline,
  });
  await writes;
  process.exit(joined ? 0 : 1);
}

async function dispatch(record) {
  const { id, command } = record;
  const params = record.params ?? {};
  if (command === "close") {
    await handleClose(id, command, params);
    return;
  }
  try {
    let data;
    switch (command) {
      case "open":
        data = await handleOpen(params);
        break;
      case "query":
        data = await handleQuery(params);
        break;
      case "interrupt":
        data = await handleInterrupt(params);
        break;
      case "set_permission_mode":
        data = await handleSetPermissionMode(params);
        break;
      case "set_model":
        data = await handleSetModel(params);
        break;
      case "list_sessions":
        data = await handleListSessions(params);
        break;
      default:
        throw new SidecarFailure("unknown_command");
    }
    await respond(id, command, true, data);
  } catch (error) {
    if (error instanceof SidecarFailure) {
      await respondFailure(id, command, error.code, error.originalCode);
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
    id.length <= MAXIMUM_COMMAND_ID_BYTES &&
    ![...id].some((character) => character.charCodeAt(0) < 0x20 || character.charCodeAt(0) === 0x7f)
  );
}

function handleLine(line) {
  if (line.length > MAXIMUM_RECORD_BYTES) {
    return terminal("record_too_large");
  }
  if (line.length === 0) {
    return terminal("empty_record");
  }
  let record;
  try {
    record = JSON.parse(line);
  } catch {
    return terminal("malformed_json");
  }
  if (!record || (record.type !== "command" && record.type !== "callback_response")) {
    return terminal(record?.type === undefined ? "missing_type" : "unknown_record");
  }
  if (record.type === "callback_response") {
    if (!validCommandId(record.id)) {
      return terminal("invalid_command");
    }
    return resolveCallback(record);
  }
  if (!validCommandId(record.id) || !COMMANDS.has(record.command)) {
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

let buffer = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (chunk) => {
  buffer += chunk;
  let end = buffer.indexOf("\n");
  while (end !== -1) {
    const line = buffer.slice(0, end);
    buffer = buffer.slice(end + 1);
    void handleLine(line);
    end = buffer.indexOf("\n");
  }
  if (buffer.length > MAXIMUM_RECORD_BYTES) {
    void terminal("record_too_large");
  }
});
process.stdin.on("end", () => {
  if (state.closed) {
    return;
  }
  endInput();
  if (state.query) {
    try {
      state.query.close();
    } catch {
      process.exitCode = 1;
    }
  }
  // Stdin EOF is not a joined close: the host escalates through its
  // descendant-tree authority when it observes no explicit close state.
  process.exit(process.exitCode ?? 1);
});
process.on("unhandledRejection", () => {
  void terminal("internal_error");
});
