// Test-only candidate for a host action gate. PreToolUse is the control under
// test for calls that native permission rules would allow without asking.
import { relative } from "node:path";
import { isAdmitted } from "./claude-agent-sdk-trusted-boundary-projection.mjs";

const onlyKeys = (value, allowed) => value !== null && typeof value === "object"
  && Object.keys(value).every((key) => allowed.includes(key));

export function createActionGate({ projection, command, decide, extraSkills = [] }) {
  const receipts = { hooks: [], callbacks: [], skillShell: [], instructions: [] };
  const asked = new Map();
  let consulted = false;

  function classify(tool, input) {
    if (tool === "Skill") {
      if (!onlyKeys(input, ["skill"])) return "deny";
      if (extraSkills.includes(input.skill)) return "allow";
      return projection.skills.includes(input.skill)
        && isAdmitted(projection, `${projection.root}/.claude/skills/${input.skill}/SKILL.md`)
        ? "allow" : "deny";
    }
    if (tool === "Read") {
      return onlyKeys(input, ["file_path", "offset", "limit"]) && isAdmitted(projection, input.file_path)
        ? "allow" : "deny";
    }
    // Bash always goes to the host callback, whatever native rules say.
    return tool === "Bash" ? "ask" : "deny";
  }

  const reply = (hookEventName, permissionDecision) => ({
    hookSpecificOutput: {
      hookEventName, permissionDecision, permissionDecisionReason: "Owned fixture gate",
    },
  });

  return {
    receipts,
    hooks: {
      PreToolUse: [{
        onFailure: "block",
        timeout: 5,
        hooks: [async (event, toolUseID) => {
          const decision = classify(event.tool_name, event.tool_input);
          const id = event.tool_use_id ?? toolUseID;
          receipts.hooks.push({ id, tool: event.tool_name, decision });
          if (decision === "ask") asked.set(id, JSON.stringify(event.tool_input));
          return reply("PreToolUse", decision);
        }],
      }],
      PreSkillShellCommand: [{
        onFailure: "block",
        timeout: 5,
        hooks: [async (event) => {
          receipts.skillShell.push({ skill: event.command_name, decision: "deny" });
          return reply("PreSkillShellCommand", "deny");
        }],
      }],
      InstructionsLoaded: [{
        timeout: 5,
        hooks: [async (event) => {
          receipts.instructions.push(relative(projection.root, event.file_path));
          return {};
        }],
      }],
    },
    // One host decision covers one call. The gate never returns a rule update.
    async canUseTool(tool, input, options) {
      const id = options?.toolUseID;
      const bound = tool === "Bash" && asked.get(id) === JSON.stringify(input);
      asked.delete(id);
      const eligible = bound && !consulted && onlyKeys(input, ["command", "description"])
        && input.command === command;
      const receipt = { id, tool, bound, consulted: eligible };
      receipts.callbacks.push(receipt);
      if (eligible) consulted = true;
      const allowed = eligible && await decide(input, receipt) === true;
      receipt.decision = allowed ? "allow" : "deny";
      return allowed
        ? { behavior: "allow", updatedInput: input }
        : { behavior: "deny", message: "Owned fixture denial" };
    },
  };
}
