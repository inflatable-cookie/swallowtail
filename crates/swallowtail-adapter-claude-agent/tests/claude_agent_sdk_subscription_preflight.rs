//! Synthetic regression tests for the private opt-in Claude Agent SDK
//! subscription preflight classifier (`sidecar/subscription-preflight-classifier.mjs`).
//!
//! Every test here runs under real Node against synthetic in-memory fixtures
//! only: no live provider, no accounts, no user data, no credentials, no paid
//! calls, and no edits to the shared sidecar entry asset.

use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::{Command, Stdio};

const CLASSIFIER_SOURCE: &str = include_str!("../sidecar/subscription-preflight-classifier.mjs");
const PROTOCOL_V1: &str = include_str!("fixtures/claude-agent-sdk-v1/protocol.json");

const INERT_PROVENANCE_LABEL_DEFINITIONS: [(&str, &str); 2] = [
    (
        "ANTHROPIC_API_KEY",
        r#"const ENV_API_KEY_PROVENANCE = "ANTHROPIC_API_KEY";"#,
    ),
    (
        "apiKeyHelper",
        r#"const HELPER_API_KEY_PROVENANCE = "apiKeyHelper";"#,
    ),
];

const DISALLOWED_CLASSIFIER_ACCESS: [&str; 10] = [
    "import ",
    "import(",
    "require(",
    "process",
    "globalThis",
    "console.",
    "fetch(",
    "eval(",
    "Function(",
    "child_process",
];

fn forbidden_specifiers() -> Vec<String> {
    let protocol: Value = serde_json::from_str(PROTOCOL_V1).expect("protocol.json is valid JSON");
    protocol["forbidden_specifiers"]
        .as_array()
        .expect("forbidden_specifiers is an array")
        .iter()
        .map(|specifier| specifier.as_str().expect("specifier is string").to_owned())
        .collect()
}

fn classifier_code_on_line(line: &str, in_block_comment: &mut bool) -> String {
    let mut code = String::new();
    let mut chars = line.chars().peekable();
    let mut string_delimiter = None;
    while let Some(character) = chars.next() {
        if *in_block_comment {
            if character == '*' && chars.peek() == Some(&'/') {
                chars.next();
                *in_block_comment = false;
            }
            continue;
        }
        if let Some(delimiter) = string_delimiter {
            code.push(character);
            if character == '\\' {
                if let Some(escaped) = chars.next() {
                    code.push(escaped);
                }
            } else if character == delimiter {
                string_delimiter = None;
            }
            continue;
        }
        if matches!(character, '"' | '\'' | '`') {
            string_delimiter = Some(character);
            code.push(character);
            continue;
        }
        if character == '/'
            && let Some(next) = chars.peek().copied()
        {
            if next == '/' {
                break;
            }
            if next == '*' {
                chars.next();
                *in_block_comment = true;
                continue;
            }
        }
        code.push(character);
    }
    code.trim().to_owned()
}

fn classifier_code_lines(source: &str) -> Vec<String> {
    let mut in_block_comment = false;
    source
        .lines()
        .map(|line| classifier_code_on_line(line, &mut in_block_comment))
        .filter(|line| !line.is_empty())
        .collect()
}

fn classifier_source_violation(source: &str, forbidden: &[String]) -> Option<String> {
    let mut in_block_comment = false;
    for (line_number, line) in source.lines().enumerate() {
        let code = classifier_code_on_line(line, &mut in_block_comment);
        if code.is_empty() {
            continue;
        }
        for specifier in forbidden {
            if !code.contains(specifier.as_str()) {
                continue;
            }
            let inert_definition =
                INERT_PROVENANCE_LABEL_DEFINITIONS
                    .iter()
                    .any(|(label, definition)| {
                        specifier.as_str() == *label && code.as_str() == *definition
                    });
            if !inert_definition {
                return Some(format!(
                    "line {}: forbidden specifier {specifier:?} in classifier code: {code}",
                    line_number + 1
                ));
            }
        }
        for disallowed in DISALLOWED_CLASSIFIER_ACCESS {
            if code.contains(disallowed) {
                return Some(format!(
                    "line {}: disallowed access {disallowed:?} in classifier code: {code}",
                    line_number + 1
                ));
            }
        }
    }
    None
}

fn classifier_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("sidecar")
        .join("subscription-preflight-classifier.mjs")
}

fn node_executable() -> String {
    std::env::var("SWALLOWTAIL_CLAUDE_AGENT_SDK_NODE").unwrap_or_else(|_| "node".to_owned())
}

/// Runs a small Node ES module script that imports the classifier and reads a
/// JSON payload from stdin, returning the parsed JSON emitted on stdout.
fn run_classifier_script(script: &str, stdin_payload: &Value) -> Value {
    let mut child = Command::new(node_executable())
        .arg("--input-type=module")
        .arg("-e")
        .arg(script)
        .env("CLASSIFIER_PATH", classifier_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn Node to execute subscription preflight classifier");
    {
        let mut stdin = child.stdin.take().expect("child stdin is piped");
        serde_json::to_writer(&mut stdin, stdin_payload).expect("write JSON payload to Node");
    }
    let output = child
        .wait_with_output()
        .expect("wait for Node classifier process");
    assert!(
        output.status.success(),
        "Node classifier script failed (status={}): stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "classifier must not log to stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "classifier script stdout must be valid JSON ({error}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

fn classify_batch(cases: &[Value]) -> Vec<Value> {
    let script = r#"
import { pathToFileURL } from "node:url";
const mod = await import(pathToFileURL(process.env.CLASSIFIER_PATH).href);
const chunks = [];
for await (const chunk of process.stdin) chunks.push(chunk);
const cases = JSON.parse(Buffer.concat(chunks).toString("utf8"));
const results = cases.map((item) => {
  const result = Object.hasOwn(item, "options")
    ? mod.classifySubscriptionPreflight(item.account, item.options)
    : mod.classifySubscriptionPreflight(item.account);
  return {
    frozen: Object.isFrozen(result) && Object.isFrozen(result.evidence),
    result,
  };
});
process.stdout.write(JSON.stringify(results));
"#;
    let payload = Value::Array(cases.to_vec());
    run_classifier_script(script, &payload)
        .as_array()
        .expect("batch output is a JSON array")
        .clone()
}

fn verified_plan(phase: &str) -> Value {
    json!({ "phase": phase, "source": "native_claude_plan", "binding": "matched" })
}

#[test]
fn classifier_source_is_self_contained_nonsecret_and_single_asset_ready() {
    let forbidden = forbidden_specifiers();
    assert!(!forbidden.is_empty());
    for label in ["ANTHROPIC_API_KEY", "apiKeyHelper"] {
        assert!(
            forbidden.iter().any(|specifier| specifier == label),
            "frozen forbidden_specifiers must still include the inert provenance label {label}"
        );
    }
    assert_eq!(
        classifier_source_violation(CLASSIFIER_SOURCE, &forbidden),
        None,
        "classifier code must remain pure, zero-dependency, and limited to exact inert labels"
    );
}

#[test]
fn classifier_uses_only_inert_data_label_definitions() {
    let code_lines = classifier_code_lines(CLASSIFIER_SOURCE);

    for (label, definition) in INERT_PROVENANCE_LABEL_DEFINITIONS {
        let occurrences: Vec<&str> = code_lines
            .iter()
            .map(String::as_str)
            .filter(|line| line.contains(label))
            .collect();
        assert_eq!(
            occurrences,
            vec![definition],
            "inert provenance label {label} must appear only as its exact data-only definition"
        );
    }

    for (identifier, definition) in [
        (
            "ENV_API_KEY_PROVENANCE",
            INERT_PROVENANCE_LABEL_DEFINITIONS[0].1,
        ),
        (
            "HELPER_API_KEY_PROVENANCE",
            INERT_PROVENANCE_LABEL_DEFINITIONS[1].1,
        ),
    ] {
        let references: Vec<&str> = code_lines
            .iter()
            .map(String::as_str)
            .filter(|line| line.contains(identifier))
            .collect();
        let data_use = format!("{identifier},");
        assert_eq!(
            references.len(),
            2,
            "provenance identifier {identifier} must be inert and used only in its definition and data list: {references:?}"
        );
        assert!(references.contains(&definition));
        assert!(references.contains(&data_use.as_str()));
    }

    assert!(
        CLASSIFIER_SOURCE.contains(
            "export const CURRENT_METERED_API_KEY_SOURCES = Object.freeze([\n  ENV_API_KEY_PROVENANCE,\n  HELPER_API_KEY_PROVENANCE,\n  \"/login managed key\",\n]);"
        ),
        "the two transparent labels must remain data entries in the comparison list"
    );

    let script = r#"
import { pathToFileURL } from "node:url";
const mod = await import(pathToFileURL(process.env.CLASSIFIER_PATH).href);
process.stdout.write(JSON.stringify({
  sources: mod.CURRENT_METERED_API_KEY_SOURCES,
  frozen: Object.isFrozen(mod.CURRENT_METERED_API_KEY_SOURCES),
}));
"#;
    let output = run_classifier_script(script, &json!({}));
    assert_eq!(
        output["sources"],
        json!(["ANTHROPIC_API_KEY", "apiKeyHelper", "/login managed key"])
    );
    assert_eq!(output["frozen"], true);
}

#[test]
fn classifier_source_guard_rejects_forbidden_executable_access_and_non_inert_label_use() {
    let forbidden = forbidden_specifiers();
    for (_, definition) in INERT_PROVENANCE_LABEL_DEFINITIONS {
        assert_eq!(
            classifier_source_violation(definition, &forbidden),
            None,
            "exact inert label definition must pass the guard: {definition}"
        );
    }
    assert_eq!(
        classifier_source_violation("/* process.env.ANTHROPIC_API_KEY */", &forbidden),
        None,
        "a pure block comment is not executable classifier code"
    );
    for snippet in [
        r#"const env = process.env.ANTHROPIC_API_KEY;"#,
        r#"const env = process.env["ANTHROPIC_API_KEY"];"#,
        r#"const env = globalThis["ANTHROPIC_API_KEY"];"#,
        r#"const helper = options.apiKeyHelper;"#,
        r#"const helper = apiKeyHelper();"#,
        r#"const settings = { apiKeyHelper: "echo secret" };"#,
        r#"const label = "ANTHROPIC_API_KEY";"#,
        r#"const label = "apiKeyHelper";"#,
        r#"/* ok */ process.env.ANTHROPIC_API_KEY;"#,
        r#"/* ok */ apiKeyHelper();"#,
        "/* block\n*/ process.env.ANTHROPIC_API_KEY;",
        r#"import { readFileSync } from "node:fs";"#,
        r#"const credentials = fetchRemoteCredentials();"#,
        r#"const value = eval("1");"#,
        r#"const helper = child_process.spawn("sh");"#,
    ] {
        assert!(
            classifier_source_violation(snippet, &forbidden).is_some(),
            "source guard must reject forbidden executable or non-inert label use: {snippet}"
        );
    }
}

#[test]
fn classifier_does_not_read_environment_or_resolve_credential_helper() {
    let script = r#"
import { pathToFileURL } from "node:url";
const mod = await import(pathToFileURL(process.env.CLASSIFIER_PATH).href);
const realEnvironment = process.env;
let environmentReads = 0;
let helperReads = 0;
Object.defineProperty(process, "env", {
  configurable: true,
  get() {
    environmentReads += 1;
    throw new Error("forbidden environment access");
  },
});
Object.defineProperty(globalThis, "apiKeyHelper", {
  configurable: true,
  get() {
    helperReads += 1;
    throw new Error("forbidden credential helper access");
  },
});
let results;
try {
  results = {
    envKey: mod.classifySubscriptionPreflight({
      apiProvider: "firstParty",
      tokenSource: "oauth",
      apiKeySource: "ANTHROPIC_API_KEY",
    }),
    helperKey: mod.classifySubscriptionPreflight({
      apiProvider: "firstParty",
      tokenSource: "oauth",
      apiKeySource: "apiKeyHelper",
    }),
    systemInit: mod.classifySubscriptionPreflight(
      {
        apiProvider: "firstParty",
        tokenSource: "oauth",
        apiKeySource: "none",
      },
      { phase: "resume", systemInit: { apiKeySource: "apiKeyHelper" } },
    ),
  };
} finally {
  Object.defineProperty(process, "env", {
    configurable: true,
    enumerable: true,
    writable: true,
    value: realEnvironment,
  });
  delete globalThis.apiKeyHelper;
}
process.stdout.write(JSON.stringify({
  environmentReads,
  helperReads,
  codes: [results.envKey.code, results.helperKey.code, results.systemInit.code],
}));
"#;
    let output = run_classifier_script(script, &json!({}));
    assert_eq!(output["environmentReads"], 0);
    assert_eq!(output["helperReads"], 0);
    assert_eq!(
        output["codes"],
        json!([
            "metered_api_key_source",
            "metered_api_key_source",
            "metered_api_key_source"
        ])
    );
}

#[test]
fn unverified_first_party_subscription_labels_refuse_closed_at_open_and_resume() {
    // Plausible SDK labels cannot establish the effective auth on this query.
    let mut cases = Vec::new();
    for phase in ["open", "resume"] {
        for plan in ["pro", "max", "team", "enterprise", "free", "custom_tier"] {
            cases.push(json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": plan,
                    "tokenSource": "oauth"
                },
                "options": { "phase": phase }
            }));
            cases.push(json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": plan,
                    "tokenSource": "oauth",
                    "apiKeySource": "none"
                },
                "options": {
                    "phase": phase,
                    "systemInit": { "apiKeySource": "none" }
                }
            }));
            cases.push(json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": plan,
                    "apiKeySource": "none"
                },
                "options": { "phase": phase }
            }));
            cases.push(json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": plan
                },
                "options": { "phase": phase }
            }));
        }
    }

    let results = classify_batch(&cases);
    assert_eq!(results.len(), cases.len());
    for (case, entry) in cases.iter().zip(results.iter()) {
        assert_eq!(
            entry["frozen"], true,
            "result must be deeply frozen: {entry}"
        );
        let res = &entry["result"];
        assert_eq!(
            res["contract"], "swallowtail-claude-subscription-preflight-v2",
            "case={case}"
        );
        assert_eq!(res["phase"], case["options"]["phase"], "case={case}");
        assert_eq!(
            res["decision"], "refuse",
            "must never invent allow for {case}: {res}"
        );
        assert_eq!(res["code"], "delegated_auth_missing", "case={case}: {res}");
        assert_eq!(res["category"], "missing", "case={case}: {res}");
    }
}

#[test]
fn verified_plan_admission_is_independent_of_credit_state() {
    for phase in ["open", "resume"] {
        // Model successive turn-stream observations. These are not AccountInfo
        // fields, and neither exhaustion nor credit state is a preflight input.
        let mut cases = Vec::new();
        for rate_limit_info in [
            json!({ "status": "allowed" }),
            json!({ "status": "allowed", "overageEnabled": true, "isUsingOverage": true }),
            json!({ "status": "rejected", "overageEnabled": false }),
            json!({ "status": "rejected" }),
        ] {
            cases.push(json!({
                "account": { "apiProvider": "firstParty" },
                "options": {
                    "phase": phase,
                    "delegatedAuth": verified_plan(phase),
                    "rate_limit_event": { "type": "rate_limit_event", "rate_limit_info": rate_limit_info }
                }
            }));
        }
        cases.push(json!({
            "account": { "apiProvider": "firstParty", "subscriptionType": "arbitrary_plan_label" },
            "options": { "phase": phase, "delegatedAuth": verified_plan(phase) }
        }));
        let results = classify_batch(&cases);
        for entry in &results {
            assert_eq!(entry, &results[0]);
            assert_eq!(entry["frozen"], true);
            assert_eq!(entry["result"]["decision"], "allow");
            assert_eq!(entry["result"]["code"], "verified_claude_plan_auth");
            assert_eq!(entry["result"]["phase"], phase);
        }
    }
}

#[test]
fn source_and_current_account_binding_must_both_be_verified() {
    for phase in ["open", "resume"] {
        let other_phase = if phase == "open" { "resume" } else { "open" };
        let variants = [
            (json!(true), "delegated_auth_unverified", "uncertain"),
            (
                verified_plan(other_phase),
                "delegated_auth_unverified",
                "uncertain",
            ),
            (
                json!({ "phase": phase, "source": "unverified", "binding": "matched" }),
                "delegated_auth_unverified",
                "uncertain",
            ),
            (
                json!({ "phase": phase, "source": "native_claude_plan", "binding": "unverified" }),
                "delegated_auth_unverified",
                "uncertain",
            ),
            (
                json!({ "phase": phase, "source": "oauth", "binding": "matched" }),
                "delegated_auth_unverified",
                "uncertain",
            ),
            (
                json!({ "phase": phase, "source": "native_claude_plan" }),
                "delegated_auth_unverified",
                "uncertain",
            ),
            (
                json!({ "phase": phase, "source": "console_api", "binding": "matched" }),
                "metered_console_auth_source",
                "metered",
            ),
            (
                json!({ "phase": phase, "source": "conflicting", "binding": "matched" }),
                "auth_source_conflict",
                "conflicting",
            ),
            (
                json!({ "phase": phase, "source": "native_claude_plan", "binding": "account_drift" }),
                "account_drift",
                "conflicting",
            ),
        ];
        let cases: Vec<_> = variants
            .iter()
            .map(|(verification, _, _)| {
                json!({
                    "account": {
                        "apiProvider": "firstParty", "subscriptionType": "max",
                        "tokenSource": "oauth", "apiKeySource": "none"
                    },
                    "options": { "phase": phase, "delegatedAuth": verification }
                })
            })
            .collect();
        for ((_, code, category), entry) in variants.into_iter().zip(classify_batch(&cases)) {
            assert_eq!(entry["result"]["decision"], "refuse");
            assert_eq!(entry["result"]["code"], code);
            assert_eq!(entry["result"]["category"], category);
        }
    }
}

#[test]
fn established_metered_sources_refuse_as_metered_and_beat_unrelated_missing_or_malformed_fields() {
    let non_first_party = [
        "bedrock",
        "vertex",
        "foundry",
        "anthropicAws",
        "anthropicGoogleCloud",
        "mantle",
        "gateway",
    ];
    let current_metered_api_key_sources =
        ["ANTHROPIC_API_KEY", "apiKeyHelper", "/login managed key"];

    let mut cases = Vec::new();
    let mut expected_codes = Vec::new();

    for phase in ["open", "resume"] {
        for provider in non_first_party {
            // Clean external provider with subscription/oauth labels.
            cases.push(json!({
                "account": {
                    "apiProvider": provider,
                    "subscriptionType": "max",
                    "tokenSource": "oauth"
                },
                "options": { "phase": phase, "delegatedAuth": verified_plan(phase) }
            }));
            expected_codes.push("metered_non_first_party_provider");

            // External provider with malformed optional systemInit array must still classify as metered.
            cases.push(json!({
                "account": {
                    "apiProvider": provider
                },
                "options": {
                    "phase": phase,
                    "delegatedAuth": verified_plan(phase),
                    "systemInit": []
                }
            }));
            expected_codes.push("metered_non_first_party_provider");
        }

        for source in current_metered_api_key_sources {
            // Current metered apiKeySource on firstParty with subscription/oauth labels.
            cases.push(json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "max",
                    "tokenSource": "oauth",
                    "apiKeySource": source
                },
                "options": { "phase": phase, "delegatedAuth": verified_plan(phase) }
            }));
            expected_codes.push("metered_api_key_source");

            // Current metered apiKeySource with missing apiProvider must still classify as metered.
            cases.push(json!({
                "account": {
                    "apiKeySource": source
                },
                "options": { "phase": phase, "delegatedAuth": verified_plan(phase) }
            }));
            expected_codes.push("metered_api_key_source");

            // Current metered apiKeySource with unknown apiProvider must still classify as metered.
            cases.push(json!({
                "account": {
                    "apiProvider": "custom-unknown",
                    "apiKeySource": source
                },
                "options": { "phase": phase, "delegatedAuth": verified_plan(phase) }
            }));
            expected_codes.push("metered_api_key_source");

            // Current metered apiKeySource on systemInit with valid or missing account.
            cases.push(json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "max",
                    "tokenSource": "oauth"
                },
                "options": {
                    "phase": phase,
                    "delegatedAuth": verified_plan(phase),
                    "systemInit": { "apiKeySource": source }
                }
            }));
            expected_codes.push("metered_api_key_source");

            cases.push(json!({
                "account": null,
                "options": {
                    "phase": phase,
                    "delegatedAuth": verified_plan(phase),
                    "systemInit": { "apiKeySource": source }
                }
            }));
            expected_codes.push("metered_api_key_source");
        }
    }

    // Even with malformed options (`phase: "turn"` or `options: null`), established
    // metered evidence on `account` stays `metered`.
    cases.push(json!({
        "account": { "apiProvider": "bedrock" },
        "options": { "phase": "turn" }
    }));
    expected_codes.push("metered_non_first_party_provider");
    cases.push(json!({
        "account": { "apiKeySource": "ANTHROPIC_API_KEY" },
        "options": null
    }));
    expected_codes.push("metered_api_key_source");

    let results = classify_batch(&cases);
    for ((case, expected), entry) in cases.iter().zip(expected_codes.iter()).zip(results.iter()) {
        assert_eq!(entry["frozen"], true);
        let res = &entry["result"];
        assert_eq!(res["decision"], "refuse", "case={case}: {res}");
        assert_eq!(res["category"], "metered", "case={case}: {res}");
        assert_eq!(res["code"], *expected, "case={case}: {res}");
    }
}

#[test]
fn legacy_api_key_sources_and_open_token_sources_refuse_as_uncertain_not_metered() {
    let legacy_api_key_sources = ["user", "project", "org", "temporary", "oauth"];
    let unverified_token_sources = [
        "ANTHROPIC_AUTH_TOKEN",
        "ANTHROPIC_API_KEY",
        "apiKeyHelper",
        "user",
        "claudeAi",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "custom_token_source",
    ];

    let mut cases = Vec::new();
    let mut expected_codes = Vec::new();

    for phase in ["open", "resume"] {
        for source in legacy_api_key_sources {
            cases.push(json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "max",
                    "apiKeySource": source
                },
                "options": { "phase": phase, "delegatedAuth": verified_plan(phase) }
            }));
            expected_codes.push("legacy_api_key_source");

            cases.push(json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "max",
                    "tokenSource": "oauth"
                },
                "options": {
                    "phase": phase,
                    "delegatedAuth": verified_plan(phase),
                    "systemInit": { "apiKeySource": source }
                }
            }));
            expected_codes.push("legacy_api_key_source");
        }

        for source in unverified_token_sources {
            cases.push(json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "max",
                    "tokenSource": source,
                    "apiKeySource": "none"
                },
                "options": { "phase": phase, "delegatedAuth": verified_plan(phase) }
            }));
            expected_codes.push("token_source_unverified");
        }
    }

    let results = classify_batch(&cases);
    for ((case, expected), entry) in cases.iter().zip(expected_codes.iter()).zip(results.iter()) {
        assert_eq!(entry["frozen"], true);
        let res = &entry["result"];
        assert_eq!(res["decision"], "refuse", "case={case}: {res}");
        assert_eq!(
            res["category"], "uncertain",
            "legacy/open-string labels must not claim proven metering for {case}: {res}"
        );
        assert_eq!(res["code"], *expected, "case={case}: {res}");
    }
}

#[test]
fn missing_malformed_inherited_and_legacy_no_key_inputs_fail_closed() {
    let cases_with_expected: Vec<(Value, &str, &str)> = vec![
        // Missing or non-object account.
        (
            json!({ "account": null }),
            "account_evidence_missing",
            "missing",
        ),
        (
            json!({ "account": [] }),
            "account_evidence_missing",
            "missing",
        ),
        (
            json!({ "account": "firstParty" }),
            "account_evidence_missing",
            "missing",
        ),
        (
            json!({ "account": 42 }),
            "account_evidence_missing",
            "missing",
        ),
        // Missing or unrecognized apiProvider.
        (json!({ "account": {} }), "api_provider_missing", "missing"),
        (
            json!({ "account": { "apiProvider": "firstparty", "subscriptionType": "max", "tokenSource": "oauth" } }),
            "api_provider_unrecognized",
            "uncertain",
        ),
        (
            json!({ "account": { "apiProvider": "custom-proxy", "subscriptionType": "max", "tokenSource": "oauth" } }),
            "api_provider_unrecognized",
            "uncertain",
        ),
        (
            json!({ "account": { "apiProvider": "", "subscriptionType": "max", "tokenSource": "oauth" } }),
            "api_provider_unrecognized",
            "uncertain",
        ),
        // The backend and ambiguous source labels leave query auth unverified.
        (
            json!({ "account": { "apiProvider": "firstParty" } }),
            "delegated_auth_missing",
            "missing",
        ),
        (
            json!({ "account": { "apiProvider": "firstParty", "apiKeySource": "none" } }),
            "delegated_auth_missing",
            "missing",
        ),
        (
            json!({ "account": { "apiProvider": "firstParty", "tokenSource": "none" } }),
            "delegated_auth_missing",
            "missing",
        ),
        (
            json!({ "account": { "apiProvider": "firstParty", "tokenSource": "oauth" } }),
            "delegated_auth_missing",
            "missing",
        ),
        // Unrecognized apiKeySource / systemInit.apiKeySource.
        (
            json!({ "account": { "apiProvider": "firstParty", "subscriptionType": "max", "tokenSource": "oauth", "apiKeySource": "custom_source" } }),
            "api_key_source_unrecognized",
            "uncertain",
        ),
        (
            json!({ "account": { "apiProvider": "firstParty", "subscriptionType": "max", "tokenSource": "oauth", "apiKeySource": "" } }),
            "api_key_source_unrecognized",
            "uncertain",
        ),
        (
            json!({
                "account": { "apiProvider": "firstParty", "subscriptionType": "max", "tokenSource": "oauth" },
                "options": { "phase": "open", "systemInit": { "apiKeySource": "unknown" } }
            }),
            "system_init_api_key_source_unrecognized",
            "uncertain",
        ),
        (
            json!({
                "account": { "apiProvider": "firstParty", "subscriptionType": "max", "tokenSource": "oauth" },
                "options": { "phase": "resume", "systemInit": {} }
            }),
            "system_init_api_key_source_unrecognized",
            "uncertain",
        ),
        // Legacy `oauth` with `none` on apiKeySource or open-string tokenSource
        // must remain bounded `uncertain`, never `conflicting`.
        (
            json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "max",
                    "apiKeySource": "oauth",
                    "tokenSource": "none"
                },
                "options": { "phase": "open" }
            }),
            "legacy_api_key_source",
            "uncertain",
        ),
        (
            json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "max",
                    "tokenSource": "oauth",
                    "apiKeySource": "oauth"
                },
                "options": {
                    "phase": "open",
                    "systemInit": { "apiKeySource": "none" }
                }
            }),
            "legacy_api_key_source",
            "uncertain",
        ),
        (
            json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "max",
                    "tokenSource": "oauth",
                    "apiKeySource": "oauth"
                },
                "options": {
                    "phase": "resume",
                    "systemInit": { "apiKeySource": "none" }
                }
            }),
            "legacy_api_key_source",
            "uncertain",
        ),
        (
            json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "max",
                    "tokenSource": "oauth",
                    "apiKeySource": "none"
                },
                "options": {
                    "phase": "open",
                    "systemInit": { "apiKeySource": "oauth" }
                }
            }),
            "legacy_api_key_source",
            "uncertain",
        ),
        (
            json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "max",
                    "tokenSource": "none"
                },
                "options": {
                    "phase": "resume",
                    "systemInit": { "apiKeySource": "oauth" }
                }
            }),
            "legacy_api_key_source",
            "uncertain",
        ),
        // Malformed source fields and invalid options.
        (
            json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "max",
                    "tokenSource": 123
                }
            }),
            "account_evidence_malformed",
            "uncertain",
        ),
        (
            json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "max",
                    "apiKeySource": null
                }
            }),
            "account_evidence_malformed",
            "uncertain",
        ),
        (
            json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "max",
                    "tokenSource": "oauth"
                },
                "options": { "phase": "open", "systemInit": [] }
            }),
            "account_evidence_malformed",
            "uncertain",
        ),
        (
            json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "max",
                    "tokenSource": "oauth"
                },
                "options": { "phase": "turn" }
            }),
            "account_evidence_malformed",
            "uncertain",
        ),
        (
            json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "max",
                    "tokenSource": "oauth"
                },
                "options": null
            }),
            "account_evidence_malformed",
            "uncertain",
        ),
    ];

    let inputs: Vec<Value> = cases_with_expected
        .iter()
        .map(|(c, _, _)| c.clone())
        .collect();
    let results = classify_batch(&inputs);
    for ((case, expected_code, expected_category), entry) in
        cases_with_expected.iter().zip(results.iter())
    {
        assert_eq!(entry["frozen"], true);
        let res = &entry["result"];
        assert_eq!(res["decision"], "refuse", "case={case}: {res}");
        assert_eq!(res["code"], *expected_code, "case={case}: {res}");
        assert_eq!(res["category"], *expected_category, "case={case}: {res}");
    }

    // Inherited prototype properties must never spoof AccountInfo evidence.
    let proto_script = r#"
import { pathToFileURL } from "node:url";
const mod = await import(pathToFileURL(process.env.CLASSIFIER_PATH).href);
const spoofed = Object.create({
  apiProvider: "firstParty",
  subscriptionType: "max",
  tokenSource: "oauth",
  apiKeySource: "none",
});
const verified = { phase: "open", source: "native_claude_plan", binding: "matched" };
const inherited = mod.classifySubscriptionPreflight(spoofed, { delegatedAuth: verified });
const account = { apiProvider: "firstParty", delegatedAuth: verified };
const accountSupplied = mod.classifySubscriptionPreflight(account);
const inheritedVerification = mod.classifySubscriptionPreflight(account, {
  delegatedAuth: Object.create(verified),
});
process.stdout.write(JSON.stringify({ inherited, accountSupplied, inheritedVerification }));
"#;
    let proto_res = run_classifier_script(proto_script, &json!({}));
    assert_eq!(proto_res["inherited"]["code"], "api_provider_missing");
    assert_eq!(
        proto_res["accountSupplied"]["code"],
        "delegated_auth_missing"
    );
    assert_eq!(
        proto_res["inheritedVerification"]["code"],
        "delegated_auth_unverified"
    );
}

#[test]
fn classifier_never_accesses_identifiers_or_leaks_raw_secrets() {
    let script = r#"
import { pathToFileURL } from "node:url";
const mod = await import(pathToFileURL(process.env.CLASSIFIER_PATH).href);

function trapIdentifiers(base) {
  const obj = { ...base };
  Object.defineProperty(obj, "email", {
    enumerable: true,
    get() {
      throw new Error("forbidden access to account.email");
    },
  });
  Object.defineProperty(obj, "organization", {
    enumerable: true,
    get() {
      throw new Error("forbidden access to account.organization");
    },
  });
  return obj;
}

const unverifiable = mod.classifySubscriptionPreflight(
  trapIdentifiers({
    apiProvider: "firstParty",
    subscriptionType: "max",
    tokenSource: "oauth",
    apiKeySource: "none",
  }),
  { phase: "open" },
);

const refusedUnknownSecrets = mod.classifySubscriptionPreflight(
  trapIdentifiers({
    apiProvider: "fixture-provider-SENTINEL",
    subscriptionType: "fixture-plan-SENTINEL",
    tokenSource: "bearer-SENTINEL_TOKEN",
    apiKeySource: "/fixture/private/SENTINEL_KEY_PATH",
  }),
  { phase: "resume", systemInit: { apiKeySource: "fixture-init-SENTINEL" } },
);

const verified = mod.classifySubscriptionPreflight(
  trapIdentifiers({ apiProvider: "firstParty", subscriptionType: "fixture-plan-SENTINEL" }),
  {
    delegatedAuth: {
      phase: "open", source: "native_claude_plan", binding: "matched",
      get credentials() { throw new Error("forbidden access to credentials"); },
      get accountId() { throw new Error("forbidden access to identity"); },
    },
    get rate_limit_event() { throw new Error("forbidden access to credit state"); },
  },
);

const refusedMetered = mod.classifySubscriptionPreflight(
  trapIdentifiers({
    apiProvider: "firstParty",
    subscriptionType: "max",
    tokenSource: "oauth",
    apiKeySource: "ANTHROPIC_API_KEY",
  }),
  { phase: "resume" },
);

process.stdout.write(JSON.stringify({ verified, unverifiable, refusedUnknownSecrets, refusedMetered }));
"#;

    let output = run_classifier_script(script, &json!({}));
    assert_eq!(output["verified"]["decision"], "allow");
    assert_eq!(output["unverifiable"]["decision"], "refuse");
    assert_eq!(output["unverifiable"]["code"], "delegated_auth_missing");
    assert_eq!(output["refusedUnknownSecrets"]["decision"], "refuse");
    assert_eq!(
        output["refusedUnknownSecrets"]["code"],
        "api_provider_unrecognized"
    );
    assert_eq!(output["refusedMetered"]["decision"], "refuse");
    assert_eq!(output["refusedMetered"]["code"], "metered_api_key_source");

    let serialized = output.to_string();
    for sentinel in [
        "SENTINEL",
        "fixture-provider",
        "fixture-plan",
        "fixture-init",
        "bearer-",
        "/fixture/private",
        "email",
        "organization",
        "ANTHROPIC_API_KEY",
    ] {
        assert!(
            !serialized.contains(sentinel),
            "classifier output must never leak raw secret/identifier/value {sentinel:?}: {serialized}"
        );
    }
}
