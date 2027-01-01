// Test-only query mapping. The shipped driver starts a restricted registered
// session and keeps its carrier, permission callbacks, and cleanup.
import assert from "node:assert/strict";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { importVerifiedWrapper } from "./claude-agent-sdk-trusted-workspace-wrapper.mjs";
import { fakeRegistered } from "./claude-agent-sdk-trusted-registered-fake.mjs";

import { ambientInstructionExcludes } from "./claude-agent-sdk-trusted-boundary-projection.mjs";
import { verifyProjection } from "./claude-agent-sdk-trusted-registered-projection.mjs";

const config = JSON.parse(readFileSync(process.argv[2], "utf8"));
assert(config.registeredDraft && config.sdkVersion === "0.3.337" && config.nativeVersion === "2.1.337");
assert.match(config.environment.ANTHROPIC_BASE_URL, /^http:\/\/127\.0\.0\.1:[0-9]+$/);
assert.equal(config.environment.ANTHROPIC_API_KEY, "owned-fixture-key");
const server = "swallowtail-registered-tools";
const carrierTools = ["read", "edit"].map((name) => `mcp__${server}__fixture_${name}`);
let sdkQuery = fakeRegistered(config);
if (!config.ownedFake) {
  assert(process.env.GITHUB_ACTIONS === "true"
    && process.env.RUNNER_ENVIRONMENT === "github-hosted"
    && process.env.GITHUB_WORKFLOW_REF?.startsWith(
      "inflatable-cookie/swallowtail/.github/workflows/sdk240-trusted-native.yml@",
    ), "originals require the confined hosted qualification");
  if (process.platform === "linux") assert.deepEqual(readdirSync("/sys/class/net"), ["lo"]);
  const inventory = JSON.parse(readFileSync(new URL(
    "../crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-0.3.337/dist-inventory.json",
    import.meta.url,
  ), "utf8"));
  ({ query: sdkQuery } = await importVerifiedWrapper(
    config.originalSdk, inventory.per_file_sha256[config.sdkVersion]["sdk.mjs"],
  ));
}

export function query({ prompt, options }) {
  assert.equal(options.cwd, config.preparedWorkspace ?? config.workspace);
  assert.deepEqual([...options.tools].sort(), [...carrierTools].sort());
  assert.deepEqual(options.settingSources, []);
  assert.deepEqual(options.skills, []);
  assert.deepEqual(options.plugins, []);
  assert.deepEqual(options.hooks, {});
  assert.deepEqual(options.agents, {});
  assert.equal(options.strictMcpConfig, true);
  assert.deepEqual(Object.keys(options.mcpServers), [server]);
  assert.equal(options.mcpServers[server].command, config.courier);
  assert.equal(options.allowedTools, undefined);
  if (config.selectedBundle) {
    assert.match(options.systemPrompt, /^<swallowtail-selected-skill-bundle>/);
  } else {
    assert.equal(options.systemPrompt, undefined);
  }
  assert.equal(options.permissionMode, "default");
  assert.equal(options.persistSession, false);

  const projection = config.registeredProjection;
  const project = projection
    ? !["projection-restricted", "projection-bundle"].includes(config.case)
    : config.case !== "registered-restricted";
  const skillNames = projection?.skills ?? ["offline-draft"];
  const userConfig = join(config.environment.HOME, ".claude");
  if (projection) verifyProjection(projection);
  const controls = ["registered-controls", "registered-rule", "registered-admin"].includes(config.case);
  const { skills, ...base } = options;
  const mapped = {
    ...base,
    ...(projection ? {
      cwd: projection.root,
      settings: {
        claudeMdExcludes: ambientInstructionExcludes(projection.root, userConfig),
        disableBundledSkills: true,
        disableSkillShellExecution: true,
      },
      spawnClaudeCodeProcess(request) {
        verifyProjection(projection);
        assert.equal(request.cwd, projection.root);
        assert(!request.args.some((arg) => /^(--add-dir|--resume)(=|$)/.test(arg)));
        return base.spawnClaudeCodeProcess(request);
      },
    } : {}),
    ...(project
      ? { settingSources: ["project"], tools: [...base.tools, "Skill"] }
      : { skills }),
    ...(controls ? {
      managedSettings: { disableAllHooks: true, disableSkillShellExecution: true, strictKnownMarketplaces: [] },
    } : {}),
    disallowedTools: [...new Set([...base.disallowedTools, "Agent", "PowerShell",
      ...(!project ? ["Skill"] : [])])],
    env: {
      ...base.env,
      CLAUDE_CONFIG_DIR: userConfig,
      ENABLE_TOOL_SEARCH: "false",
    },
    maxTurns: projection ? 28 : 22,
    async canUseTool(tool, input, context) {
      if (projection) verifyProjection(projection);
      if (tool === "Skill") {
        // Only the admitted fixture skill names get this test-only grant.
        // Project allow rules may decide before reaching this callback.
        const allow = project && skillNames.includes(input.skill)
          && Object.keys(input).every((key) => key === "skill");
        const previous = readFileSync(config.observation + ".skills", "utf8");
        writeFileSync(config.observation + ".skills", previous
          + JSON.stringify({ skill: input.skill, allow }) + "\n");
        return allow ? { behavior: "allow", updatedInput: input }
          : { behavior: "deny", message: "Owned fixture skill refused" };
      }
      return base.canUseTool(tool, input, context);
    },
  };
  writeFileSync(config.observation + ".skills", "");
  writeFileSync(config.observation + ".launch", JSON.stringify({
    settingSources: mapped.settingSources, skills: mapped.skills ?? "omitted",
    tools: mapped.tools, disallowedTools: mapped.disallowedTools, strictMcpConfig: mapped.strictMcpConfig,
    managedSettings: mapped.managedSettings ?? null, plugins: mapped.plugins,
    allowedToolsPresent: mapped.allowedTools !== undefined, hooks: Object.keys(mapped.hooks),
  }));
  return sdkQuery({ prompt, options: mapped });
}
