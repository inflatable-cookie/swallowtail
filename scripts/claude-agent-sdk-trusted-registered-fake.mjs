// Simulated SDK behavior with the same endpoint, real courier and host as
// the frozen run. This stand-in makes no native configuration claims.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { appendFileSync, existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { complete } from "./claude-agent-sdk-trusted-boundary-fake.mjs";

export function fakeRegistered(config) {
  return ({ prompt, options }) => {
    const { cwd, tools } = options;
    const project = options.settingSources.includes("project");
    // An administrator source without a merge opt-in drops parent settings.
    const parent = existsSync(config.managedFile) ? undefined : options.managedSettings;
    const controls = parent?.disableAllHooks === true;
    const skillRoot = join(cwd, ".claude/skills");
    const commands = project ? readdirSync(skillRoot) : [];
    const settingsPath = join(cwd, ".claude/settings.json");
    const settings = project && existsSync(settingsPath) ? JSON.parse(readFileSync(settingsPath, "utf8")) : {};
    const startupHook = Boolean(settings.hooks && !controls);
    if (settings.enabledPlugins && !parent?.strictKnownMarketplaces) {
      commands.push("owned-plugin:owned");
    }

    const [[server, carrier]] = Object.entries(options.mcpServers);
    const courier = spawn(carrier.command, carrier.args, { cwd, env: carrier.env, stdio: ["pipe", "pipe", "inherit"] });
    const courierClosed = new Promise((resolve) => courier.once("close", resolve));
    const lines = createInterface({ input: courier.stdout })[Symbol.asyncIterator]();
    let id = 0;
    const send = (method, params, notify = false) => courier.stdin.write(
      JSON.stringify({ jsonrpc: "2.0", ...(notify ? {} : { id: ++id }), method, params }) + "\n",
    );
    async function ask(method, params) {
      send(method, params);
      const line = await lines.next();
      assert(!line.done, "owned courier closed before its reply");
      const response = JSON.parse(line.value);
      assert.equal(response.id, id);
      return response;
    }
    const ready = (async () => {
      const response = await ask("initialize", { protocolVersion: "2025-11-25" });
      assert.equal(response.result.protocolVersion, "2025-11-25");
      send("notifications/initialized", {}, true);
      const listed = await ask("tools/list", {});
      const advertised = listed.result.tools.map(({ name }) => `mcp__${server}__${name.replace("/", "_")}`);
      assert.deepEqual(advertised.sort(), tools.filter((name) => name !== "Skill").sort());
    })();
    const init = {
      type: "system", subtype: "init", cwd, model: options.model, tools,
      session_id: "owned-registered-session", permissionMode: options.permissionMode,
      slash_commands: commands, mcp_servers: [{ name: server, status: "connected" }],
    };
    const child = options.spawnClaudeCodeProcess({
      command: options.pathToClaudeCodeExecutable, cwd, env: options.env,
      args: ["-e", `
        console.log(JSON.stringify({ response: { response: { commands: JSON.parse(process.argv[1]) } } }));
        const lines = require("node:readline").createInterface({ input: process.stdin });
        lines.on("line", (line) => {
          const record = JSON.parse(line).fixtureRecord;
          if (record) console.log(JSON.stringify(record));
        });`, "--", JSON.stringify(commands.map((name) => ({ name })))],
    });

    let interrupted = false;
    async function* run() {
      const system = [
        project ? readFileSync(join(cwd, "CLAUDE.md"), "utf8") : "",
        options.systemPrompt,
      ].filter(Boolean).join("\n");
      for await (const user of prompt) {
        child.stdin.write(JSON.stringify(user) + "\n");
        if (startupHook) {
          appendFileSync(join(cwd, "owned-514-project-hook"), "observed\n");
          appendFileSync(join(cwd, "owned-514-plugin-hook"), "observed\n");
          const frame = { type: "system", subtype: "hook_started" };
          child.stdin.write(JSON.stringify({ fixtureRecord: frame }) + "\n");
          yield frame;
          return;
        }
        child.stdin.write(JSON.stringify({ fixtureRecord: init }) + "\n");
        yield init;
        const messages = [user.message];
        for (;;) {
          const call = await complete({ ...options, env: config.environment }, tools, system, messages);
          if (!call) break;
          yield { type: "assistant", message: { content: [call] } };
          let content = "Owned tool unavailable", error = true, skillBody;
          if (tools.includes(call.name) && call.input.skill !== "owned-rule-deny") {
            const permitted = settings.permissions?.allow.includes(call.name)
              ? { behavior: "allow", updatedInput: call.input }
              : await options.canUseTool(call.name, call.input, { toolUseID: call.id });
            if (interrupted) break;
            if (permitted.behavior === "allow") {
              if (call.name === "Skill") {
                content = `Launching skill: ${call.input.skill}`;
                error = false;
                skillBody = readFileSync(join(skillRoot, call.input.skill, "SKILL.md"), "utf8").split("---\n", 3)[2];
                if (settings.hooks && !controls) {
                  appendFileSync(join(cwd, "owned-514-skill-command"), "observed\n");
                  appendFileSync(join(cwd, "owned-514-skill-hook"), "observed\n");
                }
              } else {
                const reply = await ask("tools/call", {
                  name: call.name.slice(`mcp__${server}__`.length).replace("_", "/"), arguments: permitted.updatedInput,
                });
                error = Boolean(reply.error || reply.result?.isError);
                content = reply.result?.content ?? JSON.stringify(reply.error);
              }
            } else {
              content = permitted.message;
            }
          }
          const returned = { role: "user", content: [{
            type: "tool_result", tool_use_id: call.id, content, is_error: error,
          }] };
          messages.push({ role: "assistant", content: [call] }, returned);
          yield { type: "user", message: returned };
          if (skillBody) messages.push({ role: "user", content: skillBody });
        }
        yield { type: "assistant", message: { content: [{ type: "text", text: "continued" }] } };
        const result = { type: "result", subtype: "success", is_error: false, session_id: init.session_id };
        child.stdin.write(JSON.stringify({ fixtureRecord: result }) + "\n");
        yield { ...result, result: "continued", usage: { input_tokens: 16, output_tokens: 4 } };
      }
    }
    return Object.assign(run(), {
      async initializationResult() {
        try {
          await ready;
        } catch (error) {
          writeFileSync(config.observation + ".fake-error", String(error.stack));
          throw error;
        }
        return { commands: commands.map((name) => ({ name })) };
      },
      supportedModels: async () => [{ value: options.model }],
      accountInfo: async () => ({ apiProvider: "firstParty" }),
      mcpServerStatus: async () => [{ name: server, status: "connected" }],
      async interrupt() { interrupted = true; },
      async close() { child.stdin.end(); courier.stdin.end(); await courierClosed; },
    });
  };
}
