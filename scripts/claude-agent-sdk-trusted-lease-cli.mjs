// Fixed fixture CLI. Its only input is the draft in the leased cwd.
import { readFileSync } from "node:fs";

const text = readFileSync("draft.txt", "utf8");
console.log(JSON.stringify({ lines: text.split("\n").filter(Boolean).length, text }));
