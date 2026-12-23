import { sha256 } from "./claude-agent-sdk-trusted-boundary-projection.mjs";

export const APPROVAL_TOOL = "replace_approved";
export const APPROVAL_FILE = "approval.txt";
export const APPROVAL_SEED = "approval seed\n";
export const APPROVAL_INPUT = Object.freeze({
  lease: "fixture-lease", file: APPROVAL_FILE, request: "bound-edit", text: "approved once\n",
});
export const APPROVAL_IDS = ["lease-bound-first", "lease-bound-second"];
export const APPROVAL_CAPACITY = 16;

export function canonicalJson(value) {
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(",")}]`;
  if (value && typeof value === "object") {
    return `{${Object.keys(value).sort().map((key) => `${JSON.stringify(key)}:${canonicalJson(value[key])}`).join(",")}}`;
  }
  return JSON.stringify(value);
}

const metaKey = "claudecode/toolUseId";
const inputKeys = Object.keys(APPROVAL_INPUT);
const approvalLifetimeMs = 12_000;
const validId = (id) => typeof id === "string" && /^[a-zA-Z0-9_-]{1,128}$/.test(id);
function validInput(input, lease) {
  return input && Object.keys(input).length === inputKeys.length
    && inputKeys.every((key) => Object.hasOwn(input, key) && typeof input[key] === "string")
    && input.lease === lease && input.file === APPROVAL_FILE
    && input.request === APPROVAL_INPUT.request && input.text.length <= 256;
}

// Only the driver holds the inherited IPC channel. The stdio side may select
// an existing admission by its echo; it cannot register, approve or end turns.
export function createLeaseApprovals({ lease, snapshot, apply, record, waiting }) {
  const admissions = new Map();
  let session;
  let generation = 0;
  let turn;

  function settle(entry, state, reason) {
    clearTimeout(entry.timer);
    entry.state = state;
    const call = entry.call;
    entry.call = undefined;
    if (!call) return;
    call.signal.removeEventListener("abort", call.cancel);
    if (reason) call.refuse(reason);
    return call;
  }

  function end(reason) {
    if (!turn) return;
    const entry = admissions.get(turn.hookId);
    record("turn-revoked", { generation, reason });
    turn = undefined;
    if (entry?.generation === generation && entry.state === "admitted") {
      settle(entry, "revoked", reason);
    }
  }

  function live(entry) {
    if (!turn || entry?.generation !== generation || entry.state !== "admitted") return false;
    if (performance.now() < entry.expiresAt) return true;
    settle(entry, "revoked", "approval_expired");
    return false;
  }

  function control({ command, scope, args }) {
    if (command === "begin") {
      if (turn || !validId(scope.hookId) || !validId(scope.session)
          || (session !== undefined && session !== scope.session)
          || scope.generation !== generation + 1) return "wrong_turn";
      ({ session, generation } = scope);
      turn = { session, generation, hookId: scope.hookId };
      return "begun";
    }
    if (command === "end") {
      if (!turn || scope.session !== session || scope.generation !== generation) return "wrong_turn";
      if (!["terminal", "interrupted"].includes(scope.reason)) return "wrong_turn";
      end(scope.reason);
      return "revoked";
    }
    if (command === "admit") {
      if (scope.session !== session) return "wrong_session";
      if (admissions.has(scope.hookId)) return "duplicate_hook_id";
      if (!turn || scope.generation !== generation || scope.hookId !== turn.hookId) return "wrong_turn";
      if (admissions.size >= APPROVAL_CAPACITY) return "admission_table_full";
      if (scope.tool !== APPROVAL_TOOL || !validInput(args, lease)) return "invalid_input";
      const entry = {
        ...turn, lease, tool: APPROVAL_TOOL, inputDigest: sha256(canonicalJson(args)),
        snapshotDigest: sha256(canonicalJson(snapshot())), state: "admitted",
        expiresAt: performance.now() + approvalLifetimeMs,
      };
      // Keep the ID as a session-lifetime tombstone, including on expiry.
      entry.timer = setTimeout(() => settle(entry, "revoked", "approval_expired"), approvalLifetimeMs).unref();
      admissions.set(entry.hookId, entry);
      record("hook-admitted", { generation, hookId: entry.hookId, inputDigest: entry.inputDigest });
      return "admitted";
    }
    if (command !== "allow" && command !== "deny") return "invalid_command";
    const entry = admissions.get(scope.hookId);
    if (!live(entry) || !entry.call
        || canonicalJson(scope) !== canonicalJson(entry.call.scope)) return "stale_decision";
    if (command === "deny") {
      record("decision", { ...scope, approved: false });
      settle(entry, "revoked", "host_denied");
      return "denied";
    }
    // Burn before effect. Decision, snapshot recheck, effect and stdio reply
    // are synchronous in this host, so revocation cannot interleave them.
    const call = settle(entry, "consumed");
    record("decision", { ...scope, approved: true });
    try {
      if (sha256(canonicalJson(snapshot())) !== entry.snapshotDigest) {
        call.refuse("target_changed");
        return "target_changed";
      }
      apply(call.args.text);
    } catch {
      call.refuse("target_changed");
      return "target_changed";
    }
    record("effect", { rpcId: scope.rpcId, generation, hookId: entry.hookId });
    call.finish({ text: call.args.text });
    return "applied";
  }

  function dispatch({ id, params }, signal, send) {
    const { arguments: args, _meta: meta } = params;
    const hookId = meta?.[metaKey];
    const refuse = (reason) => {
      record("refusal", { rpcId: id, hookId: validId(hookId) ? hookId : null, reason });
      send({ reason }, true);
    };
    if (!validId(hookId)) return refuse("missing_carrier_identity");
    if (Object.keys(meta).some((key) => key !== metaKey && key !== "progressToken")) {
      return refuse("conflicting_carrier_metadata");
    }
    const entry = admissions.get(hookId);
    if (!entry) return refuse("unregistered_call");
    if (entry.state === "consumed") return refuse("replay_call");
    if (!live(entry)) return refuse("revoked_call");
    if (entry.call) return refuse("replay_call");
    if (!validInput(args, lease) || sha256(canonicalJson(args)) !== entry.inputDigest) {
      return refuse("conflicting_input");
    }
    if (signal.aborted) return refuse("cancelled");
    const scope = {
      session, generation, lease, tool: APPROVAL_TOOL, hookId, rpcId: id,
      inputDigest: entry.inputDigest, snapshotDigest: entry.snapshotDigest,
    };
    const cancel = () => settle(entry, "revoked", "cancelled");
    entry.call = { scope, args, signal, cancel, refuse, finish: send };
    signal.addEventListener("abort", cancel, { once: true });
    record("awaiting-decision", scope);
    waiting(scope);
  }

  return { control, dispatch, end };
}
