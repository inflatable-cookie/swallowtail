// Owned fake SDK wrapper and bounded synthetic descendant. The descendant
// holds the same file access that a persistent native process could retain.
import { spawn } from "node:child_process";
import { closeSync, existsSync, openSync, readFileSync, writeFileSync, writeSync } from "node:fs";
import { createConnection } from "node:net";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { query as fakeQuery } from "./base-sdk.mjs";

export function query({ prompt, options }) {
  const query = fakeQuery({ prompt, options });
  const fixtureHome = process.env.HOME;
  const transcript = join(fixtureHome, "synthetic-transcript");
  if (options.persistSession) {
    writeFileSync(transcript, "seed", { flag: "wx" });
    const port = readFileSync(join(fixtureHome, "witness-port"), "utf8");
    const stderr = existsSync(join(fixtureHome, "hold-output-open")) ? "inherit" : "ignore";
    const witness = spawn(process.execPath, [fileURLToPath(import.meta.url), port, transcript], {
      detached: true,
      env: {},
      // Hold a sidecar output writer as well as the conversation file. The
      // witness sends no data through this inherited pipe.
      stdio: ["ignore", "ignore", stderr],
    });
    witness.unref();
  } else {
    const next = query.next.bind(query);
    query.next = async () => {
      const entry = await next();
      if (entry.value?.session_id === "session-1") entry.value.session_id = "fresh-control";
      return entry;
    };
  }
  return query;
}

// Only the descendant receives arguments. Keep its control channel separate
// from the sidecar and courier. EOF, errors and the watchdog all end it.
if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [, , port, transcript] = process.argv;
  let writer = openSync(transcript, "a");
  const control = createConnection({ host: "127.0.0.1", port: Number(port) });
  const watchdog = setTimeout(() => control.destroy(), 25_000);
  control.on("error", () => control.destroy());
  control.on("close", () => {
    clearTimeout(watchdog);
    if (writer !== null) closeSync(writer);
  });
  control.on("connect", () => control.write("ready\n"));
  for await (const command of createInterface({ input: control })) {
    if (command === "read") {
      control.write(readFileSync(transcript, "utf8") + "\n");
    } else if (command === "append") {
      writeSync(writer, "+retained-write");
      control.write("written\n");
    } else if (command === "close") {
      closeSync(writer);
      writer = null;
      control.end();
      break;
    } else {
      throw new Error("unknown witness command");
    }
  }
}
