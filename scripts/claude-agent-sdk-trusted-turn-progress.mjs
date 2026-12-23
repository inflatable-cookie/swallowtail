// Private display projection for the owned loopback experiment. The journal
// contains only display digests and typed observations, never SDK payloads.
import assert from "node:assert/strict";
import { sha256 } from "./claude-agent-sdk-trusted-boundary-projection.mjs";

const MAX_EVENTS = 128;
const MAX_DISPLAY_BYTES = 256;
const safeId = (id) => typeof id === "string" && /^[a-zA-Z0-9_-]{1,128}$/.test(id);

export function createTurnProgress({ record, toolName, onFirstText = () => {} }) {
  const seen = new Set();
  const messageIds = new Set();
  let blocks = null;
  let display = "";
  let displayBytes = 0;
  let truncated = false;
  let sessionId = null;
  let toolId = null;
  let toolResult = false;
  let closed = false;
  let eventCount = 0;

  function addText(text) {
    if (typeof text !== "string" || !text || truncated) return;
    let chunk = "";
    let bytes = 0;
    for (const character of text) {
      const size = Buffer.byteLength(character);
      if (displayBytes + bytes + size > MAX_DISPLAY_BYTES) {
        truncated = true;
        break;
      }
      chunk += character;
      bytes += size;
    }
    if (!bytes) return;
    const first = displayBytes === 0;
    display += chunk;
    displayBytes += bytes;
    record("text", { bytes, sha256: sha256(chunk) });
    if (first) onFirstText();
  }

  function observe(message) {
    if (closed || !sessionId || message.session_id !== sessionId
        || message.parent_tool_use_id != null) return;
    assert(++eventCount <= MAX_EVENTS, "turn progress event bound");
    if (message.type === "assistant") {
      // Complete messages repeat the partial text. Keep only a receipt of
      // their presence. This experiment has no buffered fallback.
      if (message.message?.content?.some((block) => block.type === "text")) {
        record("assistant-snapshot");
      }
      return;
    }
    if (message.type === "user" && !message.isReplay && toolId && !toolResult) {
      const result = message.message?.content;
      if (Array.isArray(result)) {
        const part = result.find((block) => block.type === "tool_result" && block.tool_use_id === toolId);
        if (part) {
          toolResult = true;
          record("tool-result", { hookId: toolId, isError: part.is_error === true });
        }
      }
      return;
    }
    if (message.type !== "stream_event" || !safeId(message.uuid) || seen.has(message.uuid)) return;
    seen.add(message.uuid);
    const event = message.event;
    if (event?.type === "message_start" && safeId(event.message?.id)) {
      // A retry/replay of an already opened response cannot start another
      // display stream within this query.
      blocks = messageIds.has(event.message.id) ? null : new Map();
      messageIds.add(event.message.id);
      return;
    }
    if (event?.type === "message_stop") {
      blocks = null;
      return;
    }
    if (!blocks || !Number.isInteger(event?.index) || event.index < 0 || event.index >= 16) return;
    const block = event.content_block;
    if (event.type === "content_block_start" && block && !blocks.has(event.index)) {
      blocks.set(event.index, block.type);
      if (block.type === "text") addText(block.text);
      if (block.type === "tool_use" && block.name === toolName && safeId(block.id) && !toolId) {
        toolId = block.id;
        record("tool-identity", { hookId: toolId, toolName });
      }
    } else if (event.type === "content_block_stop" && blocks.has(event.index)) {
      blocks.set(event.index, null);
    } else if (event.type === "content_block_delta") {
      const kind = blocks.get(event.index);
      if (kind === "text" && event.delta?.type === "text_delta") addText(event.delta.text);
      if (kind === "tool_use" && event.delta?.type === "input_json_delta") record("tool-input-fragment");
    }
  }

  return {
    bindSession(id) { sessionId = id; },
    observe,
    close() {
      closed = true;
      return { bytes: displayBytes, sha256: sha256(display) };
    },
  };
}

export function exerciseTurnProgressAdverse(toolName) {
  const records = [];
  const record = (stage, data) => records.push({ stage, ...data });
  const session = "owned-progress-adverse";
  let seq = 0;
  const wrap = (event, extra) => ({
    type: "stream_event", session_id: session, uuid: "owned-" + ++seq, event, ...extra,
  });
  const start = (id) => wrap({ type: "message_start", message: { id } });
  const block = (index, type) => wrap({ type: "content_block_start", index, content_block: { type } });
  const delta = (index, text) => wrap({ type: "content_block_delta", index, delta: { type: "text_delta", text } });
  const predecessor = createTurnProgress({ record, toolName });
  predecessor.bindSession(session);
  predecessor.observe(start("predecessor"));
  predecessor.observe(block(0, "text"));
  predecessor.observe(delta(0, "old text"));
  const retired = predecessor.close();
  const current = createTurnProgress({ record, toolName });
  current.bindSession(session);
  records.length = 0;

  predecessor.observe(delta(0, "late cancelled text"));
  assert.deepEqual(predecessor.close(), retired);
  current.observe({
    type: "assistant", session_id: session, isReplay: true,
    message: { content: [{ type: "text", text: "old text" }] },
  });
  current.observe(start("current"));
  current.observe(block(0, "text"));
  current.observe(block(1, "thinking"));
  current.observe(wrap({
    type: "content_block_delta", index: 1,
    delta: { type: "thinking_delta", thinking: "owned-private-reasoning" },
  }));
  current.observe(delta(1, "wrong block"));
  current.observe({ ...delta(0, "foreign session"), session_id: "foreign" });
  current.observe({ ...delta(0, "child activity"), parent_tool_use_id: "child" });
  const first = delta(0, "é");
  current.observe(first);
  current.observe(first);
  current.observe(delta(0, "a".repeat(253) + "é"));
  current.observe(delta(0, "b"));
  current.observe(wrap({ type: "content_block_stop", index: 0 }));
  current.observe(delta(0, "late block"));
  current.observe(start("current"));
  current.observe(block(0, "text"));
  current.observe(delta(0, "replayed response"));
  assert.deepEqual(current.close(), { bytes: 255, sha256: sha256("é" + "a".repeat(253)) });
  current.observe(delta(0, "late terminal"));
  assert.deepEqual(records, [
    { stage: "assistant-snapshot" },
    { stage: "text", bytes: 2, sha256: sha256("é") },
    { stage: "text", bytes: 253, sha256: sha256("a".repeat(253)) },
  ]);
  return { provenance: "simulated-adverse", cancelledAndLateSuppressed: true,
    replayAndForeignSuppressed: true, reasoningSuppressed: true, utf8ByteBound: true };
}

// The fake forwards logical SSE frames as they arrive. Reading the whole
// response first would deliberately deadlock the first-text gate.
export async function* readOwnedSse(response) {
  assert(response.ok && response.body, "owned SSE response");
  let pending = "";
  for await (const chunk of response.body.pipeThrough(new TextDecoderStream("utf-8", { fatal: true }))) {
    pending += chunk;
    assert(pending.length <= 64 * 1024, "owned SSE frame bound");
    let boundary;
    while ((boundary = pending.indexOf("\n\n")) >= 0) {
      const data = pending.slice(0, boundary).split("\n").find((line) => line.startsWith("data: "));
      pending = pending.slice(boundary + 2);
      if (data) yield JSON.parse(data.slice(6));
    }
  }
  assert.equal(pending.length, 0, "owned SSE frame ended early");
}
