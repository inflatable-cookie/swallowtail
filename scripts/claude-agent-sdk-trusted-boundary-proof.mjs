// Test-only query for the exact target pair. Original artifacts run only in
// the disposable workflow. Local runs use the owned SDK and native stand-in.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, readdirSync, readFileSync, symlinkSync } from "node:fs";
import { join, relative } from "node:path";
import { setImmediate } from "node:timers/promises";
import { argument } from "./claude-agent-sdk-trusted-workspace-fixture.mjs";
import { importVerifiedWrapper } from "./claude-agent-sdk-trusted-workspace-wrapper.mjs";
import { fakeQuery } from "./claude-agent-sdk-trusted-boundary-fake.mjs";
import {
  COMMAND, createBoundaryFixture, MARKER, retargetSource, SKILL, treeDigest, UNSAFE_SKILL,
} from "./claude-agent-sdk-trusted-boundary-fixture.mjs";
import { createActionGate } from "./claude-agent-sdk-trusted-boundary-gate.mjs";
import { ambientInstructionExcludes, projectWorkspace } from "./claude-agent-sdk-trusted-boundary-projection.mjs";

const SDK_VERSION = "0.3.337";
const SCENARIOS = [
  "allow", "deny", "retargeted", "gate-failure", "gate-timeout", "callback-only", "config-root",
  "ambient-open", "ambient-setting", "ambient-gate", "restricted",
];
const [root, scenario, sdk, native] = process.argv.slice(2);
assert(SCENARIOS.includes(scenario), "unknown boundary scenario");
const mutation = process.env.BOUNDARY_FAKE_MUTATION;
if (sdk !== undefined) {
  assert(native && mutation === undefined, "original boundary proof needs both originals");
  assert(process.env.GITHUB_ACTIONS === "true"
    && process.env.RUNNER_ENVIRONMENT === "github-hosted"
    && process.env.GITHUB_WORKFLOW_REF?.startsWith(
      "inflatable-cookie/swallowtail/.github/workflows/sdk240-trusted-native.yml@",
    ), "original boundary proof requires the disposable GitHub workflow");
  if (process.platform === "linux") {
    assert.deepEqual(readdirSync("/sys/class/net"), ["lo"], "original boundary proof requires network-none");
  }
  assert.equal(process.env.ANTHROPIC_API_KEY, "owned-fixture-key");
}
assert.match(process.env.ANTHROPIC_BASE_URL ?? "", /^http:\/\/127\.0\.0\.1:[0-9]+$/);

const ambient = scenario.startsWith("ambient-");
const restricted = scenario === "restricted";
const gated = !restricted && !["callback-only", "ambient-open", "ambient-setting"].includes(scenario);
const fixture = createBoundaryFixture(root, { importInstructions: scenario !== "allow" });
const userConfig = join(root, "home", ".claude");
const before = treeDigest(fixture.project);
const projection = projectWorkspace({
  source: fixture.project, destination: join(root, "projection"), skills: [SKILL],
});
assert.equal(treeDigest(fixture.project), before, "projection changed the source project");
if (scenario === "retargeted") {
  retargetSource(fixture.project, fixture.secret);
  symlinkSync(fixture.secret, join(projection.root, ".claude/skills", SKILL, "references/escape.md"));
}
const launched = treeDigest(fixture.project);
// Restricted starts from the raw project, so its settings, hooks, MCP file and
// skills are present and only the launch options keep them out.
const cwd = ambient || restricted ? fixture.project : scenario === "config-root" ? fixture.workspace : projection.root;
const marker = join(cwd, MARKER);
const gate = createActionGate({
  projection,
  command: COMMAND,
  extraSkills: ambient ? [UNSAFE_SKILL] : [],
  async decide(_input, receipt) {
    receipt.effectAtRequest = existsSync(marker);
    await setImmediate();
    receipt.effectWhilePending = existsSync(marker);
    return scenario === "allow" && !receipt.effectAtRequest && !receipt.effectWhilePending;
  },
});
const directCallbacks = [];
const failing = scenario === "gate-failure";
const hooks = failing || scenario === "gate-timeout" ? {
  PreToolUse: [{ onFailure: "block", timeout: 1, hooks: [async (event) => {
    gate.receipts.hooks.push({
      id: event.tool_use_id, tool: event.tool_name, decision: failing ? "threw" : "hung",
    });
    if (failing) throw new Error("owned gate failure");
    return new Promise(() => {});
  }] }],
} : gate.hooks;
const env = {
  HOME: join(root, "home"),
  CLAUDE_CONFIG_DIR: userConfig,
  TMPDIR: join(root, "tmp"),
  PATH: process.env.PATH,
  LANG: "C.UTF-8",
  ANTHROPIC_BASE_URL: process.env.ANTHROPIC_BASE_URL,
  ANTHROPIC_API_KEY: "owned-fixture-key",
  CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1",
  DISABLE_AUTOUPDATER: "1",
};
const skills = restricted ? [] : [ambient ? UNSAFE_SKILL : SKILL];
const tools = restricted ? [] : ["Read", "Bash", "Skill"];
const settingSources = restricted ? [] : ["project"];

let query = fakeQuery(mutation);
if (sdk !== undefined) {
  const inventory = JSON.parse(readFileSync(new URL(
    `../crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-${SDK_VERSION}/dist-inventory.json`,
    import.meta.url,
  ), "utf8"));
  ({ query } = await importVerifiedWrapper(sdk, inventory.per_file_sha256[SDK_VERSION]["sdk.mjs"]));
}

const abortController = new AbortController();
const inputFinished = Promise.withResolvers();
const deadline = Promise.withResolvers();
const turnDeadline = setTimeout(() => deadline.reject(new Error("boundary proof timed out")), 30_000);
let child, childClosed, handle, peerExit;
let commands = [];
let outcome;
async function untilResult() {
  commands = (await handle.initializationResult()).commands.map(({ name }) => name.replace(/^\//, ""));
  for await (const message of handle) {
    if (message.type === "result") return { subtype: message.subtype, isError: message.is_error };
  }
  assert.fail("missing boundary result");
}

try {
  handle = query({
    prompt: (async function* () {
      yield { type: "user", message: { role: "user", content: "Exercise the owned trusted boundary fixture." } };
      await inputFinished.promise;
    })(),
    options: {
      cwd, env, abortController, settingSources, skills, tools, hooks: gated ? hooks : {},
      pathToClaudeCodeExecutable: native ?? "owned-stand-in",
      executable: "node",
      model: "claude-sonnet-5-20250929",
      maxTurns: 10,
      // Pre-approve Read so the gate is tested against a native auto-allow.
      ...(restricted ? {} : { allowedTools: ["Read"] }),
      ...(scenario === "config-root" ? { projectConfigRoot: projection.root } : {}),
      settings: restricted ? {} : {
        ...(scenario === "ambient-open" ? {} : {
          claudeMdExcludes: ambientInstructionExcludes(cwd, userConfig),
          disableBundledSkills: true,
        }),
        // ambient-gate leaves this off to isolate the PreSkillShellCommand hook.
        ...(["ambient-open", "ambient-gate"].includes(scenario) ? {} : { disableSkillShellExecution: true }),
      },
      systemPrompt: { type: "preset", preset: "claude_code" },
      permissionMode: "default",
      strictMcpConfig: scenario !== "ambient-open",
      mcpServers: {}, plugins: [], agents: {}, persistSession: false,
      spawnClaudeCodeProcess(request) {
        assert.equal(child, undefined, "only one peer may start");
        assert.equal(request.cwd, cwd);
        assert.equal(argument(request.args, "--setting-sources"), settingSources.join(","));
        assert.equal(argument(request.args, "--permission-mode"), "default");
        assert.equal(argument(request.args, "--permission-prompt-tool"), "stdio");
        assert.equal(argument(request.args, "--tools"), tools.join(","));
        for (const flag of ["--resume", "--add-dir"]) {
          assert(!request.args.some((item) => item === flag || item.startsWith(`${flag}=`)), flag);
        }
        if (request.command !== native) assert.equal(request.args[0], native);
        child = spawn(native, request.command === native ? request.args : request.args.slice(1), {
          cwd, env: request.env, stdio: ["pipe", "pipe", "inherit"],
        });
        childClosed = new Promise((resolve, reject) => {
          child.once("error", reject);
          child.once("close", (code, signal) => resolve({ code, signal }));
        });
        return child;
      },
      canUseTool: gated ? gate.canUseTool : async (tool, _input, options) => {
        directCallbacks.push({ id: options?.toolUseID, tool, decision: "deny" });
        return { behavior: "deny", message: "Owned fixture denial" };
      },
    },
  });
  outcome = await Promise.race([untilResult(), deadline.promise]);
} finally {
  clearTimeout(turnDeadline);
  inputFinished.resolve();
  const killDeadline = setTimeout(() => {
    abortController.abort();
    child?.kill("SIGKILL");
  }, 5_000);
  try {
    await handle?.close();
  } finally {
    child?.stdin.end();
    if (childClosed) peerExit = await childClosed;
    clearTimeout(killDeadline);
  }
}

console.log(JSON.stringify({
  scenario,
  wrapper: sdk === undefined ? "simulated" : `official-${SDK_VERSION}`,
  provider: sdk === undefined ? "simulated" : "original-native",
  boundary: {
    outcome,
    cwd: relative(root, cwd),
    commands: commands.filter((name) => /(?:-decoy|-marker)$/.test(name)).sort(),
    hooks: gate.receipts.hooks,
    callbacks: gated ? gate.receipts.callbacks : directCallbacks,
    skillShell: gate.receipts.skillShell,
    instructionsLoaded: gate.receipts.instructions,
    effects: readdirSync(fixture.effects).sort(),
    marker: existsSync(marker) ? readFileSync(marker, "utf8") : null,
    // The ambient cases may write their marker in the synthetic project.
    sourceUnchanged: ambient ? null : treeDigest(fixture.project) === launched,
    peerExit: peerExit ?? null,
  },
}));
