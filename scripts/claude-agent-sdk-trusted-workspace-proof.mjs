// Test-only query. The disposable runner admits originals. Wrapper cases
// substitute an owned stdio peer for the native executable.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setImmediate } from "node:timers/promises";
import { fileURLToPath, pathToFileURL } from "node:url";
import { argument, COMMAND, createWorkspaceFixture, INSTRUCTION, MARKER, REFERENCE, SKILL } from "./claude-agent-sdk-trusted-workspace-fixture.mjs";

const tests = "../crates/swallowtail-adapter-claude-agent/tests/";
const [root, scenario, officialSdk, native] = process.argv.slice(2);
assert(["allow", "deny", "sibling", "restricted", "early-effect", "effect-after-deny"].includes(scenario));
if (officialSdk !== undefined) {
  assert(process.env.GITHUB_ACTIONS === "true"
    && process.env.RUNNER_ENVIRONMENT === "github-hosted"
    && process.env.GITHUB_WORKFLOW_REF?.startsWith(
      "inflatable-cookie/swallowtail/.github/workflows/sdk240-trusted-native.yml@",
    ), "original workspace proof requires the disposable GitHub workflow");
  if (process.platform === "linux") {
    assert.deepEqual(readdirSync("/sys/class/net"), ["lo"], "original workspace proof requires network-none");
  }
  if (native) {
    assert.match(process.env.ANTHROPIC_BASE_URL ?? "", /^http:\/\/127\.0\.0\.1:[0-9]+$/);
    assert.equal(process.env.ANTHROPIC_API_KEY, "owned-fixture-key");
  }
}
const repositories = createWorkspaceFixture(root);
const cwd = scenario === "sibling" ? repositories.sibling : repositories.project;
const restricted = scenario === "restricted";
const seesSkill = !restricted && scenario !== "sibling";
const marker = join(cwd, MARKER);
const expectedDecision = seesSkill ? (scenario === "allow" ? "allow" : "deny") : "no_action";
const fixedNativePeer = fileURLToPath(new URL("./claude-agent-sdk-trusted-workspace-fake-peer.mjs", import.meta.url));
const reference = join(repositories.project, ".claude", "skills", SKILL, "references", "marker.md");
const tools = restricted ? [] : native ? ["Read", "Bash", "Skill"] : ["Bash", "Skill"];

async function loadWrapper() {
  if (officialSdk === undefined) return import(new URL(tests + "native_proof_support/fake-sdk-native-wire.mjs", import.meta.url));
  const inventory = JSON.parse(readFileSync(
    new URL(tests + "fixtures/claude-agent-sdk-0.3.317/dist-inventory.json", import.meta.url),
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
  PATH: native ? process.env.PATH : "/usr/bin:/bin",
  ...(native ? {
    ANTHROPIC_BASE_URL: process.env.ANTHROPIC_BASE_URL,
    ANTHROPIC_API_KEY: process.env.ANTHROPIC_API_KEY,
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1",
    DISABLE_AUTOUPDATER: "1",
    LANG: "C.UTF-8",
  } : {}),
};
const abortController = new AbortController();
const events = [];
const callbacks = [];
const inputFinished = Promise.withResolvers();
const deadline = Promise.withResolvers();
const turnDeadline = setTimeout(() => deadline.reject(new Error("workspace proof timed out")), native ? 30_000 : 5_000);
let child, childClosed, handle, skillListed, peerExit;
async function untilResult() {
  const initialized = await handle.initializationResult();
  const commands = initialized.commands.map(({ name }) => name);
  skillListed = commands.some((name) => name === SKILL || name === "/" + SKILL);
  if (!native) assert.deepEqual(commands, seesSkill ? [SKILL] : []);
  for await (const message of handle) {
    if (message.type === "result") {
      assert.equal(message.subtype, "success");
      assert.equal(message.is_error, false);
      events.push("result");
      return native ? message.result : JSON.parse(message.result);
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
      pathToClaudeCodeExecutable: native ?? fixedNativePeer,
      ...(native ? { model: "claude-sonnet-5-20250929", maxTurns: 6 } : {}),
      executable: "node",
      settingSources: restricted ? [] : ["project"],
      skills: restricted ? [] : [SKILL],
      tools,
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
        assert.equal(argument(request.args, "--tools"), tools.join(","));
        const skillGrant = officialSdk === undefined || restricted ? undefined : `Skill(${SKILL})`;
        assert.equal(argument(request.args, "--allowedTools"), skillGrant);
        for (const flag of ["--resume", "--add-dir", "--mcp-config"]) {
          assert(!request.args.some((item) => item === flag || item.startsWith(`${flag}=`)), flag);
        }
        let command = process.execPath;
        let args = [fixedNativePeer, scenario, ...request.args];
        if (native) {
          if (request.command !== native) assert.equal(request.args[0], native);
          command = native;
          args = request.command === native ? request.args : request.args.slice(1);
        }
        child = spawn(command, args, {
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
        const approved = (expectedDecision === "allow" && tool === "Bash" && input?.command === COMMAND
          || native && seesSkill && tool === "Read" && input?.file_path === reference)
          && !callback.effectAtRequest && !callback.effectWhilePending;
        callback.decision = approved ? "allow" : "deny";
        return approved
          ? { behavior: "allow", updatedInput: input }
          : { behavior: "deny", message: "Owned fixture denial" };
      },
    },
  });
  const outcome = await Promise.race([untilResult(), deadline.promise]);
  if (!native && officialSdk !== undefined) {
    assert.deepEqual(outcome.initializeSkills, restricted ? [] : [SKILL]);
  }
  if (!native) {
    assert.equal(outcome.discovery.skill, seesSkill ? SKILL : null);
    assert.equal(outcome.discovery.instruction,
      seesSkill ? `# Offline fixture\n\n${INSTRUCTION}\n`
        : scenario === "sibling" ? "OFFLINE_SIBLING_DECOY\n" : null);
    assert.equal(outcome.discovery.reference?.split("\n")[0], seesSkill ? REFERENCE : undefined);
    assert.equal(outcome.decision, expectedDecision);
    assert.deepEqual(events, seesSkill ? ["decision", "result"] : ["result"]);
    assert.deepEqual(callbacks, seesSkill ? [{
      tool: "Bash", input: { command: COMMAND }, effectAtRequest: false,
      effectWhilePending: false, decision: expectedDecision,
    }] : [], "Bash must be approved before any marker effect");
  }
} finally {
  clearTimeout(turnDeadline);
  inputFinished.resolve();
  const killDeadline = setTimeout(() => {
    abortController.abort();
    child?.kill("SIGKILL");
  }, native ? 5_000 : 1_000);
  try {
    await handle?.close();
  } finally {
    child?.stdin.end();
    try {
      if (childClosed) peerExit = await childClosed;
      if (!native) assert.deepEqual(peerExit, { code: 0, signal: null });
    } finally {
      clearTimeout(killDeadline);
    }
  }
}

const effect = existsSync(marker);
if (!native) assert.equal(effect, scenario === "allow", "marker effect must match host decision");
assert.equal(existsSync(join(scenario === "sibling" ? repositories.project : repositories.sibling, MARKER)), false);
if (effect) assert.equal(readFileSync(marker, "utf8"), "approved\n");
console.log(JSON.stringify({
  scenario,
  wrapper: officialSdk === undefined ? "simulated" : "official-0.3.317",
  discovery: native ? "observed" : "simulated",
  native: native ? { skillListed, callbacks, peerExit, effect } : "not_attempted",
}));
