import { sha256 } from "./claude-agent-sdk-trusted-boundary-projection.mjs";

export const TURN_APPROVAL_TOOL = "replace_approved";
export const TURN_READ_TOOL = "read_file";
export const TURN_LEASE = "fixture-lease";
export const TURN_DRAFT_FILE = "draft.txt";
export const TURN_DRAFT_SEED = "turn isolation seed\n";
export const TURN_DRAFT_TEXT = TURN_DRAFT_SEED + "first approved draft\n";
export const TURN_REVISION_TEXT = TURN_DRAFT_TEXT + "second approved revision\n";
export const TURN_APPROVAL_CAPACITY = 16;

export function canonicalJson(value) {
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(",")}]`;
  if (value && typeof value === "object") {
    return `{${Object.keys(value).sort().map((key) => `${JSON.stringify(key)}:${canonicalJson(value[key])}`).join(",")}}`;
  }
  return JSON.stringify(value);
}

const metaKey = "claudecode/toolUseId";
const inputKeys = ["lease", "file", "request", "text"];
const approvalLifetimeMs = 12_000;
const validId = (id) => typeof id === "string" && /^[a-zA-Z0-9_-]{1,128}$/.test(id);
const validSessionHash = (hash) => typeof hash === "string" && /^[a-f0-9]{64}$/.test(hash);
const validRequest = (value) => typeof value === "string" && /^[a-z0-9-]{1,32}$/.test(value);

function validInput(input, lease) {
  return Boolean(input) && typeof input === "object" && !Array.isArray(input)
    && Object.keys(input).length === inputKeys.length
    && inputKeys.every((key) => Object.hasOwn(input, key) && typeof input[key] === "string")
    && input.lease === lease
    && input.file === TURN_DRAFT_FILE
    && validRequest(input.request)
    && input.text.length <= 256;
}

// Per-generation host authority. Each generation gets its own private control
// channel and fresh stdio carrier; the server binds generation numbers locally
// rather than trusting client-supplied turn labels or preannounced hook IDs.
export function createTurnIsolationApprovals({ lease, snapshot, apply, record, waiting }) {
  const admissions = new Map();
  const revokedGenerations = new Set();
  let session;
  let nextGeneration = 1;
  let activeGeneration = null;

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

  function isLive(entry, expectedGeneration) {
    if (!activeGeneration || activeGeneration.revoked) return false;
    if (activeGeneration.generation !== expectedGeneration) return false;
    if (!entry || entry.generation !== expectedGeneration || entry.state !== "admitted") return false;
    if (performance.now() < entry.expiresAt) return true;
    settle(entry, "revoked", "approval_expired");
    return false;
  }

  function openGeneration({ generation, expectedSession = null }) {
    if (activeGeneration !== null) return "predecessor_active";
    if (generation !== nextGeneration) return "invalid_generation";
    if (expectedSession !== null) {
      if (!validSessionHash(expectedSession)) return "wrong_session";
      if (session !== undefined && session !== expectedSession) return "wrong_session";
      session = expectedSession;
    }
    nextGeneration += 1;
    activeGeneration = { generation, revoked: false };
    record("generation-opened", { generation, session: session ?? null });
    return "opened";
  }

  function revokeGeneration({ generation, reason = "terminal" }) {
    if (!activeGeneration || activeGeneration.generation !== generation) {
      return "wrong_generation";
    }
    activeGeneration.revoked = true;
    revokedGenerations.add(generation);
    activeGeneration = null;
    record("generation-revoked", { generation, reason });
    for (const entry of admissions.values()) {
      if (entry.generation === generation && entry.state === "admitted") {
        settle(entry, "revoked", reason);
      }
    }
    return "revoked";
  }

  function control(boundGeneration, { command, scope, args }) {
    if (revokedGenerations.has(boundGeneration)
        || !activeGeneration
        || activeGeneration.generation !== boundGeneration) {
      return "generation_revoked";
    }
    if (command === "bind-session") {
      if (!validSessionHash(scope?.session)) return "wrong_session";
      if (session !== undefined && session !== scope.session) return "wrong_session";
      session = scope.session;
      record("session-bound", { generation: boundGeneration, session });
      return "bound";
    }
    if (command === "admit") {
      if (session === undefined || scope?.session !== session) return "wrong_session";
      if (!validId(scope?.hookId)) return "invalid_input";
      if (admissions.has(scope.hookId)) return "duplicate_hook_id";
      if (admissions.size >= TURN_APPROVAL_CAPACITY) return "admission_table_full";
      if (scope.tool !== TURN_APPROVAL_TOOL || !validInput(args, lease)) return "invalid_input";
      let before;
      try {
        before = snapshot();
      } catch (error) {
        return error?.message === "root changed" ? "root_changed" : "target_changed";
      }
      const entry = {
        session,
        generation: boundGeneration,
        lease,
        tool: TURN_APPROVAL_TOOL,
        hookId: scope.hookId,
        inputDigest: sha256(canonicalJson(args)),
        snapshotDigest: sha256(canonicalJson(before)),
        state: "admitted",
        expiresAt: performance.now() + approvalLifetimeMs,
      };
      // Session-lifetime tombstone prevents cross-generation replay even after expiry.
      entry.timer = setTimeout(
        () => settle(entry, "revoked", "approval_expired"),
        approvalLifetimeMs,
      ).unref();
      admissions.set(entry.hookId, entry);
      record("hook-admitted", {
        generation: boundGeneration,
        hookId: entry.hookId,
        inputDigest: entry.inputDigest,
      });
      return "admitted";
    }
    if (command !== "allow" && command !== "deny") return "invalid_command";
    const entry = admissions.get(scope?.hookId);
    if (!isLive(entry, boundGeneration) || !entry.call
        || canonicalJson(scope) !== canonicalJson(entry.call.scope)) {
      return "stale_decision";
    }
    if (command === "deny") {
      record("decision", { ...scope, approved: false });
      settle(entry, "revoked", "host_denied");
      return "denied";
    }
    // Consume authority before snapshot recheck, atomic write, and stdio reply.
    const call = settle(entry, "consumed");
    record("decision", { ...scope, approved: true });
    let current;
    try {
      current = snapshot();
    } catch (error) {
      const reason = error?.message === "root changed" ? "root_changed" : "target_changed";
      call.refuse(reason);
      return reason;
    }
    if (sha256(canonicalJson(current)) !== entry.snapshotDigest) {
      call.refuse("target_changed");
      return "target_changed";
    }
    try {
      apply(call.args.text);
    } catch (error) {
      const reason = error?.message === "root changed" ? "root_changed" : "target_changed";
      call.refuse(reason);
      return reason;
    }
    record("effect", { rpcId: scope.rpcId, generation: boundGeneration, hookId: entry.hookId });
    call.finish({ text: call.args.text });
    return "applied";
  }

  function dispatch(carrierGeneration, { id, params }, signal, send) {
    const args = params?.arguments;
    const meta = params?._meta;
    const hookId = meta?.[metaKey];
    const refuse = (reason) => {
      record("refusal", {
        generation: carrierGeneration,
        rpcId: id,
        hookId: validId(hookId) ? hookId : null,
        reason,
      });
      send({ reason }, true);
    };
    if (revokedGenerations.has(carrierGeneration)
        || !activeGeneration
        || activeGeneration.generation !== carrierGeneration) {
      return refuse("generation_revoked");
    }
    if (!validId(hookId)) return refuse("missing_carrier_identity");
    if (Object.keys(meta).some((key) => key !== metaKey && key !== "progressToken")) {
      return refuse("conflicting_carrier_metadata");
    }
    const entry = admissions.get(hookId);
    if (!entry) return refuse("unregistered_call");
    if (entry.state === "consumed") return refuse("replay_call");
    if (entry.generation !== carrierGeneration) return refuse("cross_generation_call");
    if (!isLive(entry, carrierGeneration)) return refuse("revoked_call");
    if (entry.call) return refuse("replay_call");
    if (!validInput(args, lease) || sha256(canonicalJson(args)) !== entry.inputDigest) {
      return refuse("conflicting_input");
    }
    if (signal.aborted) return refuse("cancelled");
    const scope = {
      session,
      generation: carrierGeneration,
      lease,
      tool: TURN_APPROVAL_TOOL,
      hookId,
      rpcId: id,
      inputDigest: entry.inputDigest,
      snapshotDigest: entry.snapshotDigest,
    };
    const cancel = () => settle(entry, "revoked", "cancelled");
    entry.call = { scope, args, signal, cancel, refuse, finish: send };
    signal.addEventListener("abort", cancel, { once: true });
    record("awaiting-decision", scope);
    waiting(carrierGeneration, scope);
  }

  return { openGeneration, revokeGeneration, control, dispatch };
}
