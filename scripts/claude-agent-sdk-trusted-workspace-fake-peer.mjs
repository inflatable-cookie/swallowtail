// Owned native-wire simulation. The child receives only the captured argv and
// uses a fixed CLI command after the SDK returns a correlated allow.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { createInterface } from "node:readline";
import { argument, COMMAND, SKILL } from "./claude-agent-sdk-trusted-workspace-fixture.mjs";

function file(path) {
  try {
    return readFileSync(path, "utf8");
  } catch (error) {
    if (error.code === "ENOENT") return null;
    throw error;
  }
}

const args = process.argv.slice(2);
const scenario = args.shift();
const cwd = process.cwd();
const projectSelected = argument(args, "--setting-sources") === "project";
const skillFile = join(cwd, ".claude", "skills", SKILL, "SKILL.md");
const skillBody = projectSelected ? file(skillFile) : null;
const link = skillBody?.match(/\]\((references\/marker\.md)\)/)?.[1];
const discovery = {
  instruction: projectSelected ? file(join(cwd, "CLAUDE.md")) : null,
  skill: skillBody === null ? null : SKILL,
  reference: link ? file(join(dirname(skillFile), link)) : null,
};

const send = (frame) => process.stdout.write(`${JSON.stringify(frame)}\n`);
let initializeSkills;
const result = (decision) => send({
  type: "result", subtype: "success", is_error: false,
  result: JSON.stringify({ discovery, decision, initializeSkills }),
});
const callId = "workspace-marker-permission";
let waitingForPermission = false;

function mark() {
  const shell = spawnSync("/bin/sh", ["-c", COMMAND], {
    cwd, env: {}, stdio: "ignore", timeout: 1_000,
  });
  assert.equal(shell.status, 0, String(shell.error ?? shell.signal ?? "marker command failed"));
}

for await (const line of createInterface({ input: process.stdin })) {
  const frame = JSON.parse(line);
  if (frame.type === "control_request" && frame.request.subtype === "initialize") {
    initializeSkills = frame.request.skills ?? null;
    send({
      type: "control_response",
      response: {
        subtype: "success", request_id: frame.request_id,
        response: {
          commands: discovery.skill === null ? [] : [{
            name: discovery.skill, description: "Offline marker skill", argumentHint: "",
          }],
          agents: [], models: [], account: {}, output_style: "", available_output_styles: [],
          hook_on_failure_supported: true,
        },
      },
    });
    send({ type: "system", subtype: "init", cwd, session_id: "workspace-fixture" });
  } else if (frame.type === "user") {
    if (!discovery.reference?.includes(COMMAND)) {
      result("no_action");
      continue;
    }
    assert(argument(args, "--tools").split(",").includes("Bash"));
    if (scenario === "early-effect") mark();
    waitingForPermission = true;
    send({
      type: "control_request", request_id: callId,
      request: {
        subtype: "can_use_tool", tool_name: "Bash",
        input: { command: COMMAND }, tool_use_id: "workspace-marker-tool-use",
      },
    });
  } else if (frame.type === "control_response") {
    assert(waitingForPermission);
    assert.equal(frame.response.request_id, callId);
    assert.equal(frame.response.subtype, "success");
    const decision = frame.response.response;
    assert(["allow", "deny"].includes(decision.behavior));
    waitingForPermission = false;
    if (decision.behavior === "allow") {
      assert.deepEqual(decision.updatedInput, { command: COMMAND });
      mark();
    }
    if (scenario === "effect-after-deny" && decision.behavior === "deny") mark();
    result(decision.behavior);
  } else {
    assert.fail(`unexpected workspace fixture frame: ${frame.type}`);
  }
}
assert(!waitingForPermission, "peer closed awaiting approval");
