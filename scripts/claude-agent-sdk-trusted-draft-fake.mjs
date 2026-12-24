// Simulated native behavior for testing the endpoint and evidence assertions.
import { spawnSync } from "node:child_process";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import assert from "node:assert/strict";
import { complete } from "./claude-agent-sdk-trusted-boundary-fake.mjs";

export function fakeDraftQuery({ prompt, options }, observed = null, init = null) {
  const { cwd, tools, env } = options;
  const project = options.settingSources.includes("project");
  const skillRoot = join(cwd, ".claude/skills");
  const commands = project ? readdirSync(skillRoot).map((name) => ({ name })) : [];
  let system = project ? readFileSync(join(cwd, "CLAUDE.md"), "utf8") : "";
  if (system.includes("@AGENTS.md")) system += readFileSync(join(cwd, "AGENTS.md"), "utf8");

  async function execute(call) {
    const input = call.input;
    if (call.name === "Read") return readFileSync(input.file_path, "utf8");
    if (call.name === "Write") writeFileSync(input.file_path, input.content);
    if (call.name === "Edit") {
      const previous = readFileSync(input.file_path, "utf8");
      if (!previous.includes(input.old_string)) throw new Error("owned edit did not match draft");
      writeFileSync(input.file_path, previous.replace(input.old_string, input.new_string));
    }
    if (call.name === "Skill") return `Launching skill: ${input.skill}`;
    if (call.name === "Bash") {
      const [script, phase] = input.command.split(" ");
      if (script !== "./verify.sh" || !["draft", "revised", "denied"].includes(phase)) {
        throw new Error("unexpected owned verifier command");
      }
      const result = spawnSync(script, [phase], { cwd, env, encoding: "utf8", timeout: 1_000 });
      if (result.status !== 0) throw new Error(result.stderr || "owned verifier failed");
      return result.stdout;
    }
    return "completed";
  }

  async function* run() {
    const messages = [];
    for await (const user of prompt) {
      observed?.stdin.write(JSON.stringify(user) + "\n");
      if (init && messages.length === 0) yield init;
      messages.push(user.message);
      for (;;) {
        const call = await complete(options, tools, system, messages);
        if (!call) break;
        let content, isError = false;
        if (observed) yield { type: "assistant", message: { content: [call] } };
        const permitted = (observed ? ["Bash"] : ["Bash", "Skill"]).includes(call.name)
          ? await options.canUseTool(call.name, call.input, { toolUseID: call.id })
          : { behavior: "allow" };
        try {
          if (permitted.behavior === "deny") throw new Error(permitted.message);
          content = await execute(call);
        } catch (error) {
          content = String(error);
          isError = true;
        }
        const returned = {
          role: "user", content: [{
            type: "tool_result", tool_use_id: call.id, content, is_error: isError,
          }],
        };
        messages.push({ role: "assistant", content: [call] }, returned);
        if (observed) yield { type: "user", message: returned };
        if (call.name === "Skill" && !isError) {
          const base = join(skillRoot, call.input.skill);
          const text = readFileSync(join(base, "SKILL.md"), "utf8");
          messages.push({ role: "user", content: observed ? `Base directory for this skill: ${base}\n\n${text}` : text });
        }
      }
      if (observed) yield { type: "assistant", message: { content: [{ type: "text", text: "continued" }] } };
      const result = { type: "result", subtype: "success", is_error: false, session_id: "owned-draft-session" };
      observed?.stdin.write(JSON.stringify({ fixtureResult: result }) + "\n");
      yield { ...result, result: "continued", usage: { input_tokens: 16, output_tokens: 4 } };
    }
  }

  return { initializationResult: async () => ({ commands }), [Symbol.asyncIterator]: run, close() {} };
}

// Exercises the shipped sidecar and public consumer with a simulated SDK.
// Its rule emulation and filesystem effects carry no frozen-native claim.
export function query({ prompt, options }) {
  const config = JSON.parse(readFileSync(process.argv[2], "utf8"));
  assert(config.ownedFake && config.preparedDraft);
  const trusted = config.case === "trusted-draft";
  assert.deepEqual(options.settingSources, trusted ? ["project"] : []);
  assert.deepEqual(options.skills, trusted ? undefined : []);
  assert.equal(options.systemPrompt, undefined);
  assert.equal(options.allowedTools, undefined);
  assert.deepEqual(options.plugins, []);
  for (const key of ["agents", "hooks", "mcpServers"]) assert.deepEqual(options[key], {});
  assert.equal(options.strictMcpConfig, true);
  assert.equal(options.persistSession, false);
  const commands = trusted ? readdirSync(join(options.cwd, ".claude/skills")) : [];
  const init = { type: "system", subtype: "init", cwd: options.cwd, model: options.model,
    session_id: "owned-draft-session", tools: options.tools, permissionMode: options.permissionMode,
    slash_commands: commands };
  const child = options.spawnClaudeCodeProcess({
    command: options.pathToClaudeCodeExecutable, cwd: options.cwd, env: options.env,
    args: ["-e", `
      console.log(process.argv[1]);
      const lines = require("node:readline").createInterface({ input: process.stdin });
      lines.on("line", (line) => {
        const result = JSON.parse(line).fixtureResult;
        if (result) console.log(JSON.stringify(result));
      });`, "--", JSON.stringify(init),
      `--setting-sources=${options.settingSources.join(",")}`, `--tools=${options.tools.join(",")}`,
      "--permission-mode", options.permissionMode, "--permission-prompt-tool=stdio",
      "--no-session-persistence"],
  });
  const fixture = fakeDraftQuery({ prompt, options: { ...options,
    env: { ...options.env, ANTHROPIC_BASE_URL: config.environment.ANTHROPIC_BASE_URL } },
  }, child, init);
  return Object.assign(fixture[Symbol.asyncIterator](), {
    initializationResult: fixture.initializationResult,
    supportedModels: async () => [{ value: options.model }],
    accountInfo: async () => ({ apiProvider: "firstParty" }),
    close: () => child.stdin.end(),
  });
}
