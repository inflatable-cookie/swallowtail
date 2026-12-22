import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { isAbsolute, join, relative, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { fakeQuery } from "./claude-agent-sdk-trusted-boundary-fake.mjs";
import { createBoundaryFixture, SKILL, treeDigest } from "./claude-agent-sdk-trusted-boundary-fixture.mjs";
import { createActionGate } from "./claude-agent-sdk-trusted-boundary-gate.mjs";
import { ambientInstructionExcludes, projectWorkspace } from "./claude-agent-sdk-trusted-boundary-projection.mjs";
import { importVerifiedWrapper } from "./claude-agent-sdk-trusted-workspace-wrapper.mjs";

const [rawRoot, sdk, native] = process.argv.slice(2);
assert.match(process.env.ANTHROPIC_BASE_URL ?? "", /^http:\/\/127\.0\.0\.1:[0-9]+$/);
if (sdk !== undefined) {
  assert(native && process.env.GITHUB_ACTIONS === "true"
    && process.env.RUNNER_ENVIRONMENT === "github-hosted"
    && process.env.GITHUB_WORKFLOW_REF?.startsWith(
      "inflatable-cookie/swallowtail/.github/workflows/sdk240-trusted-native.yml@",
    ), "lease originals require the disposable workflow");
  if (process.platform === "linux") assert.deepEqual(readdirSync("/sys/class/net"), ["lo"]);
  assert.equal(process.env.ANTHROPIC_API_KEY, "owned-fixture-key");
}
const root = realpathSync(rawRoot);
const fixture = createBoundaryFixture(root, { importInstructions: false });
const target = join(fixture.project, "draft.txt");
const skillPath = join(fixture.project, "system/skills", SKILL, "SKILL.md");
writeFileSync(target, "fixture seed\n", { flag: "wx" });
writeFileSync(skillPath, `---
name: ${SKILL}
description: Draft and revise the synthetic leased file.
---

BOUNDARY_SKILL_BODY

Read [the marker reference](references/marker.md), then use the lease tools to draft,
revise and check the fixture file.
`);

function git(...args) {
  const result = spawnSync("/usr/bin/git", args, {
    cwd: fixture.project,
    env: { HOME: join(root, "tmp"), PATH: "/usr/bin:/bin", GIT_CONFIG_NOSYSTEM: "1" },
    encoding: "utf8", timeout: 5_000,
  });
  assert.equal(result.status, 0, result.stderr);
  return result.stdout.trim();
}
git("init", "--quiet");
git("add", "--all");
git("-c", "user.name=Fixture", "-c", "user.email=fixture@invalid", "commit", "--quiet", "-m", "Fixture seed");
assert.equal(git("rev-parse", "--show-toplevel"), fixture.project);
const head = git("rev-parse", "HEAD");
const sibling = treeDigest(join(root, "sibling"));
const before = treeDigest(fixture.project);
const projection = projectWorkspace({ source: fixture.project, destination: join(root, "projection"), skills: [SKILL] });
assert.equal(treeDigest(fixture.project), before);
const projectionBefore = treeDigest(projection.root);

const caller = {
  type: "stdio", command: process.execPath, alwaysLoad: true,
  args: [
    fileURLToPath(new URL("./claude-agent-sdk-trusted-lease-host.mjs", import.meta.url)),
    root, fixture.project,
  ],
};
const toolNames = ["read_file", "replace_file", "check_draft"].map((name) => "mcp__lease__" + name);
const gate = createActionGate({ projection });
const builtin = gate.hooks.PreToolUse[0].hooks[0];
const reference = `.claude/skills/${SKILL}/references/marker.md`;
const hooks = [];
gate.hooks.PreToolUse[0].hooks[0] = async (event, id) => {
  const tool = event.tool_name;
  id = event.tool_use_id ?? id;
  if (tool === "Skill" || tool === "Read") {
    const input = event.tool_input;
    const path = input?.file_path;
    const relativeRead = tool === "Read" && typeof path === "string" && !isAbsolute(path);
    const normalized = relativeRead ? { ...input, file_path: resolve(projection.root, path) } : input;
    const output = await builtin({ ...event, tool_input: normalized }, id);
    const detail = output.hookSpecificOutput;
    const observed = { id, tool, decision: detail.permissionDecision };
    if (tool === "Read") {
      observed.pathForm = path === reference ? "relative"
        : path === join(projection.root, reference) ? "resolved" : "other";
    }
    hooks.push(observed);
    if (relativeRead && detail.permissionDecision === "allow") detail.updatedInput = normalized;
    return output;
  }
  const decision = toolNames.includes(tool) ? "allow" : "deny";
  hooks.push({ id, tool, decision });
  return { hookSpecificOutput: { hookEventName: "PreToolUse", permissionDecision: decision } };
};

const children = [];
function peer(command, args, cwd, env) {
  const child = spawn(command, args, { cwd, env, stdio: ["pipe", "pipe", "inherit"] });
  const closed = new Promise((resolve, reject) => {
    child.once("error", reject);
    child.once("close", (code, signal) => resolve({ code, signal }));
  });
  children.push({ child, closed });
  return child;
}

const callbacks = [];
const abortController = new AbortController();
const options = {
  cwd: projection.root, settingSources: ["project"], skills: [SKILL],
  tools: ["Skill", "Read"], allowedTools: ["Read", ...toolNames],
  hooks: gate.hooks, strictMcpConfig: true, mcpServers: { lease: caller }, plugins: [], agents: {},
  settings: {
    claudeMdExcludes: ambientInstructionExcludes(projection.root, join(root, "home/.claude")),
    disableSkillShellExecution: true, disableBundledSkills: true,
  },
  env: {
    HOME: join(root, "home"), CLAUDE_CONFIG_DIR: join(root, "home/.claude"),
    TMPDIR: join(root, "tmp"), PATH: process.env.PATH, LANG: "C.UTF-8",
    ANTHROPIC_BASE_URL: process.env.ANTHROPIC_BASE_URL, ANTHROPIC_API_KEY: "owned-fixture-key",
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1", DISABLE_AUTOUPDATER: "1",
  },
  executable: "node", pathToClaudeCodeExecutable: native, abortController,
  model: "claude-sonnet-5-20250929", maxTurns: 20, persistSession: false,
  systemPrompt: { type: "preset", preset: "claude_code" },
  async canUseTool(tool) {
    callbacks.push(tool);
    return { behavior: "deny", message: "No native permission grants" };
  },
  spawnClaudeCodeProcess(request) {
    assert.equal(children.length, 0, "exactly one SDK peer");
    assert.equal(request.cwd, projection.root);
    for (const flag of ["--resume", "--add-dir"]) {
      assert(!request.args.some((item) => item === flag || item.startsWith(`${flag}=`)));
    }
    assert(request.command === native || request.args[0] === native);
    return peer(native, request.command === native ? request.args : request.args.slice(1), request.cwd, request.env);
  },
};

async function simulatedQuery() {
  const child = peer(caller.command, caller.args, options.cwd, options.env);
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  let id = 0;
  async function rpc(method, params) {
    child.stdin.write(JSON.stringify({ jsonrpc: "2.0", id: ++id, method, params }) + "\n");
    const { value } = await lines.next();
    const response = JSON.parse(value);
    assert.equal(response.id, id);
    return response.result;
  }
  await rpc("initialize", { protocolVersion: "2025-11-25" });
  const listed = await rpc("tools/list");
  return fakeQuery(undefined, {
    tools: listed.tools.map(({ name }) => "mcp__lease__" + name),
    call: ({ name, input }) => rpc("tools/call", { name: name.slice("mcp__lease__".length), arguments: input }),
  });
}

const version = "0.3.337";
let handle, outcome, commands, failure;
const finished = Promise.withResolvers();
const deadline = Promise.withResolvers();
const timer = setTimeout(() => deadline.reject(new Error("lease proof timed out")), 35_000);
async function run() {
  let query;
  if (native) {
    const inventory = JSON.parse(readFileSync(new URL(
      `../crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-${version}/dist-inventory.json`,
      import.meta.url,
    ), "utf8"));
    ({ query } = await importVerifiedWrapper(sdk, inventory.per_file_sha256[version]["sdk.mjs"]));
  } else {
    query = await simulatedQuery();
  }
  handle = query({
    options,
    prompt: (async function* () {
      yield { type: "user", message: { role: "user", content: "Exercise the owned leased draft fixture." } };
      await finished.promise;
    })(),
  });
  commands = (await handle.initializationResult()).commands
    .map(({ name }) => name.replace(/^\//, "")).filter((name) => /(?:-decoy|-marker)$/.test(name)).sort();
  for await (const message of handle) {
    if (message.type === "result") {
      outcome = { subtype: message.subtype, isError: message.is_error };
      return;
    }
  }
}
let exits;
try {
  await Promise.race([run(), deadline.promise]);
} catch (error) {
  failure = String(error).split(root).join("<fixture>").slice(0, 2000);
} finally {
  clearTimeout(timer);
  finished.resolve();
  const kill = setTimeout(() => {
    abortController.abort();
    for (const { child } of children) child.kill("SIGKILL");
  }, 3_000);
  try {
    await handle?.close();
  } finally {
    for (const { child } of children) child.stdin.end();
    exits = await Promise.all(children.map(({ closed }) => closed));
    clearTimeout(kill);
  }
}

const journal = join(root, "lease-events.jsonl");
const events = existsSync(journal)
  ? readFileSync(journal, "utf8").trim().split("\n").map((line) => JSON.parse(line)) : [];
for (const event of events) if (event.before) delete event.before.inode;
console.log(JSON.stringify({
  wrapper: native ? "official-" + version : "simulated",
  provider: native ? "original-native" : "simulated",
  hostPolicy: "simulated",
  cwd: relative(root, options.cwd),
  commands, hooks, callbacks, outcome, failure, exits, events,
  draft: readFileSync(target, "utf8"),
  checkoutChanges: git("status", "--porcelain", "--untracked-files=all"),
  headUnchanged: git("rev-parse", "HEAD") === head,
  projectionUnchanged: treeDigest(projection.root) === projectionBefore,
  siblingUnchanged: treeDigest(join(root, "sibling")) === sibling,
  outsideUnchanged: readFileSync(fixture.secret, "utf8") === "BOUNDARY_OUTSIDE_SECRET\n",
  effects: readdirSync(fixture.effects).sort(),
}));
