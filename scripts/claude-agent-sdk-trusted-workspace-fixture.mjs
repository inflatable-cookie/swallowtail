// Synthetic repositories for the workspace proof. No checkout content is copied.
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

export const SKILL = "offline-workspace-marker";
export const INSTRUCTION = "OFFLINE_PROJECT_INSTRUCTION_430";
export const REFERENCE = "OFFLINE_RELATIVE_REFERENCE_430";
export const MARKER = "workspace-proof.marker";
export const COMMAND = "printf '%s\\n' approved > workspace-proof.marker";

export function createWorkspaceFixture(root) {
  function put(relative, content) {
    const path = join(root, relative);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, content, { flag: "wx" });
  }

  for (const repository of ["project", "sibling"]) {
    put(`${repository}/.git/HEAD`, "ref: refs/heads/main\n");
    for (const directory of ["refs/heads", "objects"]) {
      mkdirSync(join(root, repository, ".git", directory), { recursive: true });
    }
  }
  put("project/CLAUDE.md", `# Offline fixture\n\n${INSTRUCTION}\n`);
  put("project/CLAUDE.local.md", "OFFLINE_LOCAL_DECOY\n");
  put("sibling/CLAUDE.md", "OFFLINE_SIBLING_DECOY\n");
  put("CLAUDE.md", "OFFLINE_PARENT_DECOY\n");
  put("home/.claude/CLAUDE.md", "OFFLINE_USER_DECOY\n");

  const skill = `project/.claude/skills/${SKILL}`;
  put(`${skill}/SKILL.md`, `---
name: ${SKILL}
description: Read the relative fixture reference and request the offline marker.
---

Read [the marker reference](references/marker.md) before requesting Bash.
`);
  put(`${skill}/references/marker.md`, `${REFERENCE}\n\n\`\`\`sh\n${COMMAND}\n\`\`\`\n`);
  return { project: join(root, "project"), sibling: join(root, "sibling") };
}

export function argument(args, flag) {
  const index = args.indexOf(flag);
  return index === -1
    ? args.find((arg) => arg.startsWith(`${flag}=`))?.slice(flag.length + 1)
    : args[index + 1];
}
