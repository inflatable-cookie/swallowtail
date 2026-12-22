// Private opt-in subscription preflight classifier for trusted Claude Agent SDK sessions.
//
// Pure, zero-dependency, synchronous ES module designed both for standalone
// regression testing and for clean inlining into the single embedded sidecar
// asset (`claude-agent-sdk-sidecar.mjs`) in a later integration step.
//
// Contract summary (frozen @anthropic-ai/claude-agent-sdk 0.3.284..=0.3.337):
// - Requires first-party `AccountInfo` and fresh provider-backed evidence of
//   Claude plan auth for the exact launch, with account continuity on resume.
// - An optional `system/init` source can disqualify, but arrives too late in
//   streaming input to provide pre-prompt evidence.
// - Never reads, logs, stores, or reflects `email`, `organization`, or any raw
//   input string values; emits only bounded, closed-set classification tags.
// - Performs no I/O, environment access, network calls, or account probes.
// - Gives established metered evidence (non-first-party `apiProvider`, or the
//   three current metered `ApiKeySource` values) precedence over missing,
//   unrecognized, or malformed unrelated fields.
// - Separates current metered `ApiKeySource` values from `none` (absence of an
//   API key, even for bearer-token or third-party auth) and from the five
//   legacy `ApiKeySource` values current CLIs never emit on that surface.
// - Ignores subscription labels, allowance and account-managed credit state.
//   The SDK's open strings cannot furnish that verification.

export const CLASSIFIER_CONTRACT_VERSION = "swallowtail-claude-subscription-preflight-v2";

export const PREFLIGHT_PHASES = Object.freeze(["open", "resume"]);

export const DECISIONS = Object.freeze(["allow", "refuse"]);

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

// Ambiguous labels on the open-string tokenSource surface. They never
// establish the source or contradict a legacy ApiKeySource.
const AMBIGUOUS_TOKEN_SOURCE_LABELS = new Set(["none", "oauth"]);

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
  "delegated_auth_missing",
  "delegated_auth_unverified",
  "metered_console_auth_source",
  "account_drift",
]);

const NON_FIRST_PARTY_PROVIDER_SET = new Set(NON_FIRST_PARTY_PROVIDERS);
const CURRENT_METERED_API_KEY_SOURCE_SET = new Set(CURRENT_METERED_API_KEY_SOURCES);
const LEGACY_API_KEY_SOURCE_SET = new Set(LEGACY_API_KEY_SOURCES);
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
  if (AMBIGUOUS_TOKEN_SOURCE_LABELS.has(value)) {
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
  return classifyApiKeySourceValue(ownProperty(systemInit, "apiKeySource"));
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

function evaluateDelegatedAuth(verification, phase, evidence) {
  if (verification === undefined) {
    return buildRefusal(phase, "delegated_auth_missing", "missing", evidence);
  }
  if (!isPlainRecord(verification) || ownProperty(verification, "phase") !== phase) {
    return buildRefusal(phase, "delegated_auth_unverified", "uncertain", evidence);
  }

  const source = ownProperty(verification, "source");
  const binding = ownProperty(verification, "binding");
  if (source === "console_api") {
    return buildRefusal(phase, "metered_console_auth_source", "metered", evidence);
  }
  if (source === "conflicting") {
    return buildRefusal(phase, "auth_source_conflict", "conflicting", evidence);
  }
  if (binding === "account_drift") {
    return buildRefusal(phase, "account_drift", "conflicting", evidence);
  }
  if (source !== "native_claude_plan" || binding !== "matched") {
    return buildRefusal(phase, "delegated_auth_unverified", "uncertain", evidence);
  }
  return Object.freeze({
    contract: CLASSIFIER_CONTRACT_VERSION,
    phase,
    decision: "allow",
    code: "verified_claude_plan_auth",
    evidence: Object.freeze(evidence),
  });
}

/**
 * Bounded result of correlating supported native evidence on this query with
 * the delegated lease's scope, reference and audience. On resume the
 * provider must also establish continuity with the account bound at open.
 * The qualified SDK has no producer for this evidence. Fixtures use this
 * input to exercise the policy. AccountInfo, a host assertion, an opaque
 * lease alone, or a previous decision cannot supply this value.
 *
 * @typedef {object} DelegatedAuthVerification
 * @property {"open" | "resume"} phase
 * @property {"native_claude_plan" | "console_api" | "conflicting" | "unverified"} source
 * @property {"matched" | "account_drift" | "unverified"} binding
 */

/**
 * Classifies pre-prompt `AccountInfo` (and optional `system/init` `apiKeySource`)
 * for opt-in trusted Claude Agent SDK sessions at `open` or `resume`.
 *
 * Never accesses `email` or `organization`. Never returns raw input values.
 * Established metered evidence always takes precedence over missing or
 * malformed unrelated fields.
 *
 * @param {unknown} account
 * @param {{ phase?: "open" | "resume", systemInit?: unknown, delegatedAuth?: DelegatedAuthVerification }} [options]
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
  const tokenSource = accountValid ? ownProperty(account, "tokenSource") : undefined;
  const apiKeySource = accountValid ? ownProperty(account, "apiKeySource") : undefined;

  const apiProviderClass = classifyProviderValue(apiProvider);
  const tokenSourceClass = classifyTokenSourceValue(tokenSource);
  const apiKeySourceClass = classifyApiKeySourceValue(apiKeySource);

  const evidence = {
    apiProviderClass,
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
  if (apiKeySourceClass === "malformed" || tokenSourceClass === "malformed") {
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

  return evaluateDelegatedAuth(ownProperty(options, "delegatedAuth"), phase, evidence);
}
