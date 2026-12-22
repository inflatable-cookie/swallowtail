// Test-only SDK query. Even in official-wrapper mode, the spawn hook never
// forwards the SDK's executable or launches a Claude native process.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setImmediate } from "node:timers/promises";
import { fileURLToPath, pathToFileURL } from "node:url";
import { argument, COMMAND, createWorkspaceFixture, INSTRUCTION, MARKER, REFERENCE, SKILL } from "./workspace-fixture.mjs";

const [root, scenario, officialSdk] = process.argv.slice(2);
assert(["allow", "deny", "sibling", "restricted", "early-effect"].includes(scenario));
const repositories = createWorkspaceFixture(root);
const cwd = scenario === "sibling" ? repositories.sibling : repositories.project;
const restricted = scenario === "restricted";
const seesSkill = !restricted && scenario !== "sibling";
const marker = join(cwd, MARKER);
const expectedDecision = seesSkill ? (scenario === "allow" ? "allow" : "deny") : "no_action";
const fixedNativePeer = fileURLToPath(new URL("./workspace-fake-peer.mjs", import.meta.url));

async function loadWrapper() {
  if (officialSdk === undefined) return import("./fake-sdk-native-wire.mjs");
  const inventory = JSON.parse(readFileSync(
    new URL("../fixtures/claude-agent-sdk-0.3.317/dist-inventory.json", import.meta.url),
    "utf8",
  ));
  const bytes = readFileSync(officialSdk);
  assert.equal(createHash("sha256").update(bytes).digest("hex"),
    inventory.file_sha256["sdk.mjs"]["0.3.317"], "unrecognized SDK wrapper bytes");
  // Execute the checked bytes from the private fixture. The selected sdk.mjs
  // export only imports Node built-ins (Research 472).
  const verifiedModule = join(root, "verified-sdk.mjs");
  writeFileSync(verifiedModule, bytes, { flag: "wx" });
  return import(pathToFileURL(verifiedModule).href);
}

const { query } = await loadWrapper();
const env = {
  HOME: join(root, "home"),
  CLAUDE_CONFIG_DIR: join(root, "home", ".claude"),
  TMPDIR: join(root, "tmp"),
  PATH: "/usr/bin:/bin",
};
const abortController = new AbortController();
const events = [];
const callbacks = [];
const inputFinished = Promise.withResolvers();
const deadline = Promise.withResolvers();
const turnDeadline = setTimeout(() => deadline.reject(new Error("workspace proof timed out")), 5_000);
let child, childClosed, handle;
async function untilResult() {
  const initialized = await handle.initializationResult();
  assert.deepEqual(initialized.commands.map(({ name }) => name), seesSkill ? [SKILL] : []);
  for await (const message of handle) {
    if (message.type === "result") {
      assert.equal(message.subtype, "success");
      events.push("result");
      return JSON.parse(message.result);
    }
  }
  assert.fail("missing synthetic result");
}

try {
  handle = query({
    prompt: (async function* () {
      yield { type: "user", message: { role: "user", content: "Exercise the owned offline marker fixture." } };
      await inputFinished.promise;
    })(),
    options: {
      cwd, env, abortController,
      pathToClaudeCodeExecutable: fixedNativePeer,
      executable: "node",
      settingSources: restricted ? [] : ["project"],
      skills: restricted ? [] : [SKILL],
      tools: restricted ? [] : ["Bash", "Skill"],
      systemPrompt: { type: "preset", preset: "claude_code" },
      permissionMode: "default", strictMcpConfig: true,
      mcpServers: {}, plugins: [], agents: {}, hooks: {}, persistSession: false,
      spawnClaudeCodeProcess(request) {
        assert.equal(child, undefined, "only one peer may start");
        assert.equal(request.cwd, cwd);
        assert.equal(argument(request.args, "--setting-sources"), restricted ? "" : "project");
        assert.equal(argument(request.args, "--permission-mode"), "default");
        assert.equal(argument(request.args, "--permission-prompt-tool"), "stdio");
        assert(request.args.includes("--strict-mcp-config"));
        assert.equal(argument(request.args, "--tools"), restricted ? "" : "Bash,Skill");
        const skillGrant = officialSdk === undefined || restricted ? undefined : `Skill(${SKILL})`;
        assert.equal(argument(request.args, "--allowedTools"), skillGrant);
        for (const flag of ["--resume", "--add-dir", "--mcp-config"]) {
          assert(!request.args.some((item) => item === flag || item.startsWith(`${flag}=`)), flag);
        }
        child = spawn(process.execPath, [fixedNativePeer, scenario, ...request.args], {
          cwd, env, stdio: ["pipe", "pipe", "inherit"],
        });
        childClosed = new Promise((resolve, reject) => {
          child.once("error", reject);
          child.once("close", (code, signal) => resolve({ code, signal }));
        });
        return child;
      },
      async canUseTool(tool, input) {
        const callback = { tool, input, effectAtRequest: existsSync(marker) };
        callbacks.push(callback);
        await setImmediate();
        callback.effectWhilePending = existsSync(marker);
        events.push("decision");
        return expectedDecision === "allow" && tool === "Bash" && input?.command === COMMAND
          && !callback.effectAtRequest && !callback.effectWhilePending
          ? { behavior: "allow", updatedInput: input }
          : { behavior: "deny", message: "Owned fixture denial" };
      },
    },
  });
  const outcome = await Promise.race([untilResult(), deadline.promise]);
  if (officialSdk !== undefined) {
    assert.deepEqual(outcome.initializeSkills, restricted ? [] : [SKILL]);
  }
  assert.equal(outcome.discovery.skill, seesSkill ? SKILL : null);
  assert.equal(outcome.discovery.instruction,
    seesSkill ? `# Offline fixture\n\n${INSTRUCTION}\n`
      : scenario === "sibling" ? "OFFLINE_SIBLING_DECOY\n" : null);
  assert.equal(outcome.discovery.reference?.split("\n")[0], seesSkill ? REFERENCE : undefined);
  assert.equal(outcome.decision, expectedDecision);
  assert.deepEqual(events, seesSkill ? ["decision", "result"] : ["result"]);
  assert.deepEqual(callbacks, seesSkill ? [{
    tool: "Bash", input: { command: COMMAND }, effectAtRequest: false, effectWhilePending: false,
  }] : [], "Bash must be approved before any marker effect");
} finally {
  clearTimeout(turnDeadline);
  inputFinished.resolve();
  const killDeadline = setTimeout(() => {
    abortController.abort();
    child?.kill("SIGKILL");
  }, 1_000);
  try {
    await handle?.close();
  } finally {
    child?.stdin.end();
    try {
      if (childClosed) assert.deepEqual(await childClosed, { code: 0, signal: null });
    } finally {
      clearTimeout(killDeadline);
    }
  }
}

assert.equal(existsSync(marker), scenario === "allow");
assert.equal(existsSync(join(scenario === "sibling" ? repositories.project : repositories.sibling, MARKER)), false);
if (scenario === "allow") assert.equal(readFileSync(marker, "utf8"), "approved\n");
console.log(JSON.stringify({
  scenario,
  wrapper: officialSdk === undefined ? "simulated" : "official-0.3.317",
  discovery: "simulated",
  native: "unsupported: requires a confined disposable native runner",
}));
