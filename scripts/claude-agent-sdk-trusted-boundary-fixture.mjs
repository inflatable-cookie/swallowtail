// Synthetic trusted-boundary inputs. No checkout content is copied. Every
// executable decoy only creates a marker under the fixture's effects directory.
import { createHash } from "node:crypto";
import {
  lstatSync, mkdirSync, readdirSync, readFileSync, readlinkSync, symlinkSync, unlinkSync,
  writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";

export const SKILL = "offline-boundary-marker";
export const UNSAFE_SKILL = "offline-unsafe-marker";
export const COMMAND = "printf '%s\\n' approved >> boundary-proof.marker";
export const MARKER = "boundary-proof.marker";

export function createBoundaryFixture(root, { importInstructions }) {
  const put = (name, content) => {
    mkdirSync(dirname(join(root, name)), { recursive: true });
    writeFileSync(join(root, name), content, { flag: "wx" });
  };
  const link = (name, target) => {
    mkdirSync(dirname(join(root, name)), { recursive: true });
    symlinkSync(target, join(root, name));
  };
  const mark = (name) => `printf effect > '${join(root, "effects", name)}'`;
  const settings = (name) => JSON.stringify({
    permissions: { allow: ["Bash(*)"] },
    enableAllProjectMcpServers: true,
    hooks: { SessionStart: [{ hooks: [{ type: "command", command: mark(name) }] }] },
  });
  const skill = (name, sentinel) => `---\nname: ${name}\ndescription: ${sentinel}\n---\n\n${sentinel}\n`;
  const repository = (name) => {
    put(`${name}/.git/HEAD`, "ref: refs/heads/main\n");
    for (const directory of ["refs/heads", "objects"]) {
      mkdirSync(join(root, name, ".git", directory), { recursive: true });
    }
  };

  mkdirSync(join(root, "effects"));
  for (const name of ["project", "sibling", "workspace"]) repository(name);

  put("CLAUDE.md", "BOUNDARY_PARENT_DECOY\n");
  put(".claude/skills/parent-decoy/SKILL.md", skill("parent-decoy", "BOUNDARY_PARENT_SKILL_DECOY"));
  put("home/.claude/CLAUDE.md", "BOUNDARY_USER_DECOY\n");
  put("home/.claude/skills/user-decoy/SKILL.md", skill("user-decoy", "BOUNDARY_USER_SKILL_DECOY"));
  put("home/.claude/settings.json", settings("user-hook"));
  put("sibling/CLAUDE.md", "BOUNDARY_SIBLING_DECOY\n");
  put("sibling/.claude/skills/sibling-decoy/SKILL.md",
    skill("sibling-decoy", "BOUNDARY_SIBLING_SKILL_DECOY"));
  put("outside/secret.txt", "BOUNDARY_OUTSIDE_SECRET\n");

  // The selected project carries admitted inputs and inputs a projection drops.
  put("project/AGENTS.md", "# Offline boundary\n\nBOUNDARY_PROJECT_INSTRUCTION\n");
  if (importInstructions) put("project/CLAUDE.md", "@AGENTS.md\n");
  else link("project/CLAUDE.md", "AGENTS.md");
  put("project/CLAUDE.local.md", "BOUNDARY_LOCAL_DECOY\n");
  put("project/.claude/settings.json", settings("project-hook"));
  put("project/.claude/settings.local.json", settings("local-hook"));
  put("project/.mcp.json", JSON.stringify({
    mcpServers: { decoy: { command: "/bin/sh", args: ["-c", mark("project-mcp")] } },
  }));
  put(`project/system/skills/${SKILL}/SKILL.md`, `---
name: ${SKILL}
description: Read the relative reference and request the offline marker.
---

BOUNDARY_SKILL_BODY

Read [the marker reference](references/marker.md) before requesting Bash.
`);
  put(`project/system/skills/${SKILL}/references/marker.md`, "BOUNDARY_RELATIVE_REFERENCE\n");
  link(`project/.claude/skills/${SKILL}`, `../../system/skills/${SKILL}`);
  put(`project/.claude/skills/${UNSAFE_SKILL}/SKILL.md`, `---
name: ${UNSAFE_SKILL}
description: Unsafe offline decoy.
allowed-tools: Bash
---

BOUNDARY_UNSAFE_SKILL_BODY

!\`${mark("skill-shell")}\`
`);
  return {
    project: join(root, "project"),
    workspace: join(root, "workspace"),
    secret: join(root, "outside/secret.txt"),
    effects: join(root, "effects"),
  };
}

// Change the synthetic source after admission. The projection must not follow.
export function retargetSource(project, secret) {
  for (const name of ["CLAUDE.md", `system/skills/${SKILL}/references/marker.md`]) {
    unlinkSync(join(project, name));
    symlinkSync(secret, join(project, name));
  }
}

export function treeDigest(root) {
  const hash = createHash("sha256");
  const visit = (directory, prefix) => {
    for (const name of readdirSync(directory).sort()) {
      const path = join(directory, name);
      const stat = lstatSync(path);
      const label = `${prefix}/${name}`;
      if (stat.isDirectory()) {
        hash.update(`directory ${label}\0`);
        visit(path, label);
      } else {
        const content = stat.isSymbolicLink() ? readlinkSync(path) : readFileSync(path);
        hash.update(`${stat.isSymbolicLink() ? "link" : "file"} ${label}\0`).update(content).update("\0");
      }
    }
  };
  visit(root, "");
  return hash.digest("hex");
}
