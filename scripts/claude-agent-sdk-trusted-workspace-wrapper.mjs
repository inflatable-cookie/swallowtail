import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

// Provisioning owns this path before any case starts. Importing in place
// keeps the original artifact outside the child's one MiB write limit.
export function importVerifiedWrapper(path, sha256) {
  const bytes = readFileSync(path);
  assert.equal(createHash("sha256").update(bytes).digest("hex"), sha256,
    "unrecognized SDK wrapper bytes");
  return import(pathToFileURL(path).href);
}
