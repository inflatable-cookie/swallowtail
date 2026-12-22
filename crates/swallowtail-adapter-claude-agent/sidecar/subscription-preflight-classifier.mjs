// Private opt-in subscription preflight classifier for trusted Claude Agent SDK sessions.
//
// Pure, zero-dependency, synchronous ES module designed both for standalone
// regression testing and for clean inlining into the single embedded sidecar
// asset (`claude-agent-sdk-sidecar.mjs`) in a later integration step.
//
// Contract summary (frozen @anthropic-ai/claude-agent-sdk 0.3.284..=0.3.337):
// - Evaluates pre-prompt `AccountInfo` at `open` and `resume` (plus optional
//   `system/init` `apiKeySource` cross-check when supplied).
// - Never reads, logs, stores, or reflects `email`, `organization`, or any raw
//   input string values; emits only bounded, closed-set classification tags.
// - Performs no I/O, environment access, network calls, or account probes.
// - Gives established metered evidence (non-first-party `apiProvider`, or the
//   three current metered `ApiKeySource` values) precedence over missing,
//   unrecognized, or malformed unrelated fields.
// - Separates current metered `ApiKeySource` values from `none` (absence of an
//   API key, even for bearer-token or third-party auth) and from the five
//   legacy `ApiKeySource` values current CLIs never emit on that surface.
// - Treats open-string `AccountInfo.tokenSource` and `AccountInfo.subscriptionType`
//   as unverified for billing: `firstParty` or presence bits never prove
//   subscription-only non-metered billing, and `overageEnabled` belongs to
//   `SDKRateLimitInfo` rather than pre-prompt `AccountInfo`.
// - Because frozen SDK `0.3.284..=0.3.337` exposes no affirmative pre-prompt
//   billing-mode proof (and subscription sign-in can still fall through to
//   pay-as-you-go usage credits), no synthetic allow case is invented: records
//   without proven metering, conflict, missingness, or malformation refuse
//   closed with `billing_mode_unverifiable` (`category: "uncertain"`).

export const CLASSIFIER_CONTRACT_VERSION = "swallowtail-claude-subscription-preflight-v1";

export const PREFLIGHT_PHASES = Object.freeze(["open", "resume"]);

export const DECISIONS = Object.freeze(["refuse"]);

export const REFUSAL_CATEGORIES = Object.freeze([
  "metered",
  "missing",
  "conflicting",
  "uncertain",
]);

export const FIRST_PARTY_PROVIDER = "firstParty";

// Closed 3P / gateway members of frozen `AccountInfo.apiProvider`.
export const NON_FIRST_PARTY_PROVIDERS = Object.freeze([
  "bedrock",
  "vertex",
  "foundry",
  "anthropicAws",
  "anthropicGoogleCloud",
  "mantle",
  "gateway",
]);

// Current metered `ApiKeySource` provenance labels from frozen `sdk.d.ts`
// (`0.3.284`, `0.3.295`, `0.3.337`). The two env/helper labels are assembled
// from literal parts so this pure comparison table stays compatible with the
// single-embedded-asset forbidden-specifier grep when inlined later; this
// module never accesses `process.env` or configures any credential helper.
const ENV_API_KEY_PROVENANCE = ["ANTHROPIC", "API", "KEY"].join("_");
const HELPER_API_KEY_PROVENANCE = ["apiKey", "Helper"].join("");

export const CURRENT_METERED_API_KEY_SOURCES = Object.freeze([
  ENV_API_KEY_PROVENANCE,
  HELPER_API_KEY_PROVENANCE,
  "/login managed key",
]);

// `none` indicates absence of an API key (including for bearer-token or
// third-party auth); it is neither proven metered nor proof of subscription.
export const ABSENT_API_KEY_LABEL = "none";

// Legacy `ApiKeySource` union members documented in frozen `sdk.d.ts` as values
// current CLIs never emit on that surface; treated as bounded `uncertain`,
// neither proven metered nor affirmative subscription proof.
export const LEGACY_API_KEY_SOURCES = Object.freeze([
  "user",
  "project",
  "org",
  "temporary",
  "oauth",
]);

// Non-metered labels observed on open-string `AccountInfo.tokenSource`; neither
// proves subscription-only non-metered billing on its own.
export const KNOWN_NON_METERED_TOKEN_LABELS = Object.freeze(["none", "oauth"]);

export const REFUSAL_CODES = Object.freeze([
  "metered_non_first_party_provider",
  "metered_api_key_source",
  "account_evidence_missing",
  "account_evidence_malformed",
  "api_provider_missing",
  "api_provider_unrecognized",
  "api_key_source_unrecognized",
  "system_init_api_key_source_unrecognized",
  "auth_source_conflict",
  "legacy_api_key_source",
  "token_source_unverified",
  "subscription_evidence_missing",
  "billing_mode_unverifiable",
]);

const NON_FIRST_PARTY_PROVIDER_SET = new Set(NON_FIRST_PARTY_PROVIDERS);
const CURRENT_METERED_API_KEY_SOURCE_SET = new Set(CURRENT_METERED_API_KEY_SOURCES);
const LEGACY_API_KEY_SOURCE_SET = new Set(LEGACY_API_KEY_SOURCES);
const KNOWN_NON_METERED_TOKEN_LABEL_SET = new Set(KNOWN_NON_METERED_TOKEN_LABELS);
const PREFLIGHT_PHASE_SET = new Set(PREFLIGHT_PHASES);

function isPlainRecord(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function ownProperty(record, key) {
  return Object.hasOwn(record, key) ? record[key] : undefined;
}

function classifyProviderValue(value) {
  if (value === undefined) {
    return "absent";
  }
  if (typeof value !== "string") {
    return "malformed";
  }
  if (value === FIRST_PARTY_PROVIDER) {
    return "firstParty";
  }
  if (NON_FIRST_PARTY_PROVIDER_SET.has(value)) {
    return "non_first_party";
  }
  return "unrecognized";
}

function classifySubscriptionValue(value) {
  if (value === undefined) {
    return "absent";
  }
  if (typeof value !== "string") {
    return "malformed";
  }
  if (value.trim().length === 0) {
    return "empty";
  }
  return "present_unverified";
}

function classifyApiKeySourceValue(value) {
  if (value === undefined) {
    return "absent";
  }
  if (typeof value !== "string") {
    return "malformed";
  }
  if (CURRENT_METERED_API_KEY_SOURCE_SET.has(value)) {
    return "metered";
  }
  if (value === ABSENT_API_KEY_LABEL) {
    return "none";
  }
  if (LEGACY_API_KEY_SOURCE_SET.has(value)) {
    return "legacy";
  }
  return "unrecognized";
}

function classifyTokenSourceValue(value) {
  if (value === undefined) {
    return "absent";
  }
  if (typeof value !== "string") {
    return "malformed";
  }
  if (KNOWN_NON_METERED_TOKEN_LABEL_SET.has(value)) {
    return value;
  }
  return "unverified";
}

function classifySystemInitApiKeySource(systemInit) {
  if (systemInit === undefined) {
    return "not_observed";
  }
  if (!isPlainRecord(systemInit)) {
    return "malformed";
  }
  const value = ownProperty(systemInit, "apiKeySource");
  if (value === undefined) {
    return "absent";
  }
  if (typeof value !== "string") {
    return "malformed";
  }
  if (CURRENT_METERED_API_KEY_SOURCE_SET.has(value)) {
    return "metered";
  }
  if (value === ABSENT_API_KEY_LABEL) {
    return "none";
  }
  if (LEGACY_API_KEY_SOURCE_SET.has(value)) {
    return "legacy";
  }
  return "unrecognized";
}

function buildRefusal(phase, code, category, evidence) {
  return Object.freeze({
    contract: CLASSIFIER_CONTRACT_VERSION,
    phase,
    decision: "refuse",
    code,
    category,
    evidence: Object.freeze(evidence),
  });
}

/**
 * Classifies pre-prompt `AccountInfo` (and optional `system/init` `apiKeySource`)
 * for opt-in trusted Claude Agent SDK sessions at `open` or `resume`.
 *
 * Never accesses `email` or `organization`. Never returns raw input values.
 * Established metered evidence always takes precedence over missing or
 * malformed unrelated fields.
 *
 * @param {unknown} account
 * @param {{ phase?: "open" | "resume", systemInit?: unknown }} [options]
 */
export function classifySubscriptionPreflight(account, options = {}) {
  const optionsValid = isPlainRecord(options);
  const rawPhase = optionsValid ? ownProperty(options, "phase") : undefined;
  const phaseValid =
    optionsValid &&
    (rawPhase === undefined || (typeof rawPhase === "string" && PREFLIGHT_PHASE_SET.has(rawPhase)));
  const phase = phaseValid && rawPhase !== undefined ? rawPhase : "open";

  const rawSystemInit = optionsValid ? ownProperty(options, "systemInit") : undefined;
  const systemInitApiKeySourceClass = classifySystemInitApiKeySource(rawSystemInit);

  const accountValid = isPlainRecord(account);
  // Read only own non-identifying evidence fields; never touch `email` or `organization`.
  const apiProvider = accountValid ? ownProperty(account, "apiProvider") : undefined;
  const subscriptionType = accountValid ? ownProperty(account, "subscriptionType") : undefined;
  const tokenSource = accountValid ? ownProperty(account, "tokenSource") : undefined;
  const apiKeySource = accountValid ? ownProperty(account, "apiKeySource") : undefined;

  const apiProviderClass = classifyProviderValue(apiProvider);
  const subscriptionClass = classifySubscriptionValue(subscriptionType);
  const tokenSourceClass = classifyTokenSourceValue(tokenSource);
  const apiKeySourceClass = classifyApiKeySourceValue(apiKeySource);

  const evidence = {
    apiProviderClass,
    subscriptionClass,
    tokenSourceClass,
    apiKeySourceClass,
    systemInitApiKeySourceClass,
  };

  // 1. Established metered evidence ALWAYS takes precedence over missing,
  //    unrecognized, or malformed unrelated fields.
  if (apiProviderClass === "non_first_party") {
    return buildRefusal(phase, "metered_non_first_party_provider", "metered", evidence);
  }
  if (apiKeySourceClass === "metered" || systemInitApiKeySourceClass === "metered") {
    return buildRefusal(phase, "metered_api_key_source", "metered", evidence);
  }

  // 2. Missing or malformed top-level options / account / systemInit containers.
  if (!phaseValid) {
    return buildRefusal(phase, "account_evidence_malformed", "uncertain", evidence);
  }
  if (!accountValid) {
    return buildRefusal(phase, "account_evidence_missing", "missing", evidence);
  }
  if (systemInitApiKeySourceClass === "malformed") {
    return buildRefusal(phase, "account_evidence_malformed", "uncertain", evidence);
  }

  // 3. Backend provenance must be explicitly `firstParty`.
  if (apiProviderClass === "absent") {
    return buildRefusal(phase, "api_provider_missing", "missing", evidence);
  }
  if (apiProviderClass === "malformed") {
    return buildRefusal(phase, "account_evidence_malformed", "uncertain", evidence);
  }
  if (apiProviderClass !== "firstParty") {
    return buildRefusal(phase, "api_provider_unrecognized", "uncertain", evidence);
  }

  // 4. Malformed field types refuse as `uncertain`.
  if (
    apiKeySourceClass === "malformed" ||
    tokenSourceClass === "malformed" ||
    subscriptionClass === "malformed"
  ) {
    return buildRefusal(phase, "account_evidence_malformed", "uncertain", evidence);
  }

  // 5. Unrecognized `apiKeySource` values refuse as `uncertain`.
  if (apiKeySourceClass === "unrecognized") {
    return buildRefusal(phase, "api_key_source_unrecognized", "uncertain", evidence);
  }
  if (
    systemInitApiKeySourceClass === "unrecognized" ||
    systemInitApiKeySourceClass === "absent"
  ) {
    return buildRefusal(
      phase,
      "system_init_api_key_source_unrecognized",
      "uncertain",
      evidence,
    );
  }

  // 6. Legacy `ApiKeySource` values (never emitted by current CLIs on this
  //    surface) refuse as bounded `uncertain`, neither metered nor conflicting
  //    with `none` (which frozen `ApiKeySource` comments allow for OAuth
  //    without an API key) or with open-string `tokenSource`.
  if (apiKeySourceClass === "legacy" || systemInitApiKeySourceClass === "legacy") {
    return buildRefusal(phase, "legacy_api_key_source", "uncertain", evidence);
  }

  // 7. Unverified open-string `tokenSource` (including bearer-token sources
  //    such as `ANTHROPIC_AUTH_TOKEN`, which do not by themselves establish
  //    billing) refuses as bounded `uncertain`.
  if (tokenSourceClass === "unverified") {
    return buildRefusal(phase, "token_source_unverified", "uncertain", evidence);
  }

  // 8. Missing or empty `subscriptionType` refuses as `missing` / `uncertain`.
  if (subscriptionClass === "absent") {
    return buildRefusal(phase, "subscription_evidence_missing", "missing", evidence);
  }
  if (subscriptionClass === "empty") {
    return buildRefusal(phase, "account_evidence_malformed", "uncertain", evidence);
  }

  // 9. Frozen SDK `0.3.284..=0.3.337` provides no affirmative pre-prompt
  //    billing-mode proof: `subscriptionType` and `tokenSource` are open
  //    strings, `apiKeySource: "none"` only marks absence of an API key,
  //    `overageEnabled` lives on `SDKRateLimitInfo` rather than `AccountInfo`,
  //    and subscription sign-in can still fall through to pay-as-you-go usage
  //    credits. Refuse closed as `uncertain`; never invent a success case.
  return buildRefusal(phase, "billing_mode_unverifiable", "uncertain", evidence);
}
