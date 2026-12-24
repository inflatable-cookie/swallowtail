import { sha256 } from "./claude-agent-sdk-trusted-boundary-projection.mjs";

export const PROVENANCE_APPROVAL_TOOL = "replace_approved";
export const PROVENANCE_READ_TOOL = "read_file";
export const PROVENANCE_LEASE = "fixture-lease";
export const PROVENANCE_DRAFT_FILE = "draft.txt";
export const PROVENANCE_ADVERSE_FILE = "adverse.txt";
export const PROVENANCE_DRAFT_SEED = "continuing query seed\n";
export const PROVENANCE_APPLIED_TEXT = "continuing query seed\napplied proposal text\n";
export const PROVENANCE_APPROVAL_CAPACITY = 16;

export function canonicalJson(value) {
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(",")}]`;
  if (value && typeof value === "object") {
    return `{${Object.keys(value).sort().map((key) => `${JSON.stringify(key)}:${canonicalJson(value[key])}`).join(",")}}`;
  }
  return JSON.stringify(value);
}

export function findPromptUuidPaths(value, promptHashes, prefix = "", depth = 0, out = []) {
  if (depth > 8 || value === null || value === undefined || !promptHashes) return out;
  if (typeof value === "string") {
    if (value.length >= 16 && value.length <= 128) {
      const digest = sha256(value);
      for (const [label, expected] of Object.entries(promptHashes)) {
        if (digest === expected) out.push({ path: prefix || "$", matchedPrompt: label });
      }
    }
    return out;
  }
  if (Array.isArray(value)) {
    for (let i = 0; i < value.length; i += 1) {
      findPromptUuidPaths(value[i], promptHashes, `${prefix}[${i}]`, depth + 1, out);
    }
    return out;
  }
  if (typeof value === "object") {
    for (const key of Object.keys(value).sort()) {
      const next = prefix ? `${prefix}.${key}` : key;
      findPromptUuidPaths(value[key], promptHashes, next, depth + 1, out);
    }
  }
  return out;
}

const metaKey = "claudecode/toolUseId";
const inputKeys = ["lease", "file", "request", "text"];
const approvalLifetimeMs = 12_000;
const validId = (id) => typeof id === "string" && /^[a-zA-Z0-9_-]{1,128}$/.test(id);
const validUuid = (value) => typeof value === "string"
  && /^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i.test(value);
const validSessionHash = (hash) => typeof hash === "string" && /^[a-f0-9]{64}$/.test(hash);
const validRequest = (value) => typeof value === "string" && /^[a-z0-9-]{1,32}$/.test(value);

function validInput(input, lease, allowedFiles) {
  return Boolean(input) && typeof input === "object" && !Array.isArray(input)
    && Object.keys(input).length === inputKeys.length
    && inputKeys.every((key) => Object.hasOwn(input, key) && typeof input[key] === "string")
    && input.lease === lease
    && allowedFiles.includes(input.file)
    && validRequest(input.request)
    && input.text.length <= 256;
}

// Host admission table keyed strictly by host-supplied promptUuid rather than
// active-turn lookup, arrival order, or preannounced tool IDs. A UUID echo
// alone is never authority: admission requires a live, non-revoked host prompt
// record, a fresh session-unique hookId, strict schema/snapshot binding, and
// explicit one-use host approval on the exact pending scope.
export function createPromptProvenanceApprovals({
  lease,
  allowedFiles = [PROVENANCE_DRAFT_FILE, PROVENANCE_ADVERSE_FILE],
  snapshot,
  apply,
  record,
  waiting,
}) {
  const prompts = new Map();
  const admissions = new Map();
  let session;
  let nextGeneration = 1;

  function settle(entry, state, reason) {
    clearTimeout(entry.timer);
    entry.state = state;
    const call = entry.call;
    entry.call = undefined;
    if (!call) return undefined;
    call.signal.removeEventListener("abort", call.cancel);
    if (reason) call.refuse(reason);
    return call;
  }

  function isLive(entry) {
    if (!entry || entry.state !== "admitted") return false;
    const prompt = prompts.get(entry.promptUuid);
    if (!prompt || prompt.revoked) return false;
    if (performance.now() < entry.expiresAt) return true;
    settle(entry, "revoked", "approval_expired");
    return false;
  }

  function openPrompt({ promptUuid, expectedSession = null }) {
    if (!validUuid(promptUuid)) return "invalid_prompt_uuid";
    if (prompts.has(promptUuid)) return "duplicate_prompt_uuid";
    for (const existing of prompts.values()) {
      if (!existing.revoked) return "predecessor_active";
    }
    if (expectedSession !== null) {
      if (!validSessionHash(expectedSession)) return "wrong_session";
      if (session !== undefined && session !== expectedSession) return "wrong_session";
      session = expectedSession;
    }
    const generation = nextGeneration;
    nextGeneration += 1;
    prompts.set(promptUuid, {
      promptUuid,
      promptUuidHash: sha256(promptUuid),
      generation,
      revoked: false,
      revokeReason: null,
    });
    record("prompt-opened", {
      generation,
      promptUuidHash: sha256(promptUuid),
      session: session ?? null,
    });
    return "opened";
  }

  function bindSession({ session: sessionHash }) {
    if (!validSessionHash(sessionHash)) return "wrong_session";
    if (session !== undefined && session !== sessionHash) return "wrong_session";
    session = sessionHash;
    record("session-bound", { session });
    return "bound";
  }

  function revokePrompt({ promptUuid, reason = "terminal" }) {
    if (!validUuid(promptUuid)) return "invalid_prompt_uuid";
    if (!["terminal", "interrupted"].includes(reason)) return "invalid_reason";
    const prompt = prompts.get(promptUuid);
    if (!prompt) return "unknown_prompt_uuid";
    if (prompt.revoked) return "already_revoked";
    prompt.revoked = true;
    prompt.revokeReason = reason;
    record("prompt-revoked", {
      generation: prompt.generation,
      promptUuidHash: prompt.promptUuidHash,
      reason,
    });
    for (const entry of admissions.values()) {
      if (entry.promptUuid === promptUuid && entry.state === "admitted") {
        settle(entry, "revoked", reason);
      }
    }
    return "revoked";
  }

  function control({ command, scope, args }) {
    if (command === "open-prompt") return openPrompt(scope ?? {});
    if (command === "bind-session") return bindSession(scope ?? {});
    if (command === "revoke-prompt") return revokePrompt(scope ?? {});

    if (command === "admit" || command === "inspect-hook") {
      if (session === undefined || scope?.session !== session) return "wrong_session";
      if (scope?.promptUuid === undefined || scope?.promptUuid === null || scope?.promptUuid === "") {
        record("admit-refused", {
          reason: "missing_prompt_provenance",
          hookId: validId(scope?.hookId) ? scope.hookId : null,
        });
        return "missing_prompt_provenance";
      }
      if (!validUuid(scope.promptUuid)) {
        record("admit-refused", {
          reason: "invalid_prompt_uuid",
          hookId: validId(scope?.hookId) ? scope.hookId : null,
        });
        return "invalid_prompt_uuid";
      }
      // Strict lookup by promptUuid only: never fall back to current active
      // prompt or arrival order.
      const prompt = prompts.get(scope.promptUuid);
      if (!prompt) {
        record("admit-refused", {
          reason: "unknown_prompt_uuid",
          promptUuidHash: sha256(scope.promptUuid),
          hookId: validId(scope?.hookId) ? scope.hookId : null,
        });
        return "unknown_prompt_uuid";
      }
      if (prompt.revoked) {
        record("admit-refused", {
          reason: "prompt_revoked",
          generation: prompt.generation,
          promptUuidHash: prompt.promptUuidHash,
          revokeReason: prompt.revokeReason,
          hookId: validId(scope?.hookId) ? scope.hookId : null,
        });
        return "prompt_revoked";
      }
      if (!validId(scope?.hookId)) return "invalid_input";
      if (admissions.has(scope.hookId)) {
        record("admit-refused", {
          reason: "duplicate_hook_id",
          generation: prompt.generation,
          promptUuidHash: prompt.promptUuidHash,
          hookId: scope.hookId,
        });
        return "duplicate_hook_id";
      }
      if (admissions.size >= PROVENANCE_APPROVAL_CAPACITY) return "admission_table_full";
      if (scope.tool !== PROVENANCE_APPROVAL_TOOL || !validInput(args, lease, allowedFiles)) {
        return "invalid_input";
      }
      // The observer uses the original refusal checks without creating an admission.
      if (command === "inspect-hook") return "inspection_only";
      let before;
      try {
        before = snapshot(args.file);
      } catch (error) {
        return error?.message === "root changed" ? "root_changed" : "target_changed";
      }
      const entry = {
        session,
        promptUuid: prompt.promptUuid,
        promptUuidHash: prompt.promptUuidHash,
        generation: prompt.generation,
        lease,
        file: args.file,
        tool: PROVENANCE_APPROVAL_TOOL,
        hookId: scope.hookId,
        inputDigest: sha256(canonicalJson(args)),
        snapshotDigest: sha256(canonicalJson(before)),
        state: "admitted",
        expiresAt: performance.now() + approvalLifetimeMs,
      };
      // Retain hookId as a session-lifetime tombstone even after expiry or revocation.
      entry.timer = setTimeout(() => settle(entry, "revoked", "approval_expired"), approvalLifetimeMs).unref();
      admissions.set(entry.hookId, entry);
      record("hook-admitted", {
        generation: entry.generation,
        promptUuidHash: entry.promptUuidHash,
        hookId: entry.hookId,
        file: entry.file,
        inputDigest: entry.inputDigest,
      });
      return "admitted";
    }

    if (command !== "allow" && command !== "deny") return "invalid_command";
    const entry = admissions.get(scope?.hookId);
    if (!isLive(entry) || !entry.call || canonicalJson(scope) !== canonicalJson(entry.call.scope)) {
      record("decision-refused", {
        reason: "stale_decision",
        hookId: validId(scope?.hookId) ? scope.hookId : null,
      });
      return "stale_decision";
    }
    if (command === "deny") {
      record("decision", { ...scope, approved: false });
      settle(entry, "revoked", "host_denied");
      return "denied";
    }
    // Consume synchronously before rechecking snapshot, writing effect, and
    // replying on stdio so revocation cannot interleave them.
    const call = settle(entry, "consumed");
    record("decision", { ...scope, approved: true });
    try {
      if (sha256(canonicalJson(snapshot(entry.file))) !== entry.snapshotDigest) {
        call.refuse("target_changed");
        return "target_changed";
      }
      apply(entry.file, call.args.text);
    } catch (error) {
      const reason = error?.message === "root changed" ? "root_changed" : "target_changed";
      call.refuse(reason);
      return reason;
    }
    record("effect", {
      rpcId: scope.rpcId,
      generation: entry.generation,
      promptUuidHash: entry.promptUuidHash,
      hookId: entry.hookId,
      file: entry.file,
    });
    call.finish({ text: call.args.text });
    return "applied";
  }

  function dispatch({ id, params }, signal, send) {
    const { arguments: args, _meta: meta } = params ?? {};
    const hookId = meta?.[metaKey];
    const refuse = (reason) => {
      record("refusal", {
        rpcId: id,
        hookId: validId(hookId) ? hookId : null,
        reason,
      });
      send({ reason }, true);
    };
    if (!validId(hookId)) return refuse("missing_carrier_identity");
    if (!meta || typeof meta !== "object"
        || Object.keys(meta).some((key) => key !== metaKey && key !== "progressToken")) {
      return refuse("conflicting_carrier_metadata");
    }
    const entry = admissions.get(hookId);
    if (!entry) return refuse("unregistered_call");
    if (entry.state === "consumed") return refuse("replay_call");
    if (!isLive(entry)) return refuse("revoked_call");
    if (entry.call) return refuse("replay_call");
    if (!validInput(args, lease, allowedFiles) || sha256(canonicalJson(args)) !== entry.inputDigest) {
      return refuse("conflicting_input");
    }
    if (signal.aborted) return refuse("cancelled");
    const scope = {
      session: entry.session,
      promptUuidHash: entry.promptUuidHash,
      generation: entry.generation,
      lease,
      file: entry.file,
      tool: PROVENANCE_APPROVAL_TOOL,
      hookId,
      rpcId: id,
      inputDigest: entry.inputDigest,
      snapshotDigest: entry.snapshotDigest,
    };
    const cancel = () => settle(entry, "revoked", "cancelled");
    entry.call = { scope, args, signal, cancel, refuse, finish: send };
    signal.addEventListener("abort", cancel, { once: true });
    record("awaiting-decision", scope);
    waiting(scope);
    return undefined;
  }

  function revokeAll(reason = "shutdown") {
    for (const prompt of prompts.values()) {
      if (!prompt.revoked) {
        prompt.revoked = true;
        prompt.revokeReason = reason;
      }
    }
    for (const entry of admissions.values()) {
      if (entry.state === "admitted") {
        settle(entry, "revoked", reason);
      }
    }
  }

  return { control, dispatch, revokeAll };
}
