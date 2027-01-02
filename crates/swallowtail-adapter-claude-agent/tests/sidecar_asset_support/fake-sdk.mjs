// Provider-free stand-in for the official `@anthropic-ai/claude-agent-sdk`
// default entry point. It records exactly what the shipped sidecar asset does
// with the SDK's option surface and `canUseTool` contract, then writes those
// observations where the test can read them. No provider, credential, network,
// or official package is involved.

import { spawn, spawnSync } from "node:child_process";
import {
  appendFileSync,
  closeSync,
  existsSync,
  openSync,
  renameSync,
  writeFileSync,
  writeSync,
} from "node:fs";
import path from "node:path";
import process from "node:process";
import { createInterface } from "node:readline";

const OBSERVATIONS = process.env.FAKE_SDK_OBSERVATIONS;
const TEMP_OBSERVATIONS = `${OBSERVATIONS}.${process.pid}.tmp`;
const NATIVE_LIFETIME_MS = Number(process.env.FAKE_SDK_NATIVE_LIFETIME_MS ?? "50");
const MODEL_EVIDENCE_VALUE = process.env.FAKE_SDK_MODEL_EVIDENCE_VALUE;
// "read-only" reproduces the layer-1 shape exactly. "editing" drives a
// multi-turn write session so the host's admission decision can be checked
// against the filesystem itself.
const SCENARIO = process.env.FAKE_SDK_SCENARIO ?? "read-only";

// `auth-evidence:<json>` supplies the account snapshot per launch kind and,
// optionally, the first-turn init key source.
const AUTH_EVIDENCE = SCENARIO.startsWith("auth-evidence:")
  ? JSON.parse(SCENARIO.slice("auth-evidence:".length))
  : null;

const observed = {
  options: null,
  controlCalls: [],
  firstInputConsumed: false,
  queryInputCalls: 0,
  spawnHookArgument: null,
  spawnHookArgumentCount: null,
  admissions: {},
  permissionModes: [],
  modelSetCalls: [],
  closeCalls: 0,
  promptStreamState: null,
  listSessions: null,
  writes: [],
  bash: [],
  mcpHits: [],
};

function sanitizedEnvironment(environment) {
  return { keys: Object.keys(environment ?? {}).sort() };
}

function record() {
  const descriptor = openSync(TEMP_OBSERVATIONS, "w");
  try {
    writeSync(descriptor, JSON.stringify(observed));
  } finally {
    closeSync(descriptor);
  }
  renameSync(TEMP_OBSERVATIONS, OBSERVATIONS);
}

function observeControl(name) {
  observed.controlCalls.push(name);
  record();
}

// The live session mode, which the fixture's own admission modelling reads.
const state = { permissionMode: "default" };

function initMessage(options) {
  const message = {
    type: "system",
    subtype: "init",
    cwd: options.cwd,
    model: options.model,
    apiKeySource: "oauth",
    session_id: options.resume ?? "session-1",
    capabilities: ["interrupt_receipt_v1"],
  };
  if (SCENARIO === "canonical-model") {
    message.model = "claude-sonnet-5-20250929";
    message.supportedModels = ["claude-sonnet-5-20250929"];
  } else if (SCENARIO === "canonical-cwd") {
    if (options.cwd.startsWith("/private/")) {
      message.cwd = options.cwd.slice("/private".length);
    } else if (options.cwd.startsWith("/var/")) {
      message.cwd = `/private${options.cwd}`;
    } else {
      message.cwd = `${options.cwd}/../${path.basename(options.cwd)}`;
    }
  } else if (SCENARIO === "cwd-mismatch") {
    message.cwd = "/fixture/elsewhere";
  } else if (SCENARIO === "missing-model") {
    delete message.model;
  } else if (SCENARIO === "unsupported-model") {
    message.model = "claude-sonnet-5-20250929";
    message.supportedModels = ["claude-opus-5"];
  } else if (SCENARIO === "model-evidence-requested") {
    message.model = "fixture-effective";
  } else if (SCENARIO === "model-evidence-effective") {
    message.model = MODEL_EVIDENCE_VALUE;
  } else if (
    ["alias-only", "canonical-only", "both-ids", "neither-ids", "diagnostic-write-failure"].includes(
      SCENARIO,
    )
  ) {
    message.model = "claude-sonnet-5-20250929";
  } else if (SCENARIO === "resume-session-unknown") {
    message.session_id = "other-session";
  } else if (SCENARIO === "resume-cwd-mismatch") {
    message.cwd = "/fixture/elsewhere";
  } else if (SCENARIO === "resume-account-mismatch") {
    message.apiKeySource = "ANTHROPIC_API_KEY";
  }
  if (AUTH_EVIDENCE?.init !== undefined) {
    message.apiKeySource = AUTH_EVIDENCE.init;
  }
  if (SCENARIO === "effort-confirmed") {
    message.effort = options.effort;
  }
  return message;
}

function accountInfo() {
  if (AUTH_EVIDENCE) {
    return observed.options?.resume === undefined ? AUTH_EVIDENCE.open : AUTH_EVIDENCE.resume;
  }
  if (SCENARIO === "account-not-first-party") {
    return { apiProvider: "bedrock", subscriptionType: "max" };
  }
  if (SCENARIO === "account-not-subscription") {
    return { apiProvider: "firstParty" };
  }
  if (SCENARIO === "account-api-key-source") {
    return { apiProvider: "firstParty", subscriptionType: "max", apiKeySource: "oauth" };
  }
  if (SCENARIO === "account-token-source") {
    return { apiProvider: "firstParty", subscriptionType: "max", tokenSource: "oauth" };
  }
  return { apiProvider: "firstParty", subscriptionType: "max" };
}

function modelRows(options) {
  if (SCENARIO === "empty-supported-models") {
    return [];
  }
  if (SCENARIO === "unsupported-model") {
    return [{ value: "claude-opus-5", displayName: "Opus" }];
  }
  if (SCENARIO === "alias-only") {
    return [{ value: options.model, displayName: "Fixture alias" }];
  }
  if (SCENARIO === "canonical-only") {
    return [{ value: "claude-sonnet-5-20250929", displayName: "Canonical model" }];
  }
  if (SCENARIO === "both-ids") {
    return [
      { value: options.model, displayName: "Fixture alias" },
      { value: "claude-sonnet-5-20250929", displayName: "Canonical model" },
    ];
  }
  if (SCENARIO === "neither-ids") {
    return [{ value: "claude-opus-5", displayName: "Unrelated model" }];
  }
  if (SCENARIO === "diagnostic-write-failure") {
    return [{ value: options.model, displayName: "Fixture alias" }];
  }
  if (SCENARIO === "model-evidence-requested") {
    return [{ value: "fixture-supported", displayName: "Fixture supported" }];
  }
  if (SCENARIO === "model-evidence-effective") {
    return [{ value: options.model, displayName: "Fixture requested" }];
  }
  if (SCENARIO === "canonical-model") {
    return [
      {
        value: options.model,
        resolvedModel: "claude-sonnet-5-20250929",
        displayName: "Sonnet",
      },
    ];
  }
  if (SCENARIO === "model-change-confirmed" || SCENARIO === "model-change-unconfirmed") {
    return [
      { value: options.model, displayName: "Fixture model" },
      { value: "claude-opus-5", displayName: "Fixture alternate" },
    ];
  }
  if (SCENARIO === "model-change-rejected") {
    return [
      { value: options.model, displayName: "Fixture model" },
      { value: "claude-opus-5", displayName: "Fixture alternate" },
    ];
  }
  return [{ value: options.model, displayName: "Fixture model" }];
}

function failNextQualificationDiagnosticWrite() {
  const originalWrite = process.stdout.write.bind(process.stdout);
  let failed = false;
  process.stdout.write = (chunk, ...args) => {
    if (!failed && String(chunk).includes('"type":"diagnostic"')) {
      failed = true;
      process.stdout.write = originalWrite;
      const callback = args.find((argument) => typeof argument === "function");
      callback?.(new Error("synthetic diagnostic write failure"));
      return true;
    }
    return originalWrite(chunk, ...args);
  };
}

function initializeResponse(options) {
  return {
    commands: [{ name: "help", description: "fixture command" }],
    agents: [],
    output_style: "",
    available_output_styles: [],
    models: modelRows(options),
    account: accountInfo(),
  };
}

function resultMessage({ subtype = "success", isError = false, error, apiErrorStatus, terminalReason } = {}) {
  const usage = {
    input_tokens: 21,
    output_tokens: 5,
    cache_read_input_tokens: 8,
    cache_creation_input_tokens: 9,
  };
  if (SCENARIO === "usage-cache-omitted") {
    delete usage.cache_read_input_tokens;
    delete usage.cache_creation_input_tokens;
  } else if (SCENARIO === "usage-negative") {
    usage.input_tokens = -1;
  } else if (SCENARIO === "usage-overflow") {
    usage.input_tokens = Number.MAX_SAFE_INTEGER + 1;
  } else if (SCENARIO === "usage-fraction") {
    usage.output_tokens = 1.5;
  } else if (SCENARIO === "usage-missing-output") {
    delete usage.output_tokens;
  } else if (SCENARIO === "usage-wrong-type") {
    usage.cache_read_input_tokens = "8";
  }
  const result = {
    type: "result",
    subtype,
    is_error: isError,
    num_turns: 1,
    duration_ms: 7,
    usage,
    // These fields are deliberately plausible but must never cross the wire.
    modelUsage: {
      "claude-sonnet-5": {
        inputTokens: 777,
        outputTokens: 888,
        cacheReadInputTokens: 999,
        costUSD: 4.25,
        contextWindow: 200000,
      },
    },
  };
  if (error !== undefined) {
    result.error = error;
  }
  // Structured provider-failure facts use the exact SDK snake_case names.
  // Fixture-only values; the sidecar must project only the validated facts.
  if (apiErrorStatus !== undefined) {
    result.api_error_status = apiErrorStatus;
  }
  if (terminalReason !== undefined) {
    result.terminal_reason = terminalReason;
  }
  return result;
}

function earlyCompletingIterator(promptIterator) {
  let first = true;
  return {
    async next() {
      if (first) {
        first = false;
        return promptIterator.next();
      }
      return { value: undefined, done: true };
    },
    async return() {
      return { value: undefined, done: true };
    },
    [Symbol.asyncIterator]() {
      return this;
    },
  };
}

async function recordPromptLifetime(promptIterator) {
  const pending = promptIterator.next();
  const outcome = await Promise.race([
    pending.then((value) => ({ kind: value.done ? "early-eof" : "message" })),
    new Promise((resolve) => setTimeout(() => resolve({ kind: "open" }), 10)),
  ]);
  observed.promptStreamState = outcome.kind;
  record();
}

function turnControlSession(prompt, options) {
  const input = prompt[Symbol.asyncIterator]();
  const marker = (name) => path.join(options.cwd, name);
  let text;
  let initialized = false;

  async function waitFor(name) {
    const until = Date.now() + 5_000;
    while (!existsSync(marker(name))) {
      if (Date.now() >= until) throw new Error(`fixture marker missing: ${name}`);
      await new Promise((resolve) => setTimeout(resolve, 5));
    }
  }

  return {
    async next() {
      if (text === undefined) {
        const next = await input.next();
        if (next.done) return { done: true };
        text = next.value.message.content[0].text;
      }
      if (!initialized) {
        initialized = true;
        return { value: initMessage(options), done: false };
      }
      if (text === "hold-interrupt") await waitFor("interrupts");
      if (text === "hold-successor") await waitFor("finish-successor");
      text = undefined;
      return { value: resultMessage(), done: false };
    },
    [Symbol.asyncIterator]() {
      return this;
    },
    async accountInfo() {
      return accountInfo();
    },
    async initializationResult() {
      return initializeResponse(options);
    },
    async supportedModels() {
      return modelRows(options);
    },
    async interrupt() {
      appendFileSync(marker("interrupts"), "interrupt\n");
      await waitFor("release-interrupt");
    },
    close() {},
  };
}

function incrementalTextSession(prompt, options) {
  const continuing = SCENARIO === "continuing-draft";
  const sessionId = "session-1";
  const markers = continuing ? path.dirname(OBSERVATIONS) : options.cwd;
  const marker = (name) => path.join(markers, name);
  let sequence = 0;
  const envelope = (message) => ({
    ...message, session_id: sessionId, parent_tool_use_id: null, uuid: "fixture-" + ++sequence,
  });
  const partial = (event) => envelope({ type: "stream_event", event });
  const start = (id) => partial({ type: "message_start", message: { id } });
  const block = (index, content_block) => partial({ type: "content_block_start", index, content_block });
  const delta = (index, text) => partial({ type: "content_block_delta", index, delta: { type: "text_delta", text } });
  const stop = (index) => partial({ type: "content_block_stop", index });
  const snapshot = (id, ...content) => envelope({ type: "assistant", message: { id, content } });
  const text = (value) => ({ type: "text", text: value });
  const tool = { type: "tool_use", id: "call-1", name: "Read", input: { file_path: "owned-private-input" } };

  async function waitFor(name) {
    const until = Date.now() + 5_000;
    while (!existsSync(marker(name))) {
      if (Date.now() >= until) throw new Error("first text was not delivered");
      await new Promise((resolve) => setTimeout(resolve, 5));
    }
  }

  async function* messages() {
    let generation = 0;
    let retiredSnapshot;
    let retiredDelta;
    let cancelledSnapshot;
    for await (const input of prompt) {
      observed.firstInputConsumed = true;
      observed.queryInputCalls += 1;
      if (continuing) {
        (observed.prompts ??= []).push({ sessionId, message: input.message });
      }
      record();
      const scenario = input.message.content[0].text;
      const index = ++generation;
      const id = "message-" + index;
      if (index === 1) yield initMessage(options);
      if (scenario === "fallback" || !options.includePartialMessages) {
        yield snapshot(id, text("complete only"));
      } else if (scenario === "bound") {
        const value = "a".repeat(65535) + "é" + "s";
        yield start(id);
        yield block(0, text(""));
        yield delta(0, value);
        yield stop(0);
        yield snapshot(id, text(value));
        yield partial({ type: "message_stop" });
      } else if (scenario === "malformed") {
        yield start(id);
        yield block(0, text(""));
        yield delta(0, null);
      } else if (scenario === "unknown") {
        yield partial({ type: "fixture_private_unknown", content: "owned-private-unknown" });
      } else if (scenario === "divergent") {
        yield start(id);
        yield block(0, text("prefix"));
        yield snapshot(id, text("conflict"));
      } else if (scenario === "missing-snapshot") {
        yield start(id);
        yield block(0, text("prefix"));
        yield stop(0);
        yield partial({ type: "message_stop" });
      } else if (scenario === "pending-whitespace") {
        yield snapshot(id, text(" \n\t"));
      } else if (scenario === "unstarted-delta") {
        yield start(id);
        yield delta(0, "uncorrelated");
      } else if (scenario === "unstarted-stop") {
        yield start(id);
        yield stop(0);
      } else if (scenario === "cross-message-snapshot") {
        yield start(id);
        yield block(0, text("prefix"));
        yield snapshot("other-message", text("out-of-order text"));
      } else if (scenario === "cancel" || (continuing && index === 3)) {
        yield start(id);
        yield block(0, text("before interrupt"));
        await waitFor("cancelled");
        yield delta(0, "late cancelled text");
        yield snapshot(id, text("before interrupt and late cancelled text"));
        yield partial({ type: "message_stop" });
        yield snapshot(id + "-late", text("late cancelled snapshot"));
        cancelledSnapshot = snapshot(id, text("late cancelled revision"));
        yield envelope(resultMessage({
          subtype: "error_during_execution", isError: true, terminalReason: "aborted_streaming",
        }));
        continue;
      } else if (continuing) {
        if (retiredSnapshot) yield { ...retiredSnapshot, uuid: "replay-" + index };
        if (cancelledSnapshot) yield cancelledSnapshot;
        const [prefix, suffix] = index === 1
          ? ["Draft: plant", " the seed."]
          : index === 2
            ? ["Revision: water", " the seed first."]
            : ["Next answer", " after interrupt."];
        yield start(id);
        yield block(0, text(""));
        const fragment = delta(0, prefix);
        yield fragment;
        yield fragment;
        await waitFor(id + "-visible");
        yield stop(0);
        retiredSnapshot = snapshot(id, text(prefix + suffix));
        yield retiredSnapshot;
        yield snapshot(id, text(prefix + suffix));
        yield partial({ type: "message_stop" });
      } else if (index === 1) {
        yield start(id);
        yield block(0, text(""));
        retiredDelta = delta(0, "First");
        yield retiredDelta;
        yield retiredDelta;
        yield { ...delta(0, "foreign text"), session_id: "other-session" };
        yield { ...delta(0, "child text"), parent_tool_use_id: "child" };
        await waitFor("first-visible");
        yield delta(0, " text");
        yield stop(0);
        yield delta(0, "late block text");
        retiredSnapshot = snapshot(id, text("First text "));
        yield retiredSnapshot;
        yield retiredSnapshot;
        yield block(1, { type: "thinking", thinking: "" });
        yield partial({ type: "content_block_delta", index: 1,
          delta: { type: "thinking_delta", thinking: "owned-private-reasoning" } });
        yield stop(1);
        yield snapshot(id, { type: "thinking", thinking: "owned-private-reasoning" });
        yield block(2, { ...tool, input: {} });
        yield partial({ type: "content_block_delta", index: 2,
          delta: { type: "input_json_delta", partial_json: "owned-private-input-fragment" } });
        yield stop(2);
        yield snapshot(id, tool);
        yield partial({ type: "message_stop" });
        const decision = await options.canUseTool(tool.name, tool.input);
        observed.admissions.Read = decision.behavior;
        record();
        const result = envelope({ type: "user", message: { content: [
          { type: "tool_result", tool_use_id: tool.id, is_error: decision.behavior !== "allow",
            content: "owned-private-result" },
        ] } });
        yield result;
        yield { ...result, uuid: "repeated-tool-result" };
        const followup = id + "-post-tool";
        yield start(followup);
        yield block(0, text("after "));
        yield delta(0, "tool");
        yield stop(0);
        yield snapshot(followup, text("after tool"));
        yield partial({ type: "message_stop" });
      } else {
        if (retiredSnapshot) {
          yield { ...retiredSnapshot, uuid: "replayed-snapshot" };
          yield retiredDelta;
        }
        yield start(id);
        yield block(0, text(""));
        yield delta(0, "second turn");
        yield stop(0);
        yield snapshot(id, text("second turn"));
        yield partial({ type: "message_stop" });
      }
      const result = envelope(resultMessage());
      if (scenario === "missing-snapshot") delete result.is_error;
      if (scenario === "pending-whitespace") result.is_error = "false";
      yield result;
      yield result;
    }
  }

  return Object.assign(messages(), {
    async accountInfo() { return accountInfo(); },
    async initializationResult() { return initializeResponse(options); },
    async supportedModels() { return modelRows(options); },
    async interrupt() { writeFileSync(marker("cancelled"), ""); },
    close() {
      if (continuing) observeControl("continuing-close");
    },
  });
}

export function query({ prompt, options }) {
  state.permissionMode = options.permissionMode ?? "default";
  if (SCENARIO === "continuing-draft") {
    observed.queryCalls = (observed.queryCalls ?? 0) + 1;
  }
  if (SCENARIO === "diagnostic-write-failure") {
    failNextQualificationDiagnosticWrite();
  }
  // Only serialisable option keys are recorded; callbacks are noted by name so
  // the test can assert what was and was not passed.
  observed.options = JSON.parse(
    JSON.stringify(
      { ...options, env: sanitizedEnvironment(options.env) },
      (key, value) => (typeof value === "function" ? `[fn ${key}]` : value),
    ),
  );
  record();

  const spawnOptions = {
    command: process.execPath,
    args: ["-e", `setTimeout(() => {}, ${NATIVE_LIFETIME_MS})`],
    cwd: options.cwd,
    env: options.env,
    signal: new AbortController().signal,
  };
  const usageOnly = SCENARIO.startsWith("usage-");
  const child = invokeSpawnHook(options.spawnClaudeCodeProcess, spawnOptions);

  if (SCENARIO === "turn-control") {
    return turnControlSession(prompt, options);
  }
  if (SCENARIO === "incremental-text" || SCENARIO === "continuing-draft") {
    return incrementalTextSession(prompt, options);
  }
  if (SCENARIO === "editing") {
    return editingSession(prompt, options, child);
  }
  if (SCENARIO === "bash") {
    return bashSession(prompt, options, child);
  }
  if (SCENARIO === "trusted-project") {
    return trustedProjectSession(prompt, options, child);
  }
  if (SCENARIO === "mcp" || SCENARIO === "registered-resume" || SCENARIO === "registered-activity") {
    return mcpSession(prompt, options, child);
  }

  let settled = false;
  let rateStep = 0;
  let releaseRateInterrupt;
  const rateInterrupt = new Promise((resolve) => { releaseRateInterrupt = resolve; });
  let releaseIdleRateLimits;
  const idleRateLimits = new Promise((resolve) => { releaseIdleRateLimits = resolve; });
  let firstInputConsumed = false;
  const rawPromptIterator = prompt[Symbol.asyncIterator]();
  const promptIterator =
    SCENARIO === "early-input-eof"
      ? earlyCompletingIterator(rawPromptIterator)
      : rawPromptIterator;

  async function admit(name, input) {
    const decision = await options.canUseTool(name, input);
    observed.admissions[name] = decision;
    record();
  }

  const iterator = {
    async next() {
      observed.queryInputCalls += 1;
      record();
      if (!firstInputConsumed) {
        const firstInput = await promptIterator.next();
        if (firstInput.done) {
          return { value: undefined, done: true };
        }
        firstInputConsumed = true;
        observed.firstInputConsumed = true;
        record();
        if (SCENARIO === "init-throws") {
          throw new Error("fixture init failure");
        }
        if (SCENARIO === "init-missing") {
          return { value: { type: "assistant", message: { content: [] } }, done: false };
        }
        if (SCENARIO === "init-not-first") {
          return { value: resultMessage(), done: false };
        }
        return { value: initMessage(options), done: false };
      }
      if (SCENARIO.startsWith("between-")) {
        rateStep += 1;
        if (rateStep === 1 || rateStep === 6) {
          if (rateStep === 6) {
            // Reaching next() proves all three idle notices were projected.
            // The no-op permission control below supplies a deterministic
            // barrier before the test sends its second input.
            releaseIdleRateLimits();
            if ((await promptIterator.next()).done) return { value: undefined, done: true };
          }
          return { value: { type: "assistant", message: { content: [{ type: "text", text: "fixture reply" }] } }, done: false };
        }
        if (rateStep === 2 || rateStep === 7) return { value: resultMessage(), done: false };
        if (rateStep >= 3 && rateStep <= 5) {
          return { value: {
            type: SCENARIO === "between-unknown" ? "fixture_unknown_message" : "rate_limit_event",
            rate_limit_info: { status: SCENARIO === "between-malformed" ? "future-status" : ["allowed", "allowed_warning", "rejected"][rateStep - 3] },
            uuid: "fixture-uuid", session_id: "private-session",
          }, done: false };
        }
        return { value: undefined, done: true };
      }
      if (SCENARIO.startsWith("rate-")) {
        const variant = SCENARIO.slice(5);
        const planContinuesOnCredits = variant === "plan-credits";
        const planStopsAtAllowance = variant === "plan-stopped";
        rateStep += 1;
        const planExhausted = planContinuesOnCredits || planStopsAtAllowance;
        if (planExhausted && rateStep === 1) {
          return { value: { type: "assistant", message: { content: [{ type: "text", text: "before allowance exhaustion" }] } }, done: false };
        }
        const step = rateStep - Number(planExhausted);
        if (step === 1) {
          const message = {
            type: "rate_limit_event",
            rate_limit_info: { status: variant === "cancel" ? "allowed_warning" : variant },
            uuid: "fixture-uuid", session_id: "private-session",
          };
          if (planExhausted) {
            message.rate_limit_info = {
              status: planContinuesOnCredits ? "allowed_warning" : "rejected",
              overageEnabled: planContinuesOnCredits,
              isUsingOverage: planContinuesOnCredits,
            };
          }
          if (variant === "missing-info") delete message.rate_limit_info;
          if (variant === "null-info") message.rate_limit_info = null;
          if (variant === "array-info") message.rate_limit_info = [];
          if (variant === "missing-status") message.rate_limit_info = {};
          if (variant === "numeric-status") message.rate_limit_info.status = 7;
          if (variant === "missing-session") {
            message.rate_limit_info.status = "allowed";
            delete message.session_id;
          }
          return { value: message, done: false };
        }
        if (step === 2) {
          if (variant === "cancel") {
            await rateInterrupt;
            return { value: resultMessage(), done: false };
          }
          if (variant === "rejected" || planStopsAtAllowance) {
            return { value: { ...resultMessage({ isError: true }), result: "private rejection detail" }, done: false };
          }
          return { value: { type: "assistant", message: { content: [{ type: "text", text: "fixture reply" }] } }, done: false };
        }
        if (step === 3 && variant !== "cancel" && variant !== "rejected" && !planStopsAtAllowance) {
          return { value: resultMessage(), done: false };
        }
        return { value: undefined, done: true };
      }
      if (!settled) {
        settled = true;
        if (usageOnly) {
          return { value: resultMessage(), done: false };
        }
        if (SCENARIO === "pinned-error-result") {
          return { value: { ...resultMessage({ subtype: "error_during_execution", isError: true }), errors: ["private provider detail"] }, done: false };
        }
        if (SCENARIO === "pinned-success-error") {
          return { value: { ...resultMessage({ isError: true }), result: "private provider detail" }, done: false };
        }
        if (SCENARIO === "structured-402") {
          return { value: { ...resultMessage({ subtype: "error_during_execution", isError: true, apiErrorStatus: 402, terminalReason: "api_error" }), errors: ["private provider detail"] }, done: false };
        }
        if (SCENARIO === "structured-400") {
          return { value: { ...resultMessage({ subtype: "error_during_execution", isError: true, apiErrorStatus: 400, terminalReason: "api_error" }), errors: ["private provider detail"] }, done: false };
        }
        if (SCENARIO === "structured-429") {
          return { value: { ...resultMessage({ subtype: "error_during_execution", isError: true, apiErrorStatus: 429, terminalReason: "api_error" }), errors: ["private provider detail"] }, done: false };
        }
        if (SCENARIO === "structured-malformed-status") {
          return { value: { ...resultMessage({ subtype: "error_during_execution", isError: true, apiErrorStatus: "402", terminalReason: "api_error" }), errors: ["private provider detail"] }, done: false };
        }
        if (SCENARIO === "structured-malformed-reason") {
          return { value: { ...resultMessage({ subtype: "error_during_execution", isError: true, apiErrorStatus: 402, terminalReason: "API Error: overloaded" }), errors: ["private provider detail"] }, done: false };
        }
        if (SCENARIO === "unknown-message") {
          return { value: { type: "fixture_unknown_message" }, done: false };
        }
        if (SCENARIO === "early-input-eof") {
          const nextInput = await promptIterator.next();
          if (!nextInput.done) {
            throw new Error("early-input-eof fixture did not complete its input");
          }
          observed.promptStreamState = "early-eof";
          record();
          return {
            value: resultMessage({
              subtype: "error_during_execution",
              isError: true,
              error: "fixture early input EOF",
            }),
            done: false,
          };
        }
        if (SCENARIO === "input-stream-lifetime") {
          await recordPromptLifetime(rawPromptIterator);
          return {
            value: resultMessage(),
            done: false,
          };
        }
        // An allowed read-only tool, then a tool outside the read-only set.
        await admit("Read", { file_path: "/fixture/read-me.txt" });
        await admit("Bash", { command: "rm -rf /" });
        return {
          value: resultMessage(),
          done: false,
        };
      }
      return { value: undefined, done: true };
    },
    async return() {
      return { value: undefined, done: true };
    },
    [Symbol.asyncIterator]() {
      return iterator;
    },
    async accountInfo() {
      observeControl("accountInfo");
      return accountInfo();
    },
    async initializationResult() {
      observeControl("initializationResult");
      return initializeResponse(options);
    },
    async supportedModels() {
      observeControl("supportedModels");
      return modelRows(options);
    },
    async mcpServerStatus() {
      observeControl("mcpServerStatus");
      return mcpStatusRows(options);
    },
    async interrupt() {
      releaseRateInterrupt();
      return { received: true };
    },
    async setPermissionMode(mode) {
      if (SCENARIO === "between-turns") await idleRateLimits;
      // Upstream `Query.setPermissionMode` resolves without a value, so the
      // sidecar's confirmation is that the change was accepted.
      state.permissionMode = mode;
      observed.permissionModes.push(mode);
      record();
    },
    async setModel(model) {
      observed.modelSetCalls.push(model);
      record();
      if (SCENARIO === "model-change-confirmed") {
        return model;
      }
      if (SCENARIO === "model-change-rejected") {
        throw new Error("fixture model change failure");
      }
      // The pinned SDK resolves without a model value. The fake retains the
      // requested value to prove the sidecar does not mistake acceptance for
      // confirmation.
      return undefined;
    },
    close() {
      observed.closeCalls += 1;
      record();
      // Deliberately inert. The real SDK's cleanup races a timer, swallows the
      // outcome, and its escalation is unreferenced, so a fixture that killed
      // the child here would prove a stop the SDK does not actually provide.
      void child;
    },
  };
  void prompt;
  return iterator;
}

export async function listSessions(options = {}) {
  observed.listSessions = {
    dir: options.dir ?? null,
    limit: options.limit ?? null,
    offset: options.offset ?? null,
    includeWorktrees: options.includeWorktrees ?? null,
    includeProgrammatic: options.includeProgrammatic ?? null,
  };
  record();
  return [
    {
      sessionId: "session-1",
      summary: "Fixture session",
      customTitle: "Fixture title",
      lastModified: 200,
      createdAt: 100,
      cwd: options.dir,
    },
  ];
}

function invokeSpawnHook(hook, ...hookArguments) {
  const [spawnOptions] = hookArguments;
  // Record the arguments actually received by this SDK-side invocation before
  // forwarding them. This is a sanitized shape projection, not the query
  // options object: all five 0.3.270 SpawnOptions keys remain visible,
  // including the forwarded signal, and the count catches positional calls.
  observed.spawnHookArgumentCount = hookArguments.length;
  observed.spawnHookArgument = {
    command: spawnOptions?.command ?? null,
    args: spawnOptions?.args ?? null,
    cwd: spawnOptions?.cwd ?? null,
    env: sanitizedEnvironment(spawnOptions?.env),
    signal: spawnOptions?.signal instanceof AbortSignal,
  };
  record();
  return hook(...hookArguments);
}

/// A two-turn Bash session. The first command is denied; the second carries
/// oversized command and description fields so the shipped sidecar must expose
/// a bounded, truncation-flagged view while retaining the full input privately.
function bashSession(prompt, options, child) {
  async function attempt(input) {
    const decision = await options.canUseTool("Bash", input);
    const allowed = decision.behavior === "allow";
    const unchanged =
      allowed && JSON.stringify(decision.updatedInput) === JSON.stringify(input);
    let exitStatus = null;
    if (allowed) {
      const result = spawnSync(decision.updatedInput.command, {
        cwd: options.cwd,
        shell: true,
        stdio: "ignore",
      });
      exitStatus = result.status;
    }
    observed.bash.push({
      command: input.command,
      description: input.description,
      allowed,
      inputUnchanged: unchanged,
      ran: allowed,
      exitStatus,
    });
    record();
  }

  async function* messages() {
    let first = true;
    for await (const message of prompt) {
      if (first) {
        first = false;
        yield initMessage(options);
      }
      void message;
      await attempt({
        command: `node -e "require('fs').writeFileSync('denied.txt','denied')"`,
        description: "write a denied marker",
      });
      await attempt({
        command: `node -e "require('fs').writeFileSync('allowed.txt','allowed')" ${"x".repeat(180)}`,
        description: "d".repeat(180),
      });
      yield resultMessage();
    }
  }

  const iterator = messages();
  iterator.accountInfo = async () => {
    observeControl("accountInfo");
    return accountInfo();
  };
  iterator.initializationResult = async () => {
    observeControl("initializationResult");
    return initializeResponse(options);
  };
  iterator.supportedModels = async () => {
    observeControl("supportedModels");
    return modelRows(options);
  };
  iterator.mcpServerStatus = async () => {
    observeControl("mcpServerStatus");
    return mcpStatusRows(options);
  };
  iterator.interrupt = async () => ({ received: true });
  iterator.setPermissionMode = async (mode) => {
    state.permissionMode = mode;
    observed.permissionModes.push(mode);
    record();
  };
  iterator.close = () => {
    observed.closeCalls += 1;
    record();
    void child;
  };
  return iterator;
}

/// Exercises trusted-project native option observation plus Skill, Bash, and
/// unadmitted-tool callback mediation through the shipped Node sidecar.
function trustedProjectSession(prompt, options, child) {
  async function admit(key, name, input) {
    const decision = await options.canUseTool(name, input);
    observed.admissions[key] = {
      behavior: decision.behavior,
      inputUnchanged:
        decision.behavior === "allow" &&
        JSON.stringify(decision.updatedInput) === JSON.stringify(input),
    };
    record();
  }

  async function* messages() {
    let first = true;
    for await (const message of prompt) {
      observed.firstInputConsumed = true;
      observed.queryInputCalls += 1;
      record();
      if (first) {
        first = false;
        yield initMessage(options);
      }
      void message;
      await admit("skill", "Skill", { skill: "offline-draft" });
      await admit("bashAllow", "Bash", {
        command: "echo verify",
        description: "run owned verifier",
      });
      await admit("bashDeny", "Bash", {
        command: "echo denied",
        description: "denied owned verifier",
      });
      await admit("taskUnadmitted", "Task", { prompt: "disallowed subagent" });
      yield {
        ...resultMessage(),
        session_id: options.resume ?? "session-1",
        parent_tool_use_id: null,
        uuid: `trusted-result-${observed.queryInputCalls}`,
      };
    }
  }

  const iterator = messages();
  iterator.accountInfo = async () => {
    observeControl("accountInfo");
    return accountInfo();
  };
  iterator.initializationResult = async () => {
    observeControl("initializationResult");
    return initializeResponse(options);
  };
  iterator.supportedModels = async () => {
    observeControl("supportedModels");
    return modelRows(options);
  };
  iterator.mcpServerStatus = async () => {
    observeControl("mcpServerStatus");
    return mcpStatusRows(options);
  };
  iterator.interrupt = async () => ({ received: true });
  iterator.setPermissionMode = async (mode) => {
    state.permissionMode = mode;
    observed.permissionModes.push(mode);
    record();
  };
  iterator.close = () => {
    observed.closeCalls += 1;
    record();
    void child;
  };
  return iterator;
}

/// A multi-turn editing session.
///
/// Each prompt message produces one write attempt against the leased cwd. The
/// file is created only when the write was admitted, so the filesystem itself
/// is the evidence that nothing ran unadmitted.
///
/// `acceptEdits` models the documented upstream behaviour: edits run without a
/// per-call decision while every other tool still goes through `canUseTool`.
/// That is upstream's stated contract, not a runtime observation made here.
function editingSession(prompt, options, child) {
  async function admit(name, input) {
    const decision = await options.canUseTool(name, input);
    observed.admissions[name] = decision;
    record();
    return decision.behavior === "allow" ? decision.updatedInput : null;
  }

  async function attemptWrite(index) {
    const input = {
      file_path: path.join(options.cwd, `turn-${index}.txt`),
      content: `turn ${index}\n`,
    };
    let admitted = input;
    if (state.permissionMode === "acceptEdits") {
      observed.writes.push({ turn: index, admitted: "skipped" });
    } else {
      admitted = await admit("Write", input);
      observed.writes.push({ turn: index, admitted: admitted === null ? "denied" : "allowed" });
    }
    record();
    if (admitted !== null) {
      writeFileSync(admitted.file_path, admitted.content);
    }
  }

  async function* messages() {
    // record flushes the SDK observations before the wire event that proves
    // the turn completed, so the Rust fixture can read them after turn_ended.
    let first = true;
    let index = 0;
    for await (const message of prompt) {
      if (first) {
        first = false;
        yield initMessage(options);
      }
      index += 1;
      void message;
      // A read is always mediated, whatever the mode, so the acceptEdits
      // narrowing is visible: edits skip admission, reads never do.
      await admit("Read", { file_path: path.join(options.cwd, "read-me.txt") });
      await attemptWrite(index);
      yield resultMessage();
    }
  }

  const iterator = messages();
  iterator.accountInfo = async () => {
    observeControl("accountInfo");
    return accountInfo();
  };
  iterator.initializationResult = async () => {
    observeControl("initializationResult");
    return initializeResponse(options);
  };
  iterator.supportedModels = async () => {
    observeControl("supportedModels");
    return modelRows(options);
  };
  iterator.mcpServerStatus = async () => {
    observeControl("mcpServerStatus");
    return mcpStatusRows(options);
  };
  iterator.interrupt = async () => ({ received: true });
  iterator.setPermissionMode = async (mode) => {
    state.permissionMode = mode;
    observed.permissionModes.push(mode);
    record();
  };
  iterator.close = () => {
    observed.closeCalls += 1;
    record();
    // Deliberately inert, exactly like the read-only path.
    void child;
  };
  return iterator;
}

// Card 146 faithful rows. The exact 0.3.293 `McpServerStatus` declaration
// (package/sdk.d.ts:1226) permits optional `serverInfo`, `error`, `config`,
// `scope`, `source`, and `tools` on every row, and the shipped
// `mcpServerStatus` query passes native `mcp_status` rows through unchanged.
// The fake therefore emits the declared optional fields on the legacy rows —
// with fixture-only marker values the sidecar must never project — instead of
// only `{name, status}`. The remaining scenarios keep the bounded axis
// honest: each distinct status drives the same declared metadata, and the
// undeclared-shape scenarios prove those rows stay fail-closed.
function mcpStatusRows(options) {
  const names = Object.keys(options.mcpServers ?? {});
  const scenarioStatus = {
    "mcp-required-fail": "failed",
    "mcp-optional-fail": "failed",
    "mcp-needs-auth": "needs-auth",
    "mcp-disabled": "disabled",
    "mcp-pending": "pending",
    "mcp-unknown-status": "fixture-future",
    "mcp-native-stdio-failed": "failed",
  };
  const status = scenarioStatus[SCENARIO] ?? "connected";
  const rows = names.map((name) => ({
    name,
    status,
    serverInfo: { name: `fixture-only-server-${name}`, version: "fixture-0.3.259" },
    error: `fixture-only failure detail for ${name}`,
    config: {
      type: "stdio",
      command: "/usr/bin/node",
      args: ["server.mjs"],
      url: "http://127.0.0.1:65000/fixture-only-mcp",
    },
    scope: "fixture-only-scope",
    source: "fixture-only-source",
    tools: [
      {
        name: "search",
        description: "fixture-only tool description",
        annotations: { readOnly: false, destructive: false, openWorld: false },
      },
    ],
  }));
  if (SCENARIO.startsWith("mcp-native-")) {
    rows.forEach((row) => {
      // Match the key set retained from the currentness originals before
      // applying the fixture's individual invalid-field controls.
      delete row.error;
      row.transport = SCENARIO === "mcp-native-http" ? "http" : "stdio";
      if (SCENARIO === "mcp-native-capabilities") row.capabilities = { experimental: {} };
      if (SCENARIO === "mcp-native-error-code") row.error_code = "fixture-only-native-error";
      if (SCENARIO === "mcp-native-unknown") row.unknown = "fixture-only-unknown";
    });
  } else if (SCENARIO === "mcp-undeclared-url") {
    rows.forEach((row) => {
      row.url = "http://127.0.0.1:65001/fixture-only-undeclared";
    });
  } else if (SCENARIO === "mcp-undeclared-headers") {
    rows.forEach((row) => {
      row.headers = { "x-fixture-token": "fixture-only-undeclared-token" };
    });
  } else if (SCENARIO === "mcp-count-mismatch") {
    rows.push({ name: "fixture-only-undeclared", status: "connected" });
  } else if (SCENARIO === "mcp-malformed-row") {
    return ["fixture-only-string-row"];
  } else if (SCENARIO === "mcp-foreign-name") {
    return [
      {
        name: "fixture-only-other",
        status: "connected",
        serverInfo: { name: "fixture-only-server-other", version: "fixture-0.3.259" },
        scope: "fixture-only-scope",
      },
    ];
  }
  return rows;
}

async function connectRegisteredCourier(server) {
  const courier = spawn(server.command, server.args, {
    env: server.env,
    stdio: ["pipe", "pipe", "inherit"],
  });
  const exited = new Promise((resolve) => {
    courier.once("error", () => resolve(false));
    courier.once("close", (code, signal) => resolve(code === 0 && signal === null));
  });
  const lines = createInterface({ input: courier.stdout })[Symbol.asyncIterator]();
  const send = (request) => courier.stdin.write(JSON.stringify({ jsonrpc: "2.0", ...request }) + "\n");
  async function request(id, method, params) {
    send({ id, method, params });
    const line = await lines.next();
    if (line.done) throw new Error("registered courier stopped before replying");
    const reply = JSON.parse(line.value);
    if (reply.id !== id || reply.error) throw new Error("registered courier request failed");
    return reply.result;
  }
  const initialized = await request(1, "initialize", { protocolVersion: "2025-11-25" });
  if (initialized.protocolVersion !== "2025-11-25") throw new Error("courier protocol mismatch");
  send({ method: "notifications/initialized" });
  return {
    request,
    close: () => courier.stdin.end(),
    exited,
  };
}

function mcpSession(prompt, options, child) {
  const registeredServer = "swallowtail-registered-tools";
  const activity = SCENARIO === "registered-activity";
  const registered = SCENARIO === "registered-resume" || activity;
  let connecting;
  let courier;
  let interrupted = false;
  async function admit(name, input) {
    const decision = await options.canUseTool(name, input);
    observed.admissions[name] = decision;
    if (decision.behavior === "allow") {
      observed.mcpHits.push(name);
    }
    record();
  }

  // One lookalike the SDK refuses itself, then one real registered call.
  // The tool messages carry private input and result text on purpose.
  async function* registeredActivity(turn) {
    const name = `mcp__${registeredServer}__desktop_reconcile`;
    const toolUse = (id, tool) => ({
      type: "assistant",
      message: {
        role: "assistant",
        content: [{ type: "tool_use", id, name: tool, input: { path: "owned-private-input" } }],
      },
    });
    const toolResult = (id, isError) => ({
      type: "user",
      message: {
        role: "user",
        content: [{ type: "tool_result", tool_use_id: id, is_error: isError, content: "owned-private-result" }],
      },
    });
    yield toolUse(`lookalike-${turn}`, `${name}_all`);
    const callId = turn >= 3 ? "owned-522-cancel" : `call-${turn}`;
    yield toolUse(callId, name);
    yield toolResult(`lookalike-${turn}`, true);
    const decision = await options.canUseTool(name, { path: "workspace/directory-1" });
    let failed = true;
    if (decision.behavior === "allow") {
      const result = await courier.request(turn + 1, "tools/call", {
        name: "desktop/reconcile",
        arguments: decision.updatedInput,
      });
      failed = result.isError === true;
    }
    yield toolResult(callId, failed);
  }

  async function* messages() {
    let first = true;
    let turn = 0;
    for await (const message of prompt) {
      if (first) {
        first = false;
        yield initMessage(options);
      }
      void message;
      turn += 1;
      if (activity) {
        yield* registeredActivity(turn);
      } else if (registered) {
        const name = `mcp__${registeredServer}__desktop_reconcile`;
        const input = { path: "workspace/directory-1" };
        const decision = await options.canUseTool(name, input);
        if (decision.behavior !== "allow") throw new Error("registered call was not allowed");
        observed.registeredResult = await courier.request(2, "tools/call", {
          name: "desktop/reconcile",
          arguments: decision.updatedInput,
        });
        record();
      } else {
        await admit("mcp__fixture__search", { query: "alpha" });
        await admit("mcp__fixture__echo", { text: "nope" });
      }
      // The paired #522 receipt retained this tool error and terminal shape.
      // Turn four presents the same provider facts without a host Stop.
      const abortedTools = activity && (interrupted || turn === 4);
      interrupted = false;
      yield abortedTools
        ? resultMessage({
            subtype: "error_during_execution", isError: true,
            terminalReason: "aborted_tools", error: "owned-private-error",
          })
        : resultMessage();
    }
    if (courier) {
      observed.registeredCourierExited = await courier.exited;
      record();
    }
  }

  const iterator = messages();
  iterator.accountInfo = async () => {
    observeControl("accountInfo");
    return accountInfo();
  };
  iterator.initializationResult = async () => {
    observeControl("initializationResult");
    return initializeResponse(options);
  };
  iterator.supportedModels = async () => {
    observeControl("supportedModels");
    return modelRows(options);
  };
  iterator.mcpServerStatus = async () => {
    observeControl("mcpServerStatus");
    if (registered) {
      connecting ??= connectRegisteredCourier(options.mcpServers[registeredServer]);
      courier = await connecting;
      return [{ name: registeredServer, status: "connected" }];
    }
    return mcpStatusRows(options);
  };
  iterator.interrupt = async () => {
    interrupted = true;
    return { received: true };
  };
  iterator.setPermissionMode = async (mode) => {
    state.permissionMode = mode;
    observed.permissionModes.push(mode);
    record();
  };
  iterator.close = () => {
    observed.closeCalls += 1;
    record();
    courier?.close();
    void child;
  };
  return iterator;
}
