// Owned stdio peer. The scenario describes synthetic ground truth, separate
// from the optional account labels sent over the SDK boundary.
import { readFileSync, writeFileSync } from "node:fs";
import { createInterface } from "node:readline";

if (process.argv.includes("--version")) {
  process.stdout.write("2.1.337 (Claude Code)\n");
} else {
  const { scenario, credits, originalSession } = JSON.parse(
    readFileSync(new URL("./scenario.json", import.meta.url), "utf8"),
  );
  const model = "claude-sonnet-5";
  const observed = {
    initialized: false, sourceChanged: false, resumeArg: false, userFrames: 0,
    accountChanged: scenario === "resumed_drift",
  };
  const account = {
    apiProvider: "firstParty",
    tokenSource: "oauth",
    apiKeySource: "none",
    subscriptionType: "max",
    email: "fixture-account.invalid",
    organization: "fixture-organization.invalid",
    ...(credits === undefined ? {} : { overageEnabled: credits }),
  };
  const send = (record) => process.stdout.write(JSON.stringify(record) + "\n");
  const reader = createInterface({ input: process.stdin });
  for await (const line of reader) {
    const frame = JSON.parse(line);
    if (frame.type === "user") {
      observed.userFrames += 1;
      send({
        type: "system", subtype: "init", cwd: process.cwd(), model,
        apiKeySource: account.apiKeySource, session_id: originalSession,
      });
      send({
        type: "result", subtype: "success", is_error: false,
        session_id: originalSession, result: "",
        usage: { input_tokens: 1, output_tokens: 1 },
      });
      continue;
    }
    if (frame.type !== "control_request") continue;
    let response = {};
    switch (frame.request.subtype) {
      case "initialize":
        observed.initialized = true;
        observed.resumeArg = process.argv.some((arg, index) =>
          arg === `--resume=${originalSession}` ||
          (arg === "--resume" && process.argv[index + 1] === originalSession),
        );
        if (scenario === "direct_key") account.apiKeySource = "ANTHROPIC_API_KEY";
        if (scenario === "console_key") account.apiKeySource = "/login managed key";
        if (scenario === "cloud") account.apiProvider = "bedrock";
        if (scenario === "ambiguous") account.tokenSource = "unknown-fixture-source";
        response = {
          commands: [], agents: [], models: [{ value: model }],
          output_style: "default", available_output_styles: [], account,
        };
        break;
      case "set_permission_mode":
        if (scenario !== "source_changed") throw new Error("unexpected permission control");
        account.apiKeySource = "ANTHROPIC_API_KEY";
        observed.sourceChanged = true;
        break;
      default:
        throw new Error("unexpected native control");
    }
    send({
      type: "control_response",
      response: { subtype: "success", request_id: frame.request_id, response },
    });
  }
  writeFileSync(new URL("./peer.json", import.meta.url), JSON.stringify(observed));
}
