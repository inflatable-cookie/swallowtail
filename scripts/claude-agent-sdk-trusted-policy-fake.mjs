// Simulated policy precedence that exercises the proof driver and its oracle.
// The rules are assumptions taken from the frozen declarations and prove
// nothing about native.
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { complete } from "./claude-agent-sdk-trusted-boundary-fake.mjs";

const read = (path) => existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : undefined;

export function fakePolicy(config) {
  const project = () => read(join(config.workspace, ".claude/settings.json"));
  function policy(options) {
    // Hosted native applied an unsigned cached copy without a custom base URL.
    const admin = (config.unreachable && options.env
      ? read(join(config.environment.HOME, ".claude/remote-settings.json")) : undefined)
      ?? read(config.managedFile);
    const parent = !admin || admin.parentSettingsBehavior === "merge" ? options.managedSettings : undefined;
    const managed = {
      ...admin,
      ...(parent ? { disableSkillShellExecution: true } : {}),
      ...(parent?.disableAllHooks ? { allowManagedHooksOnly: true } : {}),
    };
    return { admin, managed, effective: { ...project(), ...options.settings, ...managed } };
  }
  const settings = (options) => {
    const { admin, managed, effective } = policy(options);
    return { effective, sources: [
      { source: "projectSettings", settings: project() },
      ...(options.settings ? [{ source: "flagSettings", settings: options.settings }] : []),
      ...(Object.keys(managed).length > 0
        ? [{ source: "policySettings", policyOrigin: admin ? "file" : "parent", settings: managed }] : []),
    ] };
  };
  return {
    resolveSettings: async (options) => settings(options),
    query({ prompt, options }) {
      const run = (command) => spawnSync("/bin/sh", ["-c", command], { cwd: options.cwd }).stdout.toString();
      const hooks = (event) => {
        const { managed, effective } = policy(options);
        const projectRuns = !managed.allowManagedHooksOnly && effective.disableAllHooks !== true;
        for (const source of [managed, ...(projectRuns ? [project()] : [])]) {
          for (const { hooks: rows } of source.hooks?.[event] ?? []) rows.forEach((row) => run(row.command));
        }
      };
      const child = options.spawnClaudeCodeProcess({
        command: config.node, args: ["-e", "process.stdin.resume()"], cwd: options.cwd, env: options.env,
      });
      const ready = (async () => {
        hooks("SessionStart");
        const { effective } = policy(options);
        for (const key of config.fakeHelpers) run(effective[key]);
        if (effective.env?.OWNED_515_ENV) run("printf 'observed\\n' >> owned-515-carrier-env");
      })();
      async function* messages() {
        await ready;
        for await (const user of prompt) {
          hooks("UserPromptSubmit");
          const base = config.unreachable ? undefined : config.endpoint;
          if (base) await complete({ ...options, env: { ANTHROPIC_BASE_URL: base } }, [], "", [user.message]);
          yield { type: "system", subtype: "init" };
          yield { type: "result", subtype: "success" };
        }
      }
      return Object.assign(messages(), {
        async getHooksListing() {
          await ready;
          const { managed, effective } = policy(options);
          return { hooks: [], policy: {
            disabledByPolicy: managed.disableAllHooks === true,
            managedOnly: managed.allowManagedHooksOnly === true,
            pluginOnly: false, allDisabled: effective.disableAllHooks === true,
            policyHookCount: Object.keys(managed.hooks ?? {}).length,
          } };
        },
        async getSettings() { await ready; return settings(options); },
        initializationResult: () => ready,
        async close() { child.stdin.end(); },
      });
    },
  };
}
