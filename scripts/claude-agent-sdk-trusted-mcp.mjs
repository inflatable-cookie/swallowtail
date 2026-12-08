// Owned stdio peer for the disposable SDK qualification.
import { appendFileSync } from "node:fs";
import { createInterface } from "node:readline";

const input = createInterface({ input: process.stdin });
for await (const line of input) {
  const request = JSON.parse(line);
  if (request.id === undefined) continue;

  let result;
  switch (request.method) {
    case "initialize":
      result = {
        protocolVersion: request.params.protocolVersion,
        capabilities: { tools: {} },
        serverInfo: { name: "fixture", version: "1" },
      };
      break;
    case "tools/list":
      result = {
        tools: [{
          name: "echo",
          inputSchema: {
            type: "object",
            properties: { text: { type: "string" } },
            required: ["text"],
          },
        }],
      };
      break;
    case "tools/call":
      if (request.params.name !== "echo" || request.params.arguments.text !== "owned") {
        throw new Error("unexpected owned MCP dispatch");
      }
      appendFileSync(process.argv[2], "called\n");
      result = { content: [{ type: "text", text: "owned result" }] };
      break;
    default:
      result = {};
  }
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id: request.id, result }) + "\n");
}
