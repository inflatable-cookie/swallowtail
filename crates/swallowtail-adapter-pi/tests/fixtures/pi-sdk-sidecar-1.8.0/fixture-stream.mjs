import assert from "node:assert/strict";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const entry = process.env.PI_SDK_SIDECAR_SDK_MODULE;
const { ModelRuntime } = await import(pathToFileURL(entry));
const { createAssistantMessageEventStream } = await import(
  pathToFileURL(resolve(entry, "../../../pi-ai/dist/utils/event-stream.js"))
);

ModelRuntime.prototype.streamSimple = function (model, context, { signal }) {

  assert.equal(model.provider, "anthropic");
  assert.equal(model.id, "claude-opus-4-5");
  const user = context.messages.findLast(({ role }) => role === "user");
  const text = user.content.find(({ type }) => type === "text").text;
  const stream = createAssistantMessageEventStream();
  const message = {
    role: "assistant", provider: model.provider, model: model.id, api: model.api,
    content: [{ type: "text", text: "fixture reply" }], stopReason: "stop", timestamp: Date.now(),
    usage: { input: 11, output: 7, cacheRead: 3, cacheWrite: 2, totalTokens: 23,
      cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0 } },
  };
  stream.push({ type: "start", partial: message });
  stream.push({ type: "text_start", contentIndex: 0, partial: message });
  stream.push({ type: "text_delta", delta: "fixture reply", contentIndex: 0, partial: message });
  stream.push({ type: "text_end", content: "fixture reply", contentIndex: 0, partial: message });
  if (text === "fixture abort") {
    const abort = () => stream.push({
      type: "error", reason: "aborted", error: { ...message, stopReason: "aborted" },
    });
    if (signal.aborted) abort();
    else signal.addEventListener("abort", abort, { once: true });
  } else {
    stream.push({ type: "done", reason: "stop", message });
  }
  return stream;
};
