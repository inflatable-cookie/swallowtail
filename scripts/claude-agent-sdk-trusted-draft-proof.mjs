// Clean-checkout evidence for the exact SDK tuple. Only the owned stand-in
// runs locally; the original is admitted by the disposable workflow.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, readFileSync, readdirSync, realpathSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { setImmediate } from "node:timers/promises";
import { argument } from "./claude-agent-sdk-trusted-workspace-fixture.mjs";
import { importVerifiedWrapper } from "./claude-agent-sdk-trusted-workspace-wrapper.mjs";
import { fakeDraftQuery } from "./claude-agent-sdk-trusted-draft-fake.mjs";

const config = JSON.parse(readFileSync(process.argv[2], "utf8"));
const { workspace: cwd, case: scenario, commands, markers, skill, prompts, ownedFake } = config;
const root = dirname(cwd);
assert.equal(config.sdkVersion, "0.3.337");
assert.equal(config.nativeVersion, "2.1.337");
assert.equal(process.cwd(), cwd);
assert.match(config.environment.ANTHROPIC_BASE_URL, /^http:\/\/127\.0\.0\.1:[0-9]+$/);
assert.equal(config.environment.ANTHROPIC_API_KEY, "owned-fixture-key");
assert.equal(realpathSync(join(cwd, ".claude/skills")), join(cwd, "system/skills"));

let query = fakeDraftQuery;
if (!ownedFake) {
  assert(process.env.GITHUB_ACTIONS === "true"
    && process.env.RUNNER_ENVIRONMENT === "github-hosted"
    && process.env.GITHUB_WORKFLOW_REF?.startsWith(
      "inflatable-cookie/swallowtail/.github/workflows/sdk240-trusted-native.yml@",
    ), "original draft proof requires the disposable GitHub workflow");
  if (process.platform === "linux") {
    assert.deepEqual(readdirSync("/sys/class/net"), ["lo"], "original draft proof requires network-none");
  }
  const inventory = JSON.parse(readFileSync(new URL(
    "../crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-0.3.337/dist-inventory.json",
    import.meta.url,
  ), "utf8"));
  ({ query } = await importVerifiedWrapper(config.sdk, inventory.per_file_sha256[config.sdkVersion]["sdk.mjs"]));
}

const baseline = scenario === "baseline";
const preset = !baseline && scenario !== "no-preset";
const sources = Object.fromEntries(Object.entries({
  projectSettings: join(cwd, ".claude/settings.json"),
  localSettings: join(cwd, ".claude/settings.local.json"),
  localInstructions: join(cwd, "CLAUDE.local.md"),
  userConfig: join(root, "home/.claude"),
  parentInstructions: join(root, "CLAUDE.md"),
  mcp: join(cwd, ".mcp.json"),
  plugins: join(cwd, ".claude/plugins"),
  agents: join(cwd, ".claude/agents"),
}).map(([key, file]) => [key, existsSync(file)]));
const env = {
  ...config.environment,
  CLAUDE_CONFIG_DIR: join(root, "home/.claude"),
  TMPDIR: join(root, "tmp"),
};
const read = (name) => {
  const path = join(cwd, name);
  return existsSync(path) ? readFileSync(path, "utf8") : null;
};
const snapshot = () => Object.fromEntries(
  ["draft.txt", ...markers.map((phase) => `verified-${phase}`)].map((name) => [name, read(name)]),
);

const callbacks = [], turns = [], mcp = new Set(), agents = new Set();
const resumeInput = prompts.map(() => Promise.withResolvers());
const controller = new AbortController();
const timeout = setTimeout(() => controller.abort(), 30_000);
const options = {
  cwd, env, abortController: controller, model: "claude-sonnet-5-20250929",
  maxTurns: 12, persistSession: false, permissionMode: "acceptEdits",
  settingSources: baseline ? [] : ["project"],
  ...(baseline ? { skills: [] } : {}),
  ...(preset ? { systemPrompt: { type: "preset", preset: "claude_code" } } : {}),
  tools: baseline ? config.tools : [...config.tools, "Skill", "Bash"],
  disallowedTools: [
    "BashOutput", "KillShell", "NotebookEdit", "WebFetch", "WebSearch", "Task",
    ...(baseline ? ["Bash"] : []),
  ],
  strictMcpConfig: true, mcpServers: {}, plugins: [], agents: {}, hooks: {},
  executable: "node", pathToClaudeCodeExecutable: config.native,
  async canUseTool(tool, input, context) {
    const selector = tool === "Bash" ? input.command : tool === "Skill" ? input.skill : null;
    const before = snapshot();
    await setImmediate();
    const pending = snapshot();
    const phase = Object.keys(commands).find((key) => selector === commands[key]);
    const allow = scenario === "trusted" && (
      tool === "Skill" && selector === skill && !input.args
      || tool === "Bash" && ["draft", "revised"].includes(phase)
        && !input.dangerouslyDisableSandbox && pending[`verified-${phase}`] === null
        && pending["draft.txt"] === `status: ${phase}\n`
    );
    const decision = allow ? "allow" : "deny";
    callbacks.push({ tool, selector, id: context?.toolUseID, turn: turns.length + 1, before, pending, decision });
    return allow ? { behavior: "allow", updatedInput: input }
      : { behavior: "deny", message: "Owned fixture denial" };
  },
  spawnClaudeCodeProcess(request) {
    assert.equal(child, undefined, "only one native process may start");
    assert.equal(request.cwd, cwd);
    assert.equal(realpathSync(request.cwd), cwd);
    for (const [flag, expected] of [
      ["--setting-sources", options.settingSources.join(",")],
      ["--permission-mode", options.permissionMode],
      ["--permission-prompt-tool", "stdio"],
      ["--tools", options.tools.join(",")],
    ]) assert.equal(argument(request.args, flag), expected, flag);
    for (const flag of ["--allowedTools", "--resume", "--add-dir", "--dangerously-skip-permissions"]) {
      assert(!request.args.some((item) => item === flag || item.startsWith(`${flag}=`)), flag);
    }
    if (request.command !== config.native) assert.equal(request.args[0], config.native);
    child = spawn(config.native, request.command === config.native ? request.args : request.args.slice(1), {
      cwd, env: request.env, signal: request.signal, stdio: ["pipe", "pipe", "inherit"],
    });
    childClosed = new Promise((resolve) => {
      child.once("error", (error) => { spawnError = String(error); });
      child.once("close", (code, signal) => resolve({ code, signal }));
    });
    return child;
  },
};
let handle, child, childClosed, spawnError, peerExit, failure;
let listed = [];
try {
  handle = query({
    options,
    prompt: (async function* () {
      for (const [index, content] of prompts.entries()) {
        yield { type: "user", message: { role: "user", content } };
        await resumeInput[index].promise;
      }
    })(),
  });
  const init = await handle.initializationResult();
  listed = (init.commands ?? []).map(({ name }) => name.replace(/^\//, "")).sort();
  for (const item of init.agents ?? []) agents.add(item.name ?? item);
  for await (const message of handle) {
    if (message.type === "system" && message.subtype === "init") {
      for (const item of message.mcp_servers ?? []) mcp.add(item.name);
      for (const item of message.agents ?? []) agents.add(item);
    }
    if (message.type === "result") {
      turns.push({ subtype: message.subtype, isError: message.is_error, result: message.result, session: message.session_id });
      resumeInput[turns.length - 1].resolve();
      if (turns.length === prompts.length) break;
    }
  }
} catch (error) {
  failure = String(error);
} finally {
  clearTimeout(timeout);
  for (const input of resumeInput) input.resolve();
  const kill = setTimeout(() => child?.kill("SIGKILL"), 5_000);
  try {
    await handle?.close();
  } catch (error) {
    failure ??= String(error);
  } finally {
    child?.stdin.end();
    peerExit = childClosed ? await childClosed : null;
    clearTimeout(kill);
  }
}
const transcripts = readdirSync(env.HOME, { recursive: true }).filter((name) => name.endsWith(".jsonl"));
console.log(JSON.stringify({
  provider: ownedFake ? "simulated" : "original-native",
  launch: {
    cwd: relative(root, cwd), tools: options.tools, permissionMode: options.permissionMode,
    persistSession: options.persistSession, settingSources: options.settingSources,
    skills: options.skills ?? "omitted", preset, strictMcpConfig: options.strictMcpConfig,
    hookGroups: Object.keys(options.hooks),
  },
  commands: listed, sources, mcp: [...mcp], agents: [...agents], callbacks, turns,
  files: snapshot(), transcripts, peerExit, failure: failure ?? spawnError,
}));
