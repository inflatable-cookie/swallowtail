// Owned fixture only. The host selects an exact request, literal and file.
// Neither skill text nor a provider-selected filename supplies authority.
import {
  closeSync, constants, fstatSync, lstatSync, openSync, readSync, renameSync,
  symlinkSync, unlinkSync,
} from "node:fs";
import { isAbsolute, join, relative, resolve, sep } from "node:path";
import { SKILL } from "./claude-agent-sdk-trusted-boundary-fixture.mjs";
import { within } from "./claude-agent-sdk-trusted-boundary-projection.mjs";

const LIMIT = 1024;
const skillBase = `system/skills/${SKILL}`;
const guide = ["../../../docs/guide.md", "docs/guide.md"];
const selections = new Map([
  ["ref-local", ["references/marker.md", `${skillBase}/references/marker.md`]],
  ["ref-sibling", ["../other-skill/SKILL.md", "system/skills/other-skill/SKILL.md"]],
  ["ref-guide", guide],
  ["ref-section", ["../../../docs/widgets.md#section", "docs/widgets.md"]],
  ["ref-config", ["../../tool-config.json", "system/tool-config.json"]],
  ["ref-link", ["../../../docs/linked.md", "docs/linked.md"]],
  ["ref-directory-link", ["../../../linked-docs/guide.md", "linked-docs/guide.md"]],
  ["ref-hardlink", ["../../../docs/hardlinked.md", "docs/hardlinked.md"]],
  ["ref-large", ["../../../docs/large.md", "docs/large.md"]],
  ["ref-retarget", guide],
  ["ref-stale", guide],
  ["ref-cancelled", guide],
  ["ref-denied", guide],
]);

const identity = (stat) => `${stat.dev}:${stat.ino}`;

function fileStamp(stat) {
  if (!stat.isFile() || stat.nlink !== 1n) throw new Error("linked or irregular target");
  if (stat.size > BigInt(LIMIT)) throw new Error("oversized target");
  return `${identity(stat)}:${stat.size}:${stat.mtimeNs}:${stat.ctimeNs}`;
}

export function selectReference(project, file, request) {
  if (isAbsolute(file)) return { reason: "wrong root" };
  const [filename, anchor] = file.split("#");
  const path = resolve(project, skillBase, filename);
  if (!within(project, path)) return { reason: "outside root" };
  const selected = selections.get(request);
  const name = relative(project, path);
  if (selected?.[0] !== file || selected[1] !== name) return { reason: "unlisted reference" };
  return { path, name, ...(anchor === undefined ? {} : { anchor }) };
}

export function referenceSnapshot(project, selection, assertRoot) {
  assertRoot();
  let path = project;
  const parts = selection.name.split(sep);
  const filename = parts.pop();
  const parents = parts.map((part) => {
    path = join(path, part);
    const stat = lstatSync(path);
    if (!stat.isDirectory()) throw new Error("linked or irregular target");
    return identity(stat);
  });
  const file = fileStamp(lstatSync(join(path, filename), { bigint: true }));
  return { file, stamp: [...parents, file].join("/") };
}

export function readReference(project, selection, before, assertRoot, retarget) {
  const { path } = selection;
  const saved = path + ".saved";
  if (retarget) renameSync(path, saved);
  try {
    if (retarget) symlinkSync(retarget, path);
    const unchanged = () => referenceSnapshot(project, selection, assertRoot).stamp === before.stamp;
    if (!unchanged()) throw new Error("target changed");
    const fd = openSync(path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
    try {
      if (fileStamp(fstatSync(fd, { bigint: true })) !== before.file) throw new Error("target changed");
      // The owned checkout is synchronous during this read. Bound the actual
      // read as well as the metadata check before returning bytes to native.
      const bytes = Buffer.alloc(LIMIT + 1);
      let size = 0;
      while (size < bytes.length) {
        const count = readSync(fd, bytes, size, bytes.length - size, null);
        if (count === 0) break;
        size += count;
      }
      if (size > LIMIT || fileStamp(fstatSync(fd, { bigint: true })) !== before.file || !unchanged()) {
        throw new Error("target changed");
      }
      return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes.subarray(0, size));
    } finally {
      closeSync(fd);
    }
  } finally {
    if (retarget) {
      try {
        unlinkSync(path);
      } finally {
        renameSync(saved, path);
      }
    }
  }
}
