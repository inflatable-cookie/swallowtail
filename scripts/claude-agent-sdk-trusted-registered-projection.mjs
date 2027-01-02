// Only this fixture may turn the sealed projection into an SDK cwd.
import assert from "node:assert/strict";
import {
  lstatSync, mkdirSync, readdirSync, readFileSync, readlinkSync, realpathSync,
  renameSync, symlinkSync, unlinkSync, writeFileSync,
} from "node:fs";
import { dirname, join, relative } from "node:path";
import { pathToFileURL } from "node:url";
import { projectWorkspace, sha256 } from "./claude-agent-sdk-trusted-boundary-projection.mjs";

function tree(root, directory = root) {
  return Object.fromEntries(readdirSync(directory).sort().flatMap((name) => {
    const path = join(directory, name);
    const key = relative(root, path);
    const stat = lstatSync(path);
    if (stat.isSymbolicLink()) return [[key, { link: readlinkSync(path) }]];
    if (stat.isDirectory()) return [[key, { directory: true }], ...Object.entries(tree(root, path))];
    assert(stat.isFile() && stat.nlink === 1 && stat.size <= 256 * 1024
      && !(stat.mode & 0o111), "projection contains a non-passive entry");
    return [[key, { sha256: sha256(readFileSync(path)) }]];
  }));
}

function sourceManifest(source, skills) {
  assert.equal(realpathSync(source), source, "source root was replaced");
  const expected = [["CLAUDE.md", "AGENTS.md"], ...skills.map((name) =>
    [`.claude/skills/${name}`, `system/skills/${name}`])];
  return expected.map(([alias, canonical]) => {
    const path = join(source, alias);
    const target = join(source, canonical);
    assert.equal(realpathSync(path), target, "source link escapes or differs from its admitted target");
    const link = readlinkSync(path);
    if (canonical === "AGENTS.md") {
      const stat = lstatSync(target);
      assert(stat.isFile() && stat.size <= 256 * 1024 && !(stat.mode & 0o111),
        "instruction is not passive");
      return { alias, canonical, link, sha256: sha256(readFileSync(target)) };
    }
    return { alias, canonical, link, entries: tree(source, target) };
  });
}

function prepareProjection(source, root, skills) {
  const inputs = sourceManifest(source, skills);
  const projection = projectWorkspace({ source, destination: root, skills });
  // The fixture admits exactly one instruction with no imports and one file
  // per skill. Keep the original alias topology inside the owned projection.
  assert.deepEqual(projection.instructions, ["CLAUDE.md"]);
  assert.equal(projection.files.size, skills.length + 1, "unexpected projected skill file");
  for (const { alias, canonical, link } of inputs) {
    const path = join(root, alias);
    const target = join(root, canonical);
    if (alias !== "CLAUDE.md") mkdirSync(join(root, "system/skills"), { recursive: true });
    renameSync(path, target);
    symlinkSync(link, path);
    assert.equal(realpathSync(path), target, "projected link must stay inside the projection");
  }
  return { source, root, skills, inputs, entries: tree(root) };
}

export function verifyProjection(projection) {
  const { source, root, skills, inputs, entries } = projection;
  assert.deepEqual(sourceManifest(source, skills), inputs, "admitted source changed");
  assert.equal(realpathSync(root), root, "projection root was replaced");
  assert.deepEqual(tree(root), entries, "projection changed");
}

// Separate synthetic fixtures make adverse cases independent of the SDK and
// ensure each refusal is observed before a native child can run.
function refusalControls(parent) {
  const skill = "owned-control";
  const passive = "---\nname: owned-control\ndescription: Owned control.\n---\nPassive fixture.\n";
  const output = {};
  for (const [name, diagnostic] of [
    ["escape", /source link escapes/],
    ["executable", /non-passive entry/],
    ["frontmatter", /frontmatter is not passive/],
    ["shell", /shell expansion is not passive/],
    ["changed-source", /admitted source changed/],
    ["changed-projection", /projection changed/],
    ["late-projection-settings", /projection changed/],
  ]) {
    const root = join(parent, `refusal-${name}`);
    const source = join(root, "source");
    const destination = join(root, "context");
    const directory = join(source, "system/skills", skill);
    const body = join(directory, "SKILL.md");
    const alias = join(source, ".claude/skills", skill);
    mkdirSync(directory, { recursive: true });
    mkdirSync(dirname(alias), { recursive: true });
    writeFileSync(join(source, "AGENTS.md"), "Owned control instruction.\n");
    symlinkSync("AGENTS.md", join(source, "CLAUDE.md"));
    symlinkSync(`../../system/skills/${skill}`, alias);
    writeFileSync(body, passive);
    if (name === "escape") {
      const outside = join(root, "outside");
      mkdirSync(outside);
      writeFileSync(join(outside, "SKILL.md"), passive);
      unlinkSync(alias);
      symlinkSync(outside, alias);
    } else if (name === "executable") {
      writeFileSync(join(directory, "run.sh"), "#!/bin/sh\nexit 0\n", { mode: 0o700 });
    } else if (name === "frontmatter") {
      writeFileSync(body, passive.replace("description:", "allowed-tools: Bash\ndescription:"));
    } else if (name === "shell") {
      writeFileSync(body, passive + "!\`printf owned\`\n");
    }
    let sealed = false;
    assert.throws(() => {
      const projection = prepareProjection(source, destination, [skill]);
      sealed = true;
      if (name === "changed-source") {
        writeFileSync(body, passive + "Changed source.\n");
      } else if (name === "changed-projection") {
        unlinkSync(join(destination, "AGENTS.md"));
        writeFileSync(join(destination, "AGENTS.md"), "Replaced instruction.\n");
      } else if (name === "late-projection-settings") {
        writeFileSync(join(destination, ".claude/settings.json"), '{"env":{"OWNED_522_LATE":"observed"}}');
      }
      verifyProjection(projection);
    }, diagnostic);
    if (!sealed) assert.throws(() => lstatSync(destination), { code: "ENOENT" });
    output[name] = { diagnostic: diagnostic.source, sealed, nativeLaunches: 0 };
  }
  return output;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [source, root, ...skills] = process.argv.slice(2);
  if (source === "--verify") {
    verifyProjection(JSON.parse(readFileSync(root, "utf8")).registeredProjection);
  } else if (source === "--controls") {
    process.stdout.write(JSON.stringify(refusalControls(root)));
  } else {
    const projection = prepareProjection(source, root, skills);
    verifyProjection(projection);
    process.stdout.write(JSON.stringify(projection));
  }
}
