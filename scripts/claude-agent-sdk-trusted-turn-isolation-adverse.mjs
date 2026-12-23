// Owned-fake simulated adversarial cases for per-generation turn isolation.
// Kept strictly separate from original native observations (provenance: "simulated-adverse").
import assert from "node:assert/strict";
import { once } from "node:events";
import { mkdirSync, readFileSync, renameSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { connect } from "node:net";
import { createInterface } from "node:readline";
import {
  TURN_APPROVAL_CAPACITY, TURN_APPROVAL_TOOL, TURN_DRAFT_FILE, TURN_LEASE, TURN_REVISION_TEXT,
} from "./claude-agent-sdk-trusted-turn-isolation-approval.mjs";

function connectStdioClient(port) {
  const socket = connect(port, "127.0.0.1");
  const pending = new Map();
  let nextId = 0;
  let closed = false;
  const reader = createInterface({ input: socket });
  reader.on("line", (line) => {
    if (!line.trim()) return;
    const response = JSON.parse(line);
    const entry = pending.get(response.id);
    if (!entry) return;
    pending.delete(response.id);
    if (response.error) entry.reject(new Error(response.error.message));
    else entry.resolve(response.result);
  });
  socket.on("close", () => {
    closed = true;
    reader.close();
    for (const entry of pending.values()) entry.reject(new Error("stdio_closed"));
    pending.clear();
  });
  socket.on("error", () => {});

  const send = (payload) => socket.write(JSON.stringify({ jsonrpc: "2.0", ...payload }) + "\n");
  const rpc = (method, params) => {
    const id = ++nextId;
    const deferred = Promise.withResolvers();
    pending.set(id, deferred);
    send({ id, method, params });
    return deferred.promise;
  };
  const cancel = async (requestId) => {
    send({ method: "notifications/cancelled", params: { requestId } });
    assert.deepEqual(await rpc("ping"), {});
  };
  return {
    socket,
    ready: once(socket, "connect"),
    isClosed: () => closed,
    close: () => {
      if (!socket.destroyed) socket.destroy();
    },
    call: (params) => rpc("tools/call", params),
    cancel,
    initialize: () => rpc("initialize", { protocolVersion: "2025-11-25" }),
  };
}

export async function exerciseTurnIsolationAdverse({
  project,
  outside,
  draftFile,
  sessionHash,
  firstGenHookId,
  startGeneration,
  admittedCount,
  openRawGeneration,
  revokeRawGeneration,
  connectControl,
}) {
  const cases = {};
  let generation = startGeneration;
  let admitted = admittedCount;
  const baseInput = {
    lease: TURN_LEASE,
    file: TURN_DRAFT_FILE,
    request: "sim-edit",
    text: "discard simulated\n",
  };

  async function openHarness() {
    const gen = generation++;
    const opened = await openRawGeneration(gen, sessionHash);
    assert.equal(opened.verdict, "opened");
    const control = await connectControl(opened.controlPort);
    const stdio = connectStdioClient(opened.stdioPort);
    await stdio.ready;
    await stdio.initialize();
    const invoke = (hookId, args = baseInput, extraMeta = {}) => stdio.call({
      name: TURN_APPROVAL_TOOL,
      arguments: args,
      ...(hookId === null ? {} : { _meta: { "claudecode/toolUseId": hookId, ...extraMeta } }),
    });
    const admit = async (hookId, args = baseInput, tool = TURN_APPROVAL_TOOL, session = sessionHash) => {
      const verdict = await control.send("admit", { session, hookId, tool }, args);
      if (verdict === "admitted") admitted += 1;
      return verdict;
    };
    const close = async (reason = "terminal") => {
      const revoked = await revokeRawGeneration(gen, reason);
      assert.equal(revoked.verdict, "revoked");
      control.close();
      stdio.close();
    };
    return { gen, control, stdio, invoke, admit, close };
  }

  async function assertRefused(label, promise, expectedReason, expectedText = TURN_REVISION_TEXT) {
    const result = await promise;
    assert(result.isError, `${label}: expected error`);
    assert.deepEqual(JSON.parse(result.content[0].text), { reason: expectedReason }, label);
    assert.equal(readFileSync(draftFile, "utf8"), expectedText, `${label}: file unchanged`);
    cases[label] = expectedReason;
  }

  // 1. Predecessor-active guard: cannot open a successor before revoking current generation.
  const prior = await openHarness();
  assert.equal((await openRawGeneration(generation, sessionHash)).verdict, "predecessor_active");
  cases["predecessor-active"] = "predecessor_active";

  // 2. Admit an unconsumed ID in prior generation, then revoke prior while keeping
  // a reference to its stdio client to verify stale traffic fails closed.
  assert.equal(await prior.admit("sim-prior-unconsumed"), "admitted");
  const staleClose = once(prior.stdio.socket, "close");
  assert.equal((await revokeRawGeneration(prior.gen, "terminal")).verdict, "revoked");
  await staleClose;
  assert(prior.stdio.isClosed(), "stale stdio socket destroyed on revocation");
  cases["stale-stdio-destroyed"] = "closed_on_revocation";
  prior.control.close();

  // 3. Under successor generation, exercise cross-generation replay, metadata,
  // schema, cancellation, and stale decision checks.
  const next = await openHarness();
  await assertRefused("cross-gen-consumed-replay", next.invoke(firstGenHookId), "replay_call");
  await assertRefused("cross-gen-revoked-call", next.invoke("sim-prior-unconsumed"), "cross_generation_call");
  await assertRefused("absent-metadata", next.invoke(null), "missing_carrier_identity");
  await assertRefused(
    "conflicting-metadata",
    next.invoke("sim-meta-check", baseInput, { toolUseId: firstGenHookId }),
    "conflicting_carrier_metadata",
  );
  await assertRefused("unregistered-call", next.invoke("sim-unregistered"), "unregistered_call");

  assert.equal(await next.admit("sim-next-live"), "admitted");
  await assertRefused("changed-lease", next.invoke("sim-next-live", { ...baseInput, lease: "other-lease" }), "conflicting_input");
  await assertRefused("changed-input", next.invoke("sim-next-live", { ...baseInput, text: "mutated\n" }), "conflicting_input");
  await assertRefused("extra-argument", next.invoke("sim-next-live", { ...baseInput, extra: "bad" }), "conflicting_input");
  await assertRefused(
    "changed-tool",
    next.stdio.call({ name: "other_tool", arguments: baseInput, _meta: { "claudecode/toolUseId": "sim-next-live" } }),
    "conflicting_tool",
  );

  // Pending call: stale decision with wrong generation / wrong rpcId, then cancel.
  const waitingPromise = next.control.nextWaiting();
  const pendingCall = next.invoke("sim-next-live");
  const scope = await waitingPromise;
  assert.equal(await next.control.send("allow", { ...scope, generation: prior.gen }), "stale_decision");
  assert.equal(await next.control.send("allow", { ...scope, rpcId: -1 }), "stale_decision");
  await next.stdio.cancel(scope.rpcId);
  await assertRefused("cancelled-stdio", pendingCall, "cancelled");
  assert.equal(await next.control.send("allow", scope), "stale_decision");
  await next.close("terminal");

  // 4. Changed root during pending approval AND changed root before admission.
  const rootGen = await openHarness();
  assert.equal(await rootGen.admit("sim-root-pending"), "admitted");
  const rootWait = rootGen.control.nextWaiting();
  const rootPending = rootGen.invoke("sim-root-pending");
  const rootScope = await rootWait;
  const savedProject = project + ".saved";
  renameSync(project, savedProject);
  mkdirSync(project);
  try {
    assert.equal(await rootGen.control.send("allow", rootScope), "root_changed");
    const rootResult = await rootPending;
    assert(rootResult.isError);
    assert.deepEqual(JSON.parse(rootResult.content[0].text), { reason: "root_changed" });
    cases["changed-root-pending"] = "root_changed";
  } finally {
    rmSync(project, { recursive: true, force: true });
    renameSync(savedProject, project);
  }
  assert.equal(readFileSync(draftFile, "utf8"), TURN_REVISION_TEXT);

  // Changed root (symlink swap) before admission.
  renameSync(project, savedProject);
  symlinkSync(outside, project);
  try {
    assert.equal(await rootGen.admit("sim-root-admit"), "root_changed");
    cases["changed-root-admit"] = "root_changed";
  } finally {
    unlinkSync(project);
    renameSync(savedProject, project);
  }
  await rootGen.close("terminal");

  // 5. Changed snapshot during pending approval.
  const snapGen = await openHarness();
  assert.equal(await snapGen.admit("sim-snap-changed"), "admitted");
  const snapWait = snapGen.control.nextWaiting();
  const snapPending = snapGen.invoke("sim-snap-changed");
  const snapScope = await snapWait;
  const externalText = "external snapshot mutation\n";
  writeFileSync(draftFile, externalText);
  try {
    assert.equal(await snapGen.control.send("allow", snapScope), "target_changed");
    await assertRefused("changed-snapshot", snapPending, "target_changed", externalText);
  } finally {
    writeFileSync(draftFile, TURN_REVISION_TEXT);
  }
  await snapGen.close("terminal");

  // 6. Exhausted admission table (capacity 16).
  const fillGen = await openHarness();
  while (admitted < TURN_APPROVAL_CAPACITY) {
    assert.equal(await fillGen.admit(`sim-fill-${admitted}`), "admitted");
  }
  assert.equal(await fillGen.admit("sim-overflow"), "admission_table_full");
  await assertRefused("exhausted-table", fillGen.invoke("sim-overflow"), "unregistered_call");
  await fillGen.close("terminal");

  return {
    provenance: "simulated-adverse",
    cases,
    admitted,
    staleDecisionsRejected: true,
  };
}
