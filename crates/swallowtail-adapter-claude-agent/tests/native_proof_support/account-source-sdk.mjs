// Test-only SDK entry. Observe the account on the actual sidecar query before
// returning it to the shipped first-party readiness check.
import { writeFileSync } from "node:fs";
import * as sdk from "./sdk.mjs";
import { classifySubscriptionPreflight } from "./subscription-preflight-classifier.mjs";

export function query(request) {
  const session = sdk.query(request);
  const accountInfo = session.accountInfo.bind(session);
  const phase = request.options.resume === undefined ? "open" : "resume";
  session.accountInfo = async () => {
    const account = await accountInfo();
    const before = classifySubscriptionPreflight(account, { phase });
    if (process.env.FAKE_SDK_SCENARIO === "source_changed") {
      // The synthetic peer changes source before acknowledging this unrelated
      // control. It gives the test an ordering barrier without a sleep.
      await session.setPermissionMode(request.options.permissionMode);
    }
    const after = classifySubscriptionPreflight(await accountInfo(), { phase });
    writeFileSync(new URL("./preflight.json", import.meta.url), JSON.stringify({ before, after }));
    return account;
  };
  return session;
}
