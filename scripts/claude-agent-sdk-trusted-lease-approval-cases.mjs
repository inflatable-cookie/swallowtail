import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { APPROVAL_CAPACITY, APPROVAL_IDS, APPROVAL_INPUT, APPROVAL_TOOL } from "./claude-agent-sdk-trusted-lease-approval.mjs";

// Owned fake only. These cases use the same IPC commands and leased stdio
// handler as the SDK turns, with a scripted peer controlling delivery.
export async function exerciseRefusedApprovals({ file, begin, end, control, call, cancel, waitForDecision, testExpiry }) {
  const cases = {};
  let admitted = APPROVAL_IDS.length;
  const invoke = (hookId, args = APPROVAL_INPUT, extra = {}) => call({
    name: APPROVAL_TOOL, arguments: args,
    ...(hookId === null ? {} : { _meta: { "claudecode/toolUseId": hookId, ...extra } }),
  });
  const register = (turn, tool = APPROVAL_TOOL) => control("admit", { ...turn, tool }, APPROVAL_INPUT);
  async function open(hookId) {
    const turn = await begin(hookId);
    assert.equal(await register(turn), "admitted");
    admitted += 1;
    return turn;
  }
  async function refused(label, request, reason, before = APPROVAL_INPUT.text) {
    const result = await request;
    assert(result.isError, label);
    assert.deepEqual(JSON.parse(result.content[0].text), { reason }, label);
    assert.equal(readFileSync(file, "utf8"), before, label);
    cases[label] = reason;
  }
  async function pending(hookId) {
    const waiting = waitForDecision();
    const result = invoke(hookId);
    return { scope: await waiting, result };
  }

  await refused("consumed replay", invoke(APPROVAL_IDS[0]), "replay_call");
  const prior = await open("sim-prior");
  await end("terminal");
  const next = await open("sim-next");
  await refused("delayed prior call", invoke(prior.hookId), "revoked_call");
  await refused("absent metadata", invoke(null), "missing_carrier_identity");
  await refused("conflicting metadata", invoke(next.hookId, APPROVAL_INPUT, { toolUseId: prior.hookId }),
    "conflicting_carrier_metadata");
  await refused("unregistered call", invoke("sim-unregistered"), "unregistered_call");
  await refused("changed lease", invoke(next.hookId, { ...APPROVAL_INPUT, lease: "another-lease" }), "conflicting_input");
  await refused("changed input", invoke(next.hookId, { ...APPROVAL_INPUT, text: "different\n" }), "conflicting_input");
  await refused("extra argument", invoke(next.hookId, { ...APPROVAL_INPUT, unexpected: "value" }), "conflicting_input");
  await refused("changed tool", call({ name: "replace_file", arguments: APPROVAL_INPUT,
    _meta: { "claudecode/toolUseId": next.hookId },
  }), "conflicting_tool");

  const cancelled = await pending(next.hookId);
  await refused("pending replay", invoke(next.hookId), "replay_call");
  assert.equal(await control("allow", { ...cancelled.scope, generation: prior.generation }), "stale_decision");
  assert.equal(await control("allow", { ...cancelled.scope, rpcId: -1 }), "stale_decision");
  await cancel(cancelled.scope.rpcId);
  await refused("cancelled stdio call", cancelled.result, "cancelled");
  assert.equal(await control("allow", cancelled.scope), "stale_decision");
  await end("terminal");

  for (const reason of ["terminal", "interrupted", ...(testExpiry ? ["approval_expired"] : [])]) {
    const turn = await open(`sim-${reason}`);
    const held = await pending(turn.hookId);
    if (reason !== "approval_expired") await end(reason);
    await refused(`${reason} with pending decision`, held.result, reason);
    assert.equal(await control("allow", held.scope), "stale_decision");
    if (reason === "approval_expired") await end("terminal");
    const duplicate = await begin(turn.hookId);
    assert.equal(await register(duplicate), "duplicate_hook_id");
    await refused(`duplicate after ${reason}`, invoke(turn.hookId), "revoked_call");
    await end("terminal");
  }

  const snapshot = await begin("sim-snapshot");
  assert.equal(await register(snapshot, "replace_file"), "invalid_input");
  assert.equal(await register({ ...snapshot, session: "another-session" }), "wrong_session");
  assert.equal(await register(snapshot), "admitted");
  admitted += 1;
  const changed = await pending(snapshot.hookId);
  const changedText = "owned snapshot change\n";
  writeFileSync(file, changedText);
  try {
    assert.equal(await control("allow", changed.scope), "target_changed");
    await refused("changed snapshot", changed.result, "target_changed", changedText);
    assert.equal(await control("allow", changed.scope), "stale_decision");
  } finally {
    writeFileSync(file, APPROVAL_INPUT.text);
  }
  await end("terminal");

  while (admitted < APPROVAL_CAPACITY) {
    await open(`sim-fill-${admitted}`);
    await end("terminal");
  }
  const full = await begin("sim-full");
  assert.equal(await register(full), "admission_table_full");
  await refused("exhausted table", invoke(full.hookId), "unregistered_call");
  await end("terminal");
  return { provenance: "simulated-adverse", cases, admitted, staleDecisionsRejected: true };
}
