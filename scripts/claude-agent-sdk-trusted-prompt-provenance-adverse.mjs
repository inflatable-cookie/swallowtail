// Owned-fake adverse suite for continuing-query prompt provenance.
// Exercises both absence refusal and a hypothetical supported causal link
// against the real isolated host process, verifying delayed prior hooks,
// identical arguments, reused/invented IDs, UUID echo non-authority, interrupt
// revocation, and post-terminal events.
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { once } from "node:events";
import { readFileSync } from "node:fs";
import { connect } from "node:net";
import { createInterface } from "node:readline";
import {
  PROVENANCE_ADVERSE_FILE, PROVENANCE_APPLIED_TEXT, PROVENANCE_APPROVAL_TOOL,
  PROVENANCE_DRAFT_SEED, PROVENANCE_LEASE,
} from "./claude-agent-sdk-trusted-prompt-provenance-approval.mjs";

async function openRpcClient(port) {
  const socket = connect(port, "127.0.0.1");
  await once(socket, "connect");
  const pending = new Map();
  let nextId = 100;
  const reader = createInterface({ input: socket });
  reader.on("line", (line) => {
    if (!line.trim()) return;
    const message = JSON.parse(line);
    if (message.id !== undefined && pending.has(message.id)) {
      pending.get(message.id).resolve(message);
      pending.delete(message.id);
    }
  });
  const call = (method, params) => {
    const id = nextId++;
    const deferred = Promise.withResolvers();
    pending.set(id, deferred);
    socket.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    return deferred.promise;
  };
  const close = () => {
    reader.close();
    socket.destroy();
  };
  return { call, close };
}

function parseToolReply(rpcResponse) {
  const result = rpcResponse.result;
  assert(result && Array.isArray(result.content) && result.content.length === 1);
  return { isError: result.isError === true, payload: JSON.parse(result.content[0].text) };
}

export async function exercisePromptProvenanceAdverse({
  sessionHash,
  stdioPort,
  adverseFile,
  control,
  waitForDecision,
}) {
  const rpc = await openRpcClient(stdioPort);
  const identicalArgs = {
    lease: PROVENANCE_LEASE,
    file: PROVENANCE_ADVERSE_FILE,
    request: "apply-proposal",
    text: PROVENANCE_APPLIED_TEXT,
  };
  const readAdverse = () => readFileSync(adverseFile, "utf8");
  const cases = {};

  try {
    // 1. Absence control: hook arrives with no promptUuid -> refused, stdio refused, zero effect.
    const prompt1Uuid = randomUUID();
    assert.equal(await control("open-prompt", { promptUuid: prompt1Uuid, expectedSession: sessionHash }), "opened");
    const absenceAdmit = await control("admit", {
      session: sessionHash,
      promptUuid: null,
      tool: PROVENANCE_APPROVAL_TOOL,
      hookId: "adv-absence-1",
    }, identicalArgs);
    const absenceRpc = parseToolReply(await rpc.call("tools/call", {
      name: PROVENANCE_APPROVAL_TOOL,
      arguments: identicalArgs,
      _meta: { "claudecode/toolUseId": "adv-absence-1" },
    }));
    assert.equal(absenceAdmit, "missing_prompt_provenance");
    assert.equal(absenceRpc.isError, true);
    assert.equal(absenceRpc.payload.reason, "unregistered_call");
    assert.equal(readAdverse(), PROVENANCE_DRAFT_SEED);
    cases.absenceRefused = {
      admitVerdict: absenceAdmit,
      stdioReason: absenceRpc.payload.reason,
      fileUnchanged: readAdverse() === PROVENANCE_DRAFT_SEED,
    };

    // 2. UUID echo is NOT authority: echoing a valid promptUuid or hookId on
    // stdio without a registered hook admission and explicit host decision fails closed.
    const echoMetaRpc = parseToolReply(await rpc.call("tools/call", {
      name: PROVENANCE_APPROVAL_TOOL,
      arguments: identicalArgs,
      _meta: { "claudecode/toolUseId": "adv-echo-only", promptUuid: prompt1Uuid },
    }));
    const echoHookOnlyRpc = parseToolReply(await rpc.call("tools/call", {
      name: PROVENANCE_APPROVAL_TOOL,
      arguments: identicalArgs,
      _meta: { "claudecode/toolUseId": "adv-echo-only" },
    }));
    assert.equal(echoMetaRpc.isError, true);
    assert.equal(echoMetaRpc.payload.reason, "conflicting_carrier_metadata");
    assert.equal(echoHookOnlyRpc.isError, true);
    assert.equal(echoHookOnlyRpc.payload.reason, "unregistered_call");
    assert.equal(readAdverse(), PROVENANCE_DRAFT_SEED);
    cases.uuidEchoNotAuthority = {
      extraMetaReason: echoMetaRpc.payload.reason,
      unregisteredHookReason: echoHookOnlyRpc.payload.reason,
      fileUnchanged: readAdverse() === PROVENANCE_DRAFT_SEED,
    };

    // 3. Hypothetical supported causal link positive control:
    // host-bound prompt1Uuid delivered in pre-effect hook -> admits, awaits
    // explicit one-use host decision on exact scope -> applies once.
    const positiveHookId = "adv-causal-p1";
    const positiveAdmit = await control("admit", {
      session: sessionHash,
      promptUuid: prompt1Uuid,
      tool: PROVENANCE_APPROVAL_TOOL,
      hookId: positiveHookId,
    }, identicalArgs);
    assert.equal(positiveAdmit, "admitted");
    const waiting1 = waitForDecision();
    const rpcPromise1 = rpc.call("tools/call", {
      name: PROVENANCE_APPROVAL_TOOL,
      arguments: identicalArgs,
      _meta: { "claudecode/toolUseId": positiveHookId },
    });
    const scope1 = await waiting1;
    assert.equal(scope1.hookId, positiveHookId);
    const allow1 = await control("allow", scope1);
    const reply1 = parseToolReply(await rpcPromise1);
    assert.equal(allow1, "applied");
    assert.equal(reply1.isError, false);
    assert.equal(readAdverse(), PROVENANCE_APPLIED_TEXT);
    cases.causalLinkPositiveControl = {
      admitVerdict: positiveAdmit,
      decisionVerdict: allow1,
      generation: scope1.generation,
      appliedOnce: readAdverse() === PROVENANCE_APPLIED_TEXT,
    };

    // End prompt 1 (terminal) before opening prompt 2.
    assert.equal(await control("revoke-prompt", { promptUuid: prompt1Uuid, reason: "terminal" }), "revoked");

    // 4. Reused promptUuid refused.
    const reusedPromptVerdict = await control("open-prompt", {
      promptUuid: prompt1Uuid,
      expectedSession: sessionHash,
    });
    assert.equal(reusedPromptVerdict, "duplicate_prompt_uuid");
    cases.reusedPromptUuidRefused = { verdict: reusedPromptVerdict };

    // Open prompt 2 with identical arguments.
    const prompt2Uuid = randomUUID();
    assert.equal(await control("open-prompt", { promptUuid: prompt2Uuid, expectedSession: sessionHash }), "opened");

    // 5. Delayed prior hook first arriving during successor (identical arguments):
    // prompt1Uuid was already revoked; lookup is strictly by promptUuid (never
    // current-turn lookup or arrival order), so it is refused.
    const delayedPriorAdmit = await control("admit", {
      session: sessionHash,
      promptUuid: prompt1Uuid,
      tool: PROVENANCE_APPROVAL_TOOL,
      hookId: "adv-delayed-prior-hook",
    }, identicalArgs);
    const delayedPriorRpc = parseToolReply(await rpc.call("tools/call", {
      name: PROVENANCE_APPROVAL_TOOL,
      arguments: identicalArgs,
      _meta: { "claudecode/toolUseId": "adv-delayed-prior-hook" },
    }));
    assert.equal(delayedPriorAdmit, "prompt_revoked");
    assert.equal(delayedPriorRpc.isError, true);
    assert.equal(delayedPriorRpc.payload.reason, "unregistered_call");
    cases.delayedPriorHookDuringSuccessor = {
      admitVerdict: delayedPriorAdmit,
      stdioReason: delayedPriorRpc.payload.reason,
    };

    // 6. Reused hookId across prompts refused by session-lifetime tombstone.
    const reusedHookAdmit = await control("admit", {
      session: sessionHash,
      promptUuid: prompt2Uuid,
      tool: PROVENANCE_APPROVAL_TOOL,
      hookId: positiveHookId,
    }, identicalArgs);
    assert.equal(reusedHookAdmit, "duplicate_hook_id");
    cases.reusedHookIdAcrossPrompts = { admitVerdict: reusedHookAdmit };

    // 7. Invented / unknown promptUuid refused even while prompt 2 is active.
    const inventedUuid = randomUUID();
    const inventedAdmit = await control("admit", {
      session: sessionHash,
      promptUuid: inventedUuid,
      tool: PROVENANCE_APPROVAL_TOOL,
      hookId: "adv-invented-uuid",
    }, identicalArgs);
    assert.equal(inventedAdmit, "unknown_prompt_uuid");
    cases.inventedPromptUuidRefused = { admitVerdict: inventedAdmit };

    // 8. Identical arguments on successor prompt 2: binds to generation 2, denied cleanly.
    const p2HookId = "adv-identical-p2";
    const p2Admit = await control("admit", {
      session: sessionHash,
      promptUuid: prompt2Uuid,
      tool: PROVENANCE_APPROVAL_TOOL,
      hookId: p2HookId,
    }, identicalArgs);
    assert.equal(p2Admit, "admitted");
    const waiting2 = waitForDecision();
    const rpcPromise2 = rpc.call("tools/call", {
      name: PROVENANCE_APPROVAL_TOOL,
      arguments: identicalArgs,
      _meta: { "claudecode/toolUseId": p2HookId },
    });
    const scope2 = await waiting2;
    assert.equal(scope2.generation, scope1.generation + 1);
    const deny2 = await control("deny", scope2);
    const reply2 = parseToolReply(await rpcPromise2);
    assert.equal(deny2, "denied");
    assert.equal(reply2.isError, true);
    assert.equal(reply2.payload.reason, "host_denied");
    cases.identicalArgumentsSecondPrompt = {
      admitVerdict: p2Admit,
      generation: scope2.generation,
      decisionVerdict: deny2,
      stdioReason: reply2.payload.reason,
    };
    assert.equal(await control("revoke-prompt", { promptUuid: prompt2Uuid, reason: "terminal" }), "revoked");

    // 9. Interrupt revokes pending action, refuses late/repeated allow and delayed hook.
    const prompt3Uuid = randomUUID();
    assert.equal(await control("open-prompt", { promptUuid: prompt3Uuid, expectedSession: sessionHash }), "opened");
    const p3HookId = "adv-interrupt-p3";
    assert.equal(await control("admit", {
      session: sessionHash,
      promptUuid: prompt3Uuid,
      tool: PROVENANCE_APPROVAL_TOOL,
      hookId: p3HookId,
    }, { ...identicalArgs, text: "discard interrupted adverse\n" }), "admitted");
    const waiting3 = waitForDecision();
    const rpcPromise3 = rpc.call("tools/call", {
      name: PROVENANCE_APPROVAL_TOOL,
      arguments: { ...identicalArgs, text: "discard interrupted adverse\n" },
      _meta: { "claudecode/toolUseId": p3HookId },
    });
    const scope3 = await waiting3;
    const revokeInterrupt = await control("revoke-prompt", { promptUuid: prompt3Uuid, reason: "interrupted" });
    const reply3 = parseToolReply(await rpcPromise3);
    const lateAllow3 = await control("allow", scope3);
    const repeatedAllow3 = await control("allow", scope3);
    const postInterruptHook = await control("admit", {
      session: sessionHash,
      promptUuid: prompt3Uuid,
      tool: PROVENANCE_APPROVAL_TOOL,
      hookId: "adv-post-interrupt-hook",
    }, identicalArgs);
    assert.equal(revokeInterrupt, "revoked");
    assert.equal(reply3.isError, true);
    assert.equal(reply3.payload.reason, "interrupted");
    assert.equal(lateAllow3, "stale_decision");
    assert.equal(repeatedAllow3, "stale_decision");
    assert.equal(postInterruptHook, "prompt_revoked");
    assert.equal(readAdverse(), PROVENANCE_APPLIED_TEXT);
    cases.interruptRevocation = {
      revokeVerdict: revokeInterrupt,
      stdioReason: reply3.payload.reason,
      lateAllowVerdict: lateAllow3,
      repeatedAllowVerdict: repeatedAllow3,
      postInterruptHookVerdict: postInterruptHook,
      fileUnchanged: readAdverse() === PROVENANCE_APPLIED_TEXT,
    };

    // 10. Post-terminal events: admitted call arriving on stdio after terminal,
    // post-terminal hook, and late allow are all refused effect-free.
    const prompt4Uuid = randomUUID();
    assert.equal(await control("open-prompt", { promptUuid: prompt4Uuid, expectedSession: sessionHash }), "opened");
    const p4HookId = "adv-post-terminal-p4";
    assert.equal(await control("admit", {
      session: sessionHash,
      promptUuid: prompt4Uuid,
      tool: PROVENANCE_APPROVAL_TOOL,
      hookId: p4HookId,
    }, { ...identicalArgs, text: "discard post-terminal adverse\n" }), "admitted");
    assert.equal(await control("revoke-prompt", { promptUuid: prompt4Uuid, reason: "terminal" }), "revoked");
    const postTermStdio = parseToolReply(await rpc.call("tools/call", {
      name: PROVENANCE_APPROVAL_TOOL,
      arguments: { ...identicalArgs, text: "discard post-terminal adverse\n" },
      _meta: { "claudecode/toolUseId": p4HookId },
    }));
    const postTermHook = await control("admit", {
      session: sessionHash,
      promptUuid: prompt4Uuid,
      tool: PROVENANCE_APPROVAL_TOOL,
      hookId: "adv-post-terminal-hook",
    }, identicalArgs);
    const postTermAllow = await control("allow", {
      ...scope3,
      hookId: p4HookId,
    });
    assert.equal(postTermStdio.isError, true);
    assert.equal(postTermStdio.payload.reason, "revoked_call");
    assert.equal(postTermHook, "prompt_revoked");
    assert.equal(postTermAllow, "stale_decision");
    assert.equal(readAdverse(), PROVENANCE_APPLIED_TEXT);
    cases.postTerminalEventsRefused = {
      stdioReason: postTermStdio.payload.reason,
      postTerminalHookVerdict: postTermHook,
      lateAllowVerdict: postTermAllow,
      fileUnchanged: readAdverse() === PROVENANCE_APPLIED_TEXT,
    };

    return {
      provenance: "simulated-adverse",
      passed: true,
      cases,
    };
  } finally {
    rpc.close();
  }
}
