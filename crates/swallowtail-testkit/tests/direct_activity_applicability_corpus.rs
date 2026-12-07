use serde_json::Value;
use std::collections::BTreeSet;

const INVENTORY: &str = include_str!("fixtures/direct-activity-applicability.json");

const ALIBABA_POSITIVE: &str = include_str!(
    "fixtures/provider-evidence/swallowtail-adapter-alibaba-model-studio/tests/fixtures/model-studio-2026-07-22/success.sse"
);
const ALIBABA_UNAVAILABLE: &str = include_str!(
    "fixtures/provider-evidence/swallowtail-adapter-alibaba-model-studio/tests/fixtures/model-studio-2026-07-22/reasoning.sse"
);
const KIMI_POSITIVE: &str = include_str!(
    "fixtures/provider-evidence/swallowtail-protocol-openai-chat/tests/fixtures/kimi-platform-k3-2026-07-21/success.sse"
);
const OLLAMA_POSITIVE: &str = include_str!(
    "fixtures/provider-evidence/swallowtail-adapter-ollama/tests/fixtures/ollama-native-v0.14.0-v0.32.1/chat-success.ndjson"
);
const OLLAMA_UNAVAILABLE: &str = include_str!(
    "fixtures/provider-evidence/swallowtail-adapter-ollama/tests/fixtures/ollama-native-v0.14.0-v0.32.1/chat-unsupported.ndjson"
);
const LLAMA_POSITIVE: &str = include_str!(
    "fixtures/provider-evidence/swallowtail-adapter-llama-cpp/tests/fixtures/llama-cpp-b9910-openai-chat/success.sse"
);
const LLAMA_UNAVAILABLE: &str = include_str!(
    "fixtures/provider-evidence/swallowtail-adapter-llama-cpp/tests/fixtures/llama-cpp-b9910-openai-chat/unsupported-semantics.sse"
);

const ALIBABA_UNKNOWN: &str = include_str!(
    "fixtures/provider-evidence/swallowtail-adapter-alibaba-model-studio/tests/fixtures/model-studio-2026-07-22/unknown.sse"
);
const KIMI_UNKNOWN: &str = include_str!(
    "fixtures/provider-evidence/swallowtail-protocol-openai-chat/tests/fixtures/kimi-platform-k3-2026-07-21/unknown.sse"
);
const OLLAMA_MALFORMED: &str = include_str!(
    "fixtures/provider-evidence/swallowtail-adapter-ollama/tests/fixtures/ollama-native-v0.14.0-v0.32.1/chat-malformed.ndjson"
);
const LLAMA_FAILURE: &str = include_str!(
    "fixtures/provider-evidence/swallowtail-adapter-llama-cpp/tests/fixtures/llama-cpp-b9910-openai-chat/midstream-error.sse"
);

#[test]
fn every_non_harness_production_route_and_operation_is_classified() {
    let inventory = json(INVENTORY);
    assert_eq!(
        inventory["contract"],
        "044-observable-agent-activity-and-disclosure"
    );
    let routes = inventory["routes"].as_array().expect("routes are an array");
    assert_eq!(routes.len(), 6);
    assert_eq!(inventory["route_count"], 6);

    let ids: BTreeSet<_> = routes
        .iter()
        .map(|route| route["id"].as_str().expect("route id is text"))
        .collect();
    assert_eq!(
        ids,
        BTreeSet::from([
            "alibaba.conversations",
            "gemini.live",
            "kimi-platform.chat",
            "llama-cpp.attached",
            "llama-cpp.owned",
            "ollama.attached",
        ])
    );

    let ordinary_count: usize = routes
        .iter()
        .map(|route| {
            route["ordinary_profiles"]
                .as_array()
                .expect("ordinary profiles are an array")
                .len()
        })
        .sum();
    assert_eq!(ordinary_count, 6);
    assert_eq!(inventory["ordinary_text_profile_count"], 6);

    let not_applicable_count: usize = routes
        .iter()
        .map(|route| {
            route["non_activity_operations"]
                .as_array()
                .expect("non-activity operations are an array")
                .len()
        })
        .sum::<usize>()
        + inventory["auxiliary_catalogues"]
            .as_array()
            .expect("auxiliary catalogues are an array")
            .len();
    assert_eq!(not_applicable_count, 7);
    assert_eq!(inventory["not_applicable_operation_count"], 7);
}

#[test]
fn text_profiles_keep_available_unavailable_and_separate_evidence_exact() {
    let inventory = json(INVENTORY);
    for route in inventory["routes"].as_array().expect("route array") {
        for profile in route["ordinary_profiles"]
            .as_array()
            .expect("ordinary profiles")
        {
            assert_eq!(profile["applicability"], "available");
            assert_eq!(profile["assistant_message"], "available");
            for field in ["lifecycle", "correlation", "ownership", "disclosure"] {
                assert!(
                    profile[field]
                        .as_str()
                        .is_some_and(|value| !value.is_empty()),
                    "{} {} is missing {field}",
                    route["id"],
                    profile["operation"]
                );
            }
        }
        assert!(
            route["reasoning_boundary"]
                .as_str()
                .is_some_and(|value| !value.is_empty()),
            "{} is missing a reasoning boundary",
            route["id"]
        );
    }

    assert!(ALIBABA_POSITIVE.contains("\"type\":\"response.output_item.added\""));
    assert!(ALIBABA_POSITIVE.contains("\"item_id\":\"msg_output_01\""));
    assert!(ALIBABA_UNAVAILABLE.contains("reasoning_summary_text.delta"));

    assert!(KIMI_POSITIVE.contains("\"reasoning_content\""));
    assert!(KIMI_POSITIVE.contains("\"delta\":{\"content\""));

    assert!(OLLAMA_POSITIVE.contains("\"role\":\"assistant\""));
    assert!(!OLLAMA_POSITIVE.contains("\"thinking\""));
    assert!(OLLAMA_UNAVAILABLE.contains("\"thinking\":\"private reasoning\""));

    assert!(LLAMA_POSITIVE.contains("\"role\":\"assistant\""));
    assert!(LLAMA_UNAVAILABLE.contains("reasoning_content"));
}

#[test]
fn kimi_text_profile_bounds_reasoning_disclosure() {
    let inventory = json(INVENTORY);
    let routes = inventory["routes"].as_array().expect("route array");

    let kimi = route(routes, "kimi-platform.chat");
    assert_eq!(
        profile(kimi, "structured-run")["reasoning_summary"],
        "available"
    );
    assert!(
        profile(kimi, "structured-run")["disclosure"]
            .as_str()
            .expect("disclosure")
            .contains("never complete reasoning")
    );
}

#[test]
fn realtime_catalogue_inventory_and_serving_stay_not_applicable() {
    let inventory = json(INVENTORY);
    let routes = inventory["routes"].as_array().expect("route array");
    let live = route(routes, "gemini.live");
    assert!(
        live["ordinary_profiles"]
            .as_array()
            .expect("ordinary profiles")
            .is_empty()
    );
    assert_eq!(
        live["non_activity_operations"][0]["operation"],
        "realtime-media-session"
    );
    assert_eq!(
        live["non_activity_operations"][0]["applicability"],
        "not-applicable"
    );

    let serving = route(routes, "llama-cpp.owned");
    assert_eq!(
        serving["non_activity_operations"][0]["operation"],
        "serving-lifecycle"
    );
    assert_eq!(
        serving["non_activity_operations"][0]["applicability"],
        "not-applicable"
    );

    for operation in routes
        .iter()
        .flat_map(|route| {
            route["non_activity_operations"]
                .as_array()
                .expect("non-activity operations")
        })
        .chain(
            inventory["auxiliary_catalogues"]
                .as_array()
                .expect("auxiliary catalogues"),
        )
    {
        assert_eq!(operation["applicability"], "not-applicable");
    }
}

#[test]
fn positive_unknown_malformed_and_failure_corpora_remain_bounded() {
    assert!(ALIBABA_UNKNOWN.contains("response.provider_metadata"));
    assert!(KIMI_UNKNOWN.contains("future_semantic"));

    assert!(OLLAMA_MALFORMED.contains("\"message\":"));
    assert!(!OLLAMA_MALFORMED.trim_end().ends_with('}'));

    assert!(LLAMA_FAILURE.contains("\"error\""));

    for forbidden in ["authorization", "api_key", "credential_value"] {
        assert!(
            !INVENTORY.contains(forbidden),
            "inventory must not carry secret-bearing field {forbidden}"
        );
    }
}

fn json(input: &str) -> Value {
    serde_json::from_str(input).expect("fixture is valid JSON")
}

fn route<'a>(routes: &'a [Value], id: &str) -> &'a Value {
    routes
        .iter()
        .find(|route| route["id"] == id)
        .unwrap_or_else(|| panic!("missing route {id}"))
}

fn profile<'a>(route: &'a Value, operation: &str) -> &'a Value {
    route["ordinary_profiles"]
        .as_array()
        .expect("ordinary profiles")
        .iter()
        .find(|profile| profile["operation"] == operation)
        .unwrap_or_else(|| panic!("missing operation {operation}"))
}
