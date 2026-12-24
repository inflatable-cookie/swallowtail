// Simulated native behavior for testing the endpoint and evidence assertions.
import { spawnSync } from "node:child_process";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { complete } from "./claude-agent-sdk-trusted-boundary-fake.mjs";

export function fakeDraftQuery({ prompt, options }) {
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
      messages.push(user.message);
      for (;;) {
        const call = await complete(options, tools, system, messages);
        if (!call) break;
        let content, isError = false;
        const permitted = ["Bash", "Skill"].includes(call.name)
          ? await options.canUseTool(call.name, call.input, { toolUseID: call.id })
          : { behavior: "allow" };
        try {
          if (permitted.behavior === "deny") throw new Error(permitted.message);
          content = await execute(call);
        } catch (error) {
          content = String(error);
          isError = true;
        }
        messages.push({ role: "assistant", content: [call] }, {
          role: "user", content: [{
            type: "tool_result", tool_use_id: call.id, content, is_error: isError,
          }],
        });
        if (call.name === "Skill" && !isError) {
          messages.push({ role: "user", content: readFileSync(join(skillRoot, call.input.skill, "SKILL.md"), "utf8") });
        }
      }
      yield { type: "result", subtype: "success", is_error: false, session_id: "owned-draft-session" };
    }
  }

  return { initializationResult: async () => ({ commands }), [Symbol.asyncIterator]: run, close() {} };
}
