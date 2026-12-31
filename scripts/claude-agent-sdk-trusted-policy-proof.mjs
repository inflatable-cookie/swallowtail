// Effective-policy probe for the controlled registered-only project mapping.
// It asks native for its own policy at the first moment the SDK allows and
// records which owned markers already exist when each answer arrives.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { fakePolicy } from "./claude-agent-sdk-trusted-policy-fake.mjs";
import { importVerifiedWrapper } from "./claude-agent-sdk-trusted-workspace-wrapper.mjs";

const config = JSON.parse(readFileSync(process.argv[2], "utf8"));
assert(config.sdkVersion === "0.3.337" && config.nativeVersion === "2.1.337");
const server = "swallowtail-registered-tools";
const carrierTool = `mcp__${server}__echo`;

let sdk = fakePolicy(config);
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
  sdk = await importVerifiedWrapper(config.sdk, inventory.per_file_sha256[config.sdkVersion]["sdk.mjs"]);
}

const timeline = [], messages = [], callbacks = [];
const native = { stderr: "" };
function effects() {
  return config.markers.filter((name) => existsSync(join(config.workspace, `owned-515-${name}`)));
}
const POLICY_KEYS = [
  "allowManagedHooksOnly", "disableAllHooks", "disableSkillShellExecution", "strictKnownMarketplaces",
  "parentSettingsBehavior", "apiKeyHelper", "otelHeadersHelper", "awsAuthRefresh", "awsCredentialExport",
  "gcpAuthRefresh", "env",
];
const pick = (settings = {}) => Object.fromEntries(
  POLICY_KEYS.filter((key) => key in settings).map((key) => [key, settings[key]]),
);
const settingsView = (value) => ({
  keys: Object.keys(value).sort(),
  effective: pick(value.effective),
  sources: (value.sources ?? []).map(({ source, policyOrigin, settings }) => ({
    source, ...(policyOrigin ? { policyOrigin } : {}), keys: Object.keys(settings ?? {}).sort(),
  })),
  ...(value.machinePolicy ? { machinePolicy: value.machinePolicy } : {}),
  ...(value.errors ? { errors: value.errors } : {}),
  // Internal and undeclared by the public types. Recorded, never relied on.
  ...(value.served_settings_state ? { servedState: value.served_settings_state } : {}),
  ...(value.applied?.apiProvider ? { apiProvider: value.applied.apiProvider } : {}),
});
const hooksView = ({ policy, hooks, errors }) => ({
  policy, ...(errors ? { errors } : {}),
  hooks: hooks.map(({ event, source, disabled }) => ({ event, source, disabled: disabled === true })),
});
async function observe(phase, promise, view, milliseconds = 15000) {
  const abort = new AbortController();
  const row = { phase };
  try {
    const value = await Promise.race([
      promise,
      delay(milliseconds, undefined, { signal: abort.signal }).then(() => { throw new Error("probe deadline"); }),
    ]);
    row.value = view(value);
  } catch (error) {
    row.error = String(error.message).slice(0, 1024);
  } finally {
    abort.abort();
  }
  row.effects = effects();
  timeline.push(row);
  return row;
}

const { managedSettings, flagSettings } = config;
await observe("client-resolver", sdk.resolveSettings({
  cwd: config.workspace, settingSources: ["project"], ...(managedSettings ? { managedSettings } : {}),
}), settingsView);

let release;
const released = new Promise((resolve) => { release = resolve; });
async function* prompt() {
  if (await released) {
    yield { type: "user", session_id: "", parent_tool_use_id: null,
      message: { role: "user", content: config.prompt } };
  }
}
const query = sdk.query({
  prompt: prompt(),
  options: {
    cwd: config.workspace,
    model: "claude-sonnet-5-20250929",
    executable: "node",
    pathToClaudeCodeExecutable: config.native,
    env: config.environment,
    settingSources: ["project"],
    plugins: [], agents: {}, hooks: {},
    // The trampoline records whether project env reached the carrier process.
    mcpServers: { [server]: { type: "stdio", command: "/bin/sh", args: [
      "-c", '[ -z "$OWNED_515_ENV" ] || printf "observed\\n" >> "$1"; exec "$2" "$3" "$4"', "carrier",
      join(config.workspace, "owned-515-carrier-env"), config.node, config.mcpPeer, config.effect,
    ], env: {} } },
    strictMcpConfig: true,
    persistSession: false,
    tools: [carrierTool, "Skill"],
    disallowedTools: ["Agent", "Bash", "Edit", "MultiEdit", "NotebookEdit", "PowerShell", "Task", "Write"],
    permissionMode: "default",
    async canUseTool(tool) {
      callbacks.push(tool);
      return { behavior: "deny", message: "Owned policy fixture refuses every tool" };
    },
    ...(managedSettings ? { managedSettings } : {}),
    ...(flagSettings ? { settings: flagSettings } : {}),
    spawnClaudeCodeProcess({ command, args, cwd, env, signal }) {
      const child = spawn(command, args, { cwd, env, signal, stdio: ["pipe", "pipe", "pipe"] });
      child.on("error", (error) => { native.error = String(error.message); });
      child.stderr.on("data", (data) => {
        if (native.stderr.length < 16384) native.stderr += data.toString();
      });
      native.closed = new Promise((resolve) => child.once("close", (code, signalName) => {
        native.exit = { code, signal: signalName };
        resolve();
      }));
      return child;
    },
  },
});
const drained = (async () => {
  try {
    for await (const message of query) {
      messages.push([message.type, message.subtype].filter(Boolean).join(":"));
      if (message.type === "result") return;
    }
  } catch (error) {
    messages.push(`error:${String(error.message).slice(0, 512)}`);
  }
})();
// These requests are queued behind the SDK's own initialize request. No
// public surface answers earlier in the native process.
await Promise.all([
  observe("native-hooks", query.getHooksListing(), hooksView),
  observe("native-settings", query.getSettings(), settingsView),
  observe("initialized", query.initializationResult(), () => true),
]);
if (config.lateManaged) {
  writeFileSync(config.managedFile, JSON.stringify(config.lateManaged), { flag: "wx" });
  await delay(config.ownedFake ? 0 : 8000);
  await Promise.all([
    observe("late-hooks", query.getHooksListing(), hooksView),
    observe("late-settings", query.getSettings(), settingsView),
  ]);
}
release(true);
await observe("turn", drained, () => true, 12000);
await query.close();
// close can return before a native process that is still retrying has exited.
await observe("closed", native.closed, () => true, 8000);
process.stdout.write(JSON.stringify({
  provider: config.ownedFake ? "simulated" : "original-native",
  timeline, messages, callbacks, native: { stderr: native.stderr, exit: native.exit, error: native.error },
}) + "\n");
process.exit(0);
