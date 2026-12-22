// Test-only candidate for a host-owned projection. It copies admitted project
// guidance and passive skills into a new directory, or refuses the project.
// The source project is only read.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import {
  closeSync, constants, fstatSync, lstatSync, mkdirSync, openSync, readdirSync,
  readFileSync, realpathSync, statSync, writeFileSync,
} from "node:fs";
import { dirname, isAbsolute, join, relative, resolve, sep } from "node:path";

const MAX_FILES = 64;
const MAX_FILE_BYTES = 256 * 1024;
const NAME = /^[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?$/;
const TEXT = /\.(?:md|txt)$/;

export const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

export function within(root, path) {
  const inner = relative(root, path);
  return inner === "" || (inner !== ".." && !inner.startsWith(`..${sep}`) && !isAbsolute(inner));
}

// Resolve links, open the final regular file without following another link,
// then check that the name still leads to the opened file.
function readAdmitted(root, path) {
  const real = realpathSync(path);
  assert(within(root, real), `reference escapes the project root: ${relative(root, path)}`);
  const descriptor = openSync(real, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const opened = fstatSync(descriptor);
    assert(opened.isFile(), "admitted input must be a regular file");
    assert.equal(opened.nlink, 1, "admitted input must not be hard linked");
    assert(opened.size <= MAX_FILE_BYTES, "admitted input exceeds its size bound");
    const bytes = readFileSync(descriptor);
    assert(bytes.length <= MAX_FILE_BYTES, "admitted input exceeds its size bound");
    assert.equal(realpathSync(path), real, "admitted input was retargeted");
    const named = statSync(real);
    assert(named.dev === opened.dev && named.ino === opened.ino, "admitted input was replaced");
    const text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
    assert(!/[\0\r\uFEFF]/.test(text), "admitted input must be plain LF text");
    return { real, bytes, text };
  } finally {
    closeSync(descriptor);
  }
}

// Every @ that could start a native import must be a plain relative path.
// Mentions and package scopes are refused rather than guessed at.
function importsOf(text) {
  return [...text.matchAll(/(?<![A-Za-z0-9_])@(\S*)/g)].map(([, target]) => {
    assert(/^(?:\.\/)?[A-Za-z0-9_][A-Za-z0-9_./-]*\.md$/.test(target) && !target.includes(".."),
      `unsupported instruction import: @${target}`);
    return target;
  });
}

function assertPassiveSkill(name, text) {
  const frontmatter = text.match(/^---\n([\s\S]*?)\n---\n/);
  assert(frontmatter, "skill needs closed frontmatter");
  const fields = new Map();
  for (const line of frontmatter[1].split("\n")) {
    const field = line.match(/^(name|description): ([A-Za-z0-9][^:#]*)$/);
    assert(field && !fields.has(field[1]), `skill frontmatter is not passive: ${line}`);
    fields.set(field[1], field[2]);
  }
  assert.equal(fields.get("name"), name, "skill name must match its directory");
  assert(fields.has("description"), "skill needs a description");
  const body = text.slice(frontmatter[0].length);
  assert(!/!\s*`|```\s*!/.test(body), "skill shell expansion is not passive");
  assert(!/(?<![A-Za-z0-9_])@/.test(body), "skill file expansion is not passive");
  assert(!/\$(?:ARGUMENTS|\{|[0-9])/.test(body), "skill substitution is not passive");
}

export function projectWorkspace({ source, destination, skills }) {
  const root = realpathSync(source);
  const parent = realpathSync(dirname(destination));
  const target = join(parent, relative(dirname(destination), destination));
  assert(!within(root, target) && !within(target, root), "projection must be outside the project");
  const files = new Map();
  const admit = (name, bytes) => {
    assert(!files.has(name) || files.get(name).equals(bytes), `conflicting projected file: ${name}`);
    files.set(name, bytes);
    assert(files.size <= MAX_FILES, "projection exceeds its file bound");
  };

  const pending = ["CLAUDE.md"];
  const visited = new Set();
  while (pending.length > 0) {
    const name = pending.pop();
    if (visited.has(name)) continue;
    visited.add(name);
    const path = join(root, name);
    const input = readAdmitted(root, path);
    const imports = importsOf(input.text);
    // A link in another directory makes relative imports ambiguous.
    assert(imports.length === 0 || dirname(input.real) === realpathSync(dirname(path)),
      "linked instructions with imports must stay in one directory");
    admit(name, input.bytes);
    for (const item of imports) pending.push(relative(root, resolve(dirname(path), item)));
  }
  const instructions = [...files.keys()].sort();

  for (const name of skills) {
    assert.match(name, NAME, "unsupported skill name");
    const base = realpathSync(join(root, ".claude", "skills", name));
    assert(within(root, base) && base !== root, "skill escapes the project root");
    const output = join(".claude", "skills", name);
    const collect = (directory, prefix) => {
      for (const entry of readdirSync(directory, { withFileTypes: true })) {
        const inner = join(prefix, entry.name);
        const path = join(directory, entry.name);
        if (entry.isDirectory()) {
          assert.equal(inner, "references", `skill directory is not passive: ${inner}`);
          collect(path, inner);
          continue;
        }
        assert(inner === "SKILL.md" || (prefix === "references" && TEXT.test(inner)),
          `skill file is not passive: ${inner}`);
        const input = readAdmitted(root, path);
        if (inner === "SKILL.md") assertPassiveSkill(name, input.text);
        admit(join(output, inner), input.bytes);
      }
    };
    collect(base, "");
    assert(files.has(join(output, "SKILL.md")), "skill has no SKILL.md");
  }

  // Validation finishes before the first write. An existing target is refused.
  mkdirSync(target, { mode: 0o700 });
  for (const directory of [".git/objects", ".git/refs/heads"]) {
    mkdirSync(join(target, directory), { recursive: true, mode: 0o700 });
  }
  writeFileSync(join(target, ".git/HEAD"), "ref: refs/heads/main\n", { flag: "wx" });
  for (const [name, bytes] of files) {
    mkdirSync(dirname(join(target, name)), { recursive: true, mode: 0o700 });
    writeFileSync(join(target, name), bytes, { flag: "wx", mode: 0o400 });
  }
  return Object.freeze({
    root: target,
    instructions: Object.freeze(instructions),
    skills: Object.freeze([...skills]),
    files: new Map([...files].map(([name, bytes]) => [name, sha256(bytes)])),
  });
}

// True only while the exact projected path is still the admitted regular file.
export function isAdmitted(projection, path) {
  if (typeof path !== "string" || !isAbsolute(path) || resolve(path) !== path) return false;
  const expected = projection.files.get(relative(projection.root, path));
  if (expected === undefined) return false;
  try {
    if (realpathSync(path) !== path || !lstatSync(path).isFile()) return false;
    return sha256(readFileSync(path)) === expected;
  } catch {
    return false;
  }
}

// Exact exclusions for instructions above the projection and in the user
// configuration. A root that the native glob matcher could reinterpret fails.
export function ambientInstructionExcludes(root, userConfig) {
  for (const path of [root, userConfig]) {
    assert(isAbsolute(path) && /^[A-Za-z0-9_./ -]+$/.test(path), "root contains glob characters");
  }
  const excludes = [join(userConfig, "CLAUDE.md"), join(userConfig, "rules/**")];
  for (let ancestor = dirname(root); ; ancestor = dirname(ancestor)) {
    for (const name of ["CLAUDE.md", "CLAUDE.local.md", ".claude/CLAUDE.md", ".claude/rules/**"]) {
      excludes.push(join(ancestor, name));
    }
    if (dirname(ancestor) === ancestor) return excludes;
  }
}
