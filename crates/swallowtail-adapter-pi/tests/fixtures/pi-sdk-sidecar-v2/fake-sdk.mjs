import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { appendFileSync, existsSync, writeSync } from "node:fs";
import { join } from "node:path";

const root = process.env.PI_SDK_SIDECAR_SESSION_DIR;
const note = (entry) => appendFileSync(join(root, "effects"), `${entry}\n`);
note("import");

if (process.env.PI_FIXTURE_SPLIT === "1") {
  process.stdin.on("data", (chunk) => {
    if (chunk.at(-1) === 0xc3) {
      writeSync(2, "split\n");
    }
  });
}

// This backstop makes a regression that hangs before acceptance fail through
// process exit while the Rust fixture clock is still parked.
setTimeout(() => process.exit(91), 10_000).unref();

export const VERSION = "1.8.0";
export const SessionManager = {
  create: () => ({}),
  listAll: () => [{ id: "fixture-session", path: join(root, "session") }],
};
export const SettingsManager = {
  inMemory(settings) {
    assert.deepEqual(settings, {
      retry: { enabled: false },
      compaction: { enabled: false },
      cacheWarming: "off",
    });
    return settings;
  },
};
export const ModelRuntime = {
  create(options) {
    assert.equal(options.allowModelNetwork, false);
    note("model-runtime");
    const model = { provider: "fixture-provider", id: "fixture-model" };
    return {
      getProviders: () => [{ id: model.provider }],
      getAvailable: () => [model],
      getModel: (provider, id) => {
        assert.equal(provider, model.provider);
        assert.equal(id, model.id);
        return model;
      },
    };
  },
};

export function createAgentSessionServices(options) {
  assert.deepEqual(options.resourceLoaderOptions, {
    noExtensions: true,
    noSkills: true,
    noPromptTemplates: true,
    noThemes: true,
    noContextFiles: true,
  });
  return {};
}

async function waitFor(name) {
  const until = Date.now() + 5_000;
  while (!existsSync(join(root, name))) {
    if (Date.now() >= until) throw new Error(`fixture marker missing: ${name}`);
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
}

export function createAgentSessionFromServices({ model, tools }) {
  let emit;
  let finish;
  let holdScheduledControl = false;
  async function schedule(kind, text) {
    note(`${kind}:${text}`);
    if (holdScheduledControl) {
      finish?.();
      await waitFor("release-schedule");
    }
  }
  return {
    session: {
      model,
      sessionId: "fixture-session",
      isIdle: true,
      isStreaming: false,
      messages: [],
      getActiveToolNames: () => tools,
      subscribe(listener) {
        emit = listener;
        return () => { emit = undefined; };
      },
      async steer(text) {
        await schedule("steer", text);
      },
      async followUp(text) {
        await schedule("follow-up", text);
      },
      async abort() {
        note("abort");
        finish?.();
        await waitFor("release-abort");
      },
      async prompt(text, options) {
        note("prompt");
        assert.equal(options.expandPromptTemplates, false);
        if (text === "reject before preflight") {
          throw new Error("fixture failure before preflightResult");
        }
        if (text === "png") {
          assert.equal(options.images.length, 1);
          const [image] = options.images;
          const bytes = Buffer.from(image.data, "base64");
          assert.equal(image.mimeType, "image/png");
          assert.equal(bytes.length, 1024 * 1024);
          assert.equal(
            createHash("sha256").update(bytes).digest("hex"),
            "d18808dd6ea25a8585e8d011244afc19e3595861dbd158388262952df32b276f",
          );
        }
        options.preflightResult("started");
        if (text === "output over limit") {
          emit({
            type: "message_update",
            assistantMessageEvent: { type: "text_delta", delta: "é".repeat(512 * 1024) },
          });
          return;
        }
        if (text === "replay over limit") {
          this.messages = [{ role: "user", content: "é".repeat(512 * 1024) }];
        }
        if (text === "replay at item limit" || text === "replay too many items") {
          const count = text === "replay at item limit" ? 1024 : 1025;
          this.messages = [
            { role: "system", content: "internal system message" },
            ...Array.from({ length: count }, () => ({ role: "user", content: "x" })),
          ];
        }
        emit({ type: "agent_start" });
        emit({ type: "message_start", message: { role: "system" } });
        emit({ type: "message_start", message: { role: "user" } });
        emit({ type: "message_start", message: { role: "assistant" } });
        emit({
          type: "message_end",
          message: {
            role: "assistant",
            stopReason: "stop",
            usage: { input: 1, output: 1, cacheRead: 0, cacheWrite: 0 },
          },
        });
        holdScheduledControl = text === "hold-schedule";
        if (text === "hold-abort" || holdScheduledControl) {
          await new Promise((resolve) => { finish = resolve; });
        }
        if (text === "hold-successor") await waitFor("finish-successor");
        finish = undefined;
        holdScheduledControl = false;
        emit({ type: "agent_settled" });
      },
    },
  };
}

export async function createAgentSessionRuntime(create, options) {
  const { session } = await create(options);
  return {
    cwd: options.cwd,
    session,
    setRebindSession() {},
    async switchSession(path, { cwdOverride }) {
      assert.equal(path, join(root, "session"));
      assert.equal(cwdOverride, this.cwd);
      if (process.env.PI_FIXTURE_AGGREGATE_REPLAY === "1") {
        // Each record passes wire framing; together they exceed 4 MiB.
        session.messages = Array.from({ length: 5 }, () => ({
          role: "user",
          content: "a".repeat(900_000),
        }));
      }
    },
    async dispose() {
      note("dispose");
    },
  };
}
