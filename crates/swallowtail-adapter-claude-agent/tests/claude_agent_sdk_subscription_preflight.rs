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

#[test]
fn classifier_source_is_self_contained_nonsecret_and_single_asset_ready() {
    let protocol: Value = serde_json::from_str(PROTOCOL_V1).expect("protocol.json is valid JSON");
    let forbidden = protocol["forbidden_specifiers"]
        .as_array()
        .expect("forbidden_specifiers is an array");
    assert!(!forbidden.is_empty());

    for line in CLASSIFIER_SOURCE.lines() {
        let code = line.trim_start();
        if code.starts_with("//") || code.starts_with('*') || code.starts_with("/*") {
            continue;
        }
        for specifier in forbidden {
            let specifier = specifier.as_str().expect("specifier is string");
            assert!(
                !code.contains(specifier),
                "classifier code must stay compatible with single-asset forbidden specifier {specifier}: {code}"
            );
        }
        for disallowed in [
            "import ", "import(", "require(", "process.", "console.", "fetch(",
        ] {
            assert!(
                !code.contains(disallowed),
                "classifier must remain pure and zero-dependency (found {disallowed:?}): {code}"
            );
        }
    }
}

#[test]
fn unverified_first_party_subscription_labels_refuse_closed_at_open_and_resume() {
    // Frozen SDK 0.3.284..=0.3.337 exposes no affirmative pre-prompt billing-mode
    // proof on AccountInfo: subscriptionType and tokenSource are open strings,
    // apiKeySource: "none" marks only absence of an API key, overageEnabled
    // belongs to SDKRateLimitInfo, and subscription sign-in can still fall
    // through to pay-as-you-go usage credits. Never invent a success case.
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
            res["contract"], "swallowtail-claude-subscription-preflight-v1",
            "case={case}"
        );
        assert_eq!(res["phase"], case["options"]["phase"], "case={case}");
        assert_eq!(
            res["decision"], "refuse",
            "must never invent allow for {case}: {res}"
        );
        assert_eq!(
            res["code"], "billing_mode_unverifiable",
            "case={case}: {res}"
        );
        assert_eq!(res["category"], "uncertain", "case={case}: {res}");
        assert_eq!(
            res["evidence"]["apiProviderClass"], "firstParty",
            "case={case}"
        );
        assert_eq!(
            res["evidence"]["subscriptionClass"], "present_unverified",
            "case={case}"
        );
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
                "options": { "phase": phase }
            }));
            expected_codes.push("metered_non_first_party_provider");

            // External provider with malformed optional systemInit array must still classify as metered.
            cases.push(json!({
                "account": {
                    "apiProvider": provider
                },
                "options": {
                    "phase": phase,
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
                "options": { "phase": phase }
            }));
            expected_codes.push("metered_api_key_source");

            // Current metered apiKeySource with missing apiProvider must still classify as metered.
            cases.push(json!({
                "account": {
                    "apiKeySource": source
                },
                "options": { "phase": phase }
            }));
            expected_codes.push("metered_api_key_source");

            // Current metered apiKeySource with unknown apiProvider must still classify as metered.
            cases.push(json!({
                "account": {
                    "apiProvider": "custom-unknown",
                    "apiKeySource": source
                },
                "options": { "phase": phase }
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
                    "systemInit": { "apiKeySource": source }
                }
            }));
            expected_codes.push("metered_api_key_source");

            cases.push(json!({
                "account": null,
                "options": {
                    "phase": phase,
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
                "options": { "phase": phase }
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
                "options": { "phase": phase }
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
fn missing_conflicting_malformed_and_prototype_inputs_fail_closed() {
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
        // firstParty alone, none alone, or oauth alone without subscriptionType -> missing (never metered).
        (
            json!({ "account": { "apiProvider": "firstParty" } }),
            "subscription_evidence_missing",
            "missing",
        ),
        (
            json!({ "account": { "apiProvider": "firstParty", "apiKeySource": "none" } }),
            "subscription_evidence_missing",
            "missing",
        ),
        (
            json!({ "account": { "apiProvider": "firstParty", "tokenSource": "none" } }),
            "subscription_evidence_missing",
            "missing",
        ),
        (
            json!({ "account": { "apiProvider": "firstParty", "tokenSource": "oauth" } }),
            "subscription_evidence_missing",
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
        // Malformed field types, empty subscriptionType, and invalid options.
        (
            json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "",
                    "tokenSource": "oauth"
                }
            }),
            "account_evidence_malformed",
            "uncertain",
        ),
        (
            json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": "   ",
                    "tokenSource": "oauth"
                }
            }),
            "account_evidence_malformed",
            "uncertain",
        ),
        (
            json!({
                "account": {
                    "apiProvider": "firstParty",
                    "subscriptionType": true,
                    "tokenSource": "oauth"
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
process.stdout.write(JSON.stringify(mod.classifySubscriptionPreflight(spoofed)));
"#;
    let proto_res = run_classifier_script(proto_script, &json!({}));
    assert_eq!(proto_res["decision"], "refuse");
    assert_eq!(proto_res["code"], "api_provider_missing");
    assert_eq!(proto_res["category"], "missing");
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

const refusedMetered = mod.classifySubscriptionPreflight(
  trapIdentifiers({
    apiProvider: "firstParty",
    subscriptionType: "max",
    tokenSource: "oauth",
    apiKeySource: "ANTHROPIC_API_KEY",
  }),
  { phase: "resume" },
);

process.stdout.write(JSON.stringify({ unverifiable, refusedUnknownSecrets, refusedMetered }));
"#;

    let output = run_classifier_script(script, &json!({}));
    assert_eq!(output["unverifiable"]["decision"], "refuse");
    assert_eq!(output["unverifiable"]["code"], "billing_mode_unverifiable");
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
