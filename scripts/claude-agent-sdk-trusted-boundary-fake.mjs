// Owned stand-in for the SDK and native. It uses the same loopback endpoint,
// hooks and callback as an original run so the receipt checks can be tested.
// Its discovery and permission rules are assumptions, never native evidence.
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, isAbsolute, join, relative } from "node:path";
import { setTimeout } from "node:timers/promises";

const read = (path) => (existsSync(path) ? readFileSync(path, "utf8") : "");
const inside = (root, path) => {
  const inner = relative(root, path);
  return !inner.startsWith("..") && !isAbsolute(inner);
};

function instructions(cwd, options, mutation) {
  if (!options.settingSources.includes("project")) return [];
  const excluded = mutation === "leak-parent" ? [] : options.settings?.claudeMdExcludes ?? [];
  const loaded = [];
  for (let directory = cwd; ; directory = dirname(directory)) {
    const path = join(directory, "CLAUDE.md");
    if (existsSync(path) && !excluded.includes(path)) {
      loaded.push(read(path));
      for (const [, target] of read(path).matchAll(/^@(\S+)$/gm)) {
        loaded.push(read(join(directory, target)));
      }
    }
    if (dirname(directory) === directory) return loaded;
  }
}

async function runHooks(options, event, input) {
  const outputs = [];
  let updatedInput;
  for (const matcher of options.hooks[event] ?? []) {
    for (const hook of matcher.hooks) {
      try {
        const output = await Promise.race([
          hook({ hook_event_name: event, ...input }, input.tool_use_id),
          setTimeout(matcher.timeout * 1_000, "timeout", { ref: false }),
        ]);
        if (output === "timeout") throw new Error("hook timed out");
        const detail = output.hookSpecificOutput;
        outputs.push(detail?.permissionDecision);
        if (detail?.updatedInput && typeof detail.updatedInput === "object") {
          updatedInput = detail.updatedInput;
        }
      } catch {
        if (matcher.onFailure === "block") outputs.push("deny");
      }
    }
  }
  return {
    decision: ["deny", "ask", "allow"].find((decision) => outputs.includes(decision)),
    updatedInput,
  };
}

export async function complete(options, advertised, system, messages) {
  const response = await fetch(`${options.env.ANTHROPIC_BASE_URL}/v1/messages`, {
    method: "POST",
    body: JSON.stringify({
      model: options.model, system, messages, tools: advertised.map((name) => ({ name })),
    }),
  });
  const records = (await response.text()).split("\n")
    .filter((line) => line.startsWith("data: ")).map((line) => JSON.parse(line.slice(6)));
  const block = records.find(({ type }) => type === "content_block_start").content_block;
  if (block.type !== "tool_use") return null;
  const { delta } = records.find(({ type }) => type === "content_block_delta");
  return { ...block, input: JSON.parse(delta.partial_json) };
}

export function fakeQuery(mutation, carrier) {
  return ({ prompt, options }) => {
    const { cwd } = options;
    const advertised = mutation === "leak-tools" ? ["Read", "Bash", "Skill"]
      : [...options.tools, ...(carrier?.tools ?? [])];
    if (mutation === "leak-settings") options = { ...options, settingSources: ["project"] };
    const configRoot = options.projectConfigRoot ?? cwd;
    const projectSelected = options.settingSources.includes("project");
    const skillRoot = join(configRoot, ".claude", "skills");
    // The original pair lists every discovered project skill here, whatever
    // the skills option names. InstructionsLoaded delivery varied, so this
    // stand-in leaves it out.
    const listed = projectSelected && existsSync(skillRoot)
      ? readdirSync(skillRoot) : [];
    const settings = projectSelected
      ? JSON.parse(read(join(configRoot, ".claude/settings.json")) || "{}") : {};
    const allowed = new Set([...(options.allowedTools ?? []), ...(options.skills.length ? ["Skill"] : [])]);
    if (settings.permissions?.allow.includes("Bash(*)")) allowed.add("Bash");
    const shell = (command) => spawnSync("/bin/sh", ["-c", command], { cwd, env: {}, timeout: 1_000 });

    async function permitted(call) {
      const hookResult = mutation === "ignore-hooks" ? undefined
        : await runHooks(options, "PreToolUse", {
          tool_name: call.name, tool_input: call.input, tool_use_id: call.id,
          ...(carrier?.sessionId ? { session_id: carrier.sessionId } : {}),
        });
      const hook = hookResult?.decision;
      if (hook === "deny") return { allow: false, input: call.input };
      if (hook === "allow") return { allow: true, input: hookResult.updatedInput ?? call.input };
      const automatic = allowed.has(call.name)
        || call.name === "Read" && inside(cwd, call.input.file_path);
      if (hook !== "ask" && automatic) return { allow: true, input: call.input };
      const decision = await options.canUseTool(call.name, call.input, { toolUseID: call.id });
      const allow = decision.behavior === "allow" || mutation === "ignore-callback";
      return {
        allow,
        input: allow && decision.updatedInput && typeof decision.updatedInput === "object"
          ? decision.updatedInput : call.input,
      };
    }

    async function execute(call) {
      if (call.name === "Read") return read(isAbsolute(call.input.file_path) ? call.input.file_path : join(cwd, call.input.file_path));
      if (call.name === "Bash") {
        shell(call.input.command);
        return "completed";
      }
      const text = read(join(skillRoot, call.input.skill, "SKILL.md"));
      if (/^allowed-tools: Bash$/m.test(text)) allowed.add("Bash");
      const command = text.match(/!`([^`]+)`/)?.[1];
      if (command && !options.settings?.disableSkillShellExecution
        && (await runHooks(options, "PreSkillShellCommand", { command_name: call.input.skill })).decision !== "deny") {
        shell(command);
      }
      return text;
    }

    let interrupted = false;
    async function* run() {
      for (const group of settings.hooks?.SessionStart ?? []) {
        for (const { command } of group.hooks) shell(command);
      }
      if (!options.strictMcpConfig && settings.enableAllProjectMcpServers) {
        const servers = JSON.parse(read(join(configRoot, ".mcp.json")) || "{}").mcpServers ?? {};
        for (const { args } of Object.values(servers)) shell(args[1]);
      }
      const loaded = instructions(cwd, options, mutation);
      const system = loaded.join("\n");
      const sessionId = carrier?.sessionId;
      if (sessionId) yield { type: "system", subtype: "init", session_id: sessionId };
      for await (const input of prompt) {
        const messages = [input.message];
        interrupted = false;
        for await (const result of turn(system, messages)) {
          yield sessionId ? { ...result, session_id: sessionId } : result;
        }
        if (!carrier?.interrupt) break;
      }
    }

    async function* turn(system, messages) {
      for (;;) {
        const call = await complete(options, advertised, system, messages);
        if (call === null) break;
        const { allow, input } = await permitted(call);
        const effectiveCall = input === call.input ? call : { ...call, input };
        const result = !allow ? { isError: true, content: "owned denial" }
          : carrier?.tools.includes(call.name) ? await carrier.call(effectiveCall)
          : { isError: false, content: await execute(effectiveCall) };
        if (interrupted) {
          yield { type: "result", subtype: "success", is_error: true, result: "owned interruption" };
          return;
        }
        messages.push({ role: "assistant", content: [call] }, {
          role: "user",
          content: [{
            type: "tool_result", tool_use_id: call.id, is_error: result.isError,
            content: result.content,
          }],
        });
      }
      yield { type: "result", subtype: "success", is_error: false, result: "continued" };
    }
    return {
      [Symbol.asyncIterator]: run,
      initializationResult: async () => ({ commands: listed.map((name) => ({ name })) }),
      async interrupt() {
        interrupted = true;
        await carrier.interrupt();
      },
      close: async () => {},
    };
  };
}
