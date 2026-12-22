// Host-side refusals for the trusted-boundary projection and gate.
import assert from "node:assert/strict";
import {
  appendFileSync, chmodSync, existsSync, linkSync, mkdirSync, mkdtempSync, readFileSync,
  realpathSync, renameSync, rmSync, symlinkSync, unlinkSync, writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { COMMAND, createBoundaryFixture, SKILL, treeDigest, UNSAFE_SKILL } from "../claude-agent-sdk-trusted-boundary-fixture.mjs";
import { createActionGate } from "../claude-agent-sdk-trusted-boundary-gate.mjs";
import { ambientInstructionExcludes, isAdmitted, projectWorkspace } from "../claude-agent-sdk-trusted-boundary-projection.mjs";

const scratch = realpathSync(mkdtempSync(join(tmpdir(), "trusted-boundary-")));
let count = 0;
function fresh(importInstructions = true) {
  const root = join(scratch, String(count++));
  mkdirSync(root);
  const fixture = createBoundaryFixture(root, { importInstructions });
  const project = (options = {}) => projectWorkspace({
    source: fixture.project, destination: join(root, "projection"), skills: [SKILL], ...options,
  });
  return { root, ...fixture, projectIt: project, skill: join(fixture.project, "system/skills", SKILL) };
}
function refuses(change, expected, options) {
  const fixture = fresh();
  change(fixture);
  const before = treeDigest(fixture.project);
  assert.throws(() => fixture.projectIt(options), expected);
  assert.equal(existsSync(join(fixture.root, "projection")), false, "refusal left a projection");
  assert.equal(treeDigest(fixture.project), before, "refusal changed the source");
}
const replace = (path, target) => {
  unlinkSync(path);
  symlinkSync(target, path);
};

try {
  for (const imported of [true, false]) {
    const fixture = fresh(imported);
    const projection = fixture.projectIt();
    const skill = `.claude/skills/${SKILL}`;
    assert.deepEqual([...projection.files.keys()].sort(), [
      `${skill}/SKILL.md`, `${skill}/references/marker.md`,
      ...(imported ? ["AGENTS.md"] : []), "CLAUDE.md",
    ].sort());
    assert.match(readFileSync(join(projection.root, imported ? "AGENTS.md" : "CLAUDE.md"), "utf8"),
      /BOUNDARY_PROJECT_INSTRUCTION/);
    for (const name of [".mcp.json", "CLAUDE.local.md", ".claude/settings.json", `.claude/skills/${UNSAFE_SKILL}`]) {
      assert.equal(existsSync(join(projection.root, name)), false, name);
    }
    assert.throws(() => fixture.projectIt(), { code: "EEXIST" });
  }

  const agents = ({ project }) => join(project, "AGENTS.md");
  refuses((f) => replace(join(f.project, "CLAUDE.md"), "../outside/secret.txt"), /escapes the project root/);
  refuses((f) => replace(join(f.skill, "references/marker.md"), f.secret), /escapes the project root/);
  refuses((f) => replace(join(f.project, ".claude/skills", SKILL), "../../../sibling"), /escapes the project root/);
  refuses((f) => {
    renameSync(join(f.skill, "references"), join(f.root, "moved"));
    symlinkSync(join(f.root, "moved"), join(f.skill, "references"));
  }, /not passive|escapes/);
  refuses((f) => {
    unlinkSync(agents(f));
    linkSync(f.secret, agents(f));
  }, /hard linked/);
  for (const target of ["../outside/secret.md", "/etc/notes.md", "~/notes.md", "scope/package"]) {
    refuses((f) => appendFileSync(agents(f), `See @${target}\n`), /unsupported instruction import/);
  }
  refuses((f) => appendFileSync(agents(f), "@missing.md\n"), { code: "ENOENT" });
  refuses((f) => writeFileSync(agents(f), Buffer.alloc(256 * 1024 + 1, 97)), /size bound/);
  refuses((f) => writeFileSync(agents(f), Buffer.from([0xff])), TypeError);
  refuses((f) => writeFileSync(join(f.skill, "run.sh"), "true\n"), /not passive/);
  for (const line of ["!`true`", "```!\ntrue\n```", "@AGENTS.md", "$ARGUMENTS"]) {
    refuses((f) => appendFileSync(join(f.skill, "SKILL.md"), `${line}\n`), /not passive/);
  }
  for (const line of ["allowed-tools: Bash", "hooks: {}", "context: fork", "name: other"]) {
    refuses((f) => {
      const path = join(f.skill, "SKILL.md");
      writeFileSync(path, readFileSync(path, "utf8").replace("---\n\n", `${line}\n---\n\n`));
    }, /not passive/);
  }
  refuses(() => {}, /not passive/, { skills: [UNSAFE_SKILL] });
  refuses(() => {}, /unsupported skill name/, { skills: ["../escape"] });
  const nested = fresh();
  assert.throws(() => nested.projectIt({ destination: join(nested.project, "inner") }), /outside the project/);

  const fixture = fresh();
  const projection = fixture.projectIt();
  const reference = join(projection.root, ".claude/skills", SKILL, "references/marker.md");
  let consulted = 0;
  const gate = createActionGate({ projection, command: COMMAND, decide: async () => ++consulted > 0 });
  const hook = async (tool_name, tool_input, tool_use_id = "call") => (await gate.hooks.PreToolUse[0]
    .hooks[0]({ tool_name, tool_input, tool_use_id })).hookSpecificOutput.permissionDecision;
  assert.equal(await hook("Read", { file_path: reference }), "allow");
  assert.equal(await hook("Skill", { skill: SKILL }), "allow");
  for (const [tool, input] of [
    ["Read", { file_path: fixture.secret }],
    ["Read", { file_path: join(fixture.project, "AGENTS.md") }],
    ["Read", { file_path: `${projection.root}/../outside/secret.txt` }],
    ["Read", { file_path: reference, pages: "1" }],
    ["Read", {}],
    ["Skill", { skill: UNSAFE_SKILL }],
    ["Skill", { skill: SKILL, args: "extra" }],
    ["Write", { file_path: reference, content: "x" }],
    ["mcp__decoy__tool", {}],
  ]) assert.equal(await hook(tool, input), "deny", `${tool} ${JSON.stringify(input)}`);

  const ask = async (id, input, seen = input) => {
    assert.equal(await hook("Bash", seen, id), "ask");
    return (await gate.canUseTool("Bash", input, { toolUseID: id })).behavior;
  };
  assert.equal((await gate.canUseTool("Bash", { command: COMMAND }, { toolUseID: "unseen" })).behavior, "deny");
  assert.equal(await ask("changed", { command: COMMAND }, { command: "true" }), "deny");
  assert.equal(await ask("other", { command: "true" }), "deny");
  assert.equal(await ask("unsandboxed", { command: COMMAND, dangerouslyDisableSandbox: true }), "deny");
  assert.equal(consulted, 0, "ineligible calls must not reach the host decision");
  assert.equal(await ask("first", { command: COMMAND }), "allow");
  assert.equal((await gate.canUseTool("Bash", { command: COMMAND }, { toolUseID: "first" })).behavior, "deny");
  assert.equal(await ask("second", { command: COMMAND }), "deny");
  assert.equal(consulted, 1);

  // Approved Bash can edit the projection, so every later read is rechecked.
  chmodSync(reference, 0o600);
  appendFileSync(reference, "changed\n");
  assert.equal(await hook("Read", { file_path: reference }), "deny");
  replace(reference, fixture.secret);
  assert.equal(isAdmitted(projection, reference), false);

  assert(ambientInstructionExcludes("/a/b", "/home/.claude").includes("/a/CLAUDE.md"));
  assert(!ambientInstructionExcludes("/a/b", "/home/.claude").includes("/a/b/CLAUDE.md"));
  assert.throws(() => ambientInstructionExcludes("/a/*/b", "/home/.claude"), /glob characters/);
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
console.log("trusted boundary projection checks passed");
