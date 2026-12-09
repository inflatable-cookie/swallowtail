use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use swallowtail_adapter_pi::{
    PI_SDK_SIDECAR_NODE_AXIS, PI_SDK_SIDECAR_PACKAGE_AXIS, PI_SDK_SIDECAR_SIDECAR_AXIS,
    PI_SDK_SIDECAR_WIRE_AXIS, pi_sdk_sidecar_node_claim, pi_sdk_sidecar_package_claim,
    pi_sdk_sidecar_sidecar_claim, pi_sdk_sidecar_wire_claim,
};
use swallowtail_core::{
    InterfaceCompatibilityAssessment, InterfaceSupportStatus, InterfaceVersion,
};

const PROTOCOL: &str = include_str!("fixtures/pi-sdk-sidecar-v1/protocol.json");
const SIDECAR: &str = include_str!("../sidecar/pi-sdk-sidecar.mjs");
const SDK_QUALIFICATION: &str = include_str!(
    "fixtures/node-22-23-3-qualification/400-pi-sdk-sidecar-1-1-0-identity-and-qualification.txt"
);
const NODE_TLS_PROOF: &str = include_str!(
    "fixtures/node-22-23-3-qualification/396-pi-sdk-sidecar-node-22-23-3-tls-offline-proof.json"
);
const NODE_HOP_REVIEW: &str = include_str!(
    "fixtures/node-22-23-3-qualification/396-pi-sdk-sidecar-node-22-23-3-hop-review.json"
);
const NODE_TREE_DIFF: &str = include_str!(
    "fixtures/node-22-23-3-qualification/396-pi-sdk-sidecar-node-22-23-3-tree-diff.json"
);
const NODE_ROOT_DIFF: &str = include_str!(
    "fixtures/node-22-23-3-qualification/396-pi-sdk-sidecar-node-22-23-3-root-certificate-diff.json"
);

#[test]
fn sidecar_identity_and_claims_match_the_frozen_corpus() {
    let protocol: Value =
        serde_json::from_str(PROTOCOL).expect("Pi SDK sidecar protocol corpus is valid JSON");

    assert_eq!(protocol["wire"], "swallowtail-pi-sdk-jsonl-v1");
    assert_eq!(protocol["behavior_revision"], "pi.sdk-sidecar-v1");
    assert_eq!(protocol["sdk_package"], "@earendil-works/pi-coding-agent");
    assert_eq!(protocol["sdk_version"], "1.8.0");
    assert_eq!(protocol["initial_sdk_version"], "0.84.2");
    assert_eq!(
        protocol["sidecar_source_tag"],
        "swallowtail-pi-sdk-sidecar@0.8.0"
    );
    assert_eq!(protocol["node_runtime"], "22.23.3");
    assert_eq!(protocol["node_requirement"], ">=22.19.0");
    assert_eq!(
        protocol["node_qualified_points"],
        serde_json::json!(["22.23.2", "22.23.3"])
    );
    assert_eq!(
        protocol["compatibility_claim"],
        "qualified_only_exact_package_points_and_maintained_node_segment"
    );
    assert_eq!(protocol["sidecar_entry_file"], "pi-sdk-sidecar.mjs");

    for (claim, axis, version) in [
        (
            pi_sdk_sidecar_package_claim(),
            PI_SDK_SIDECAR_PACKAGE_AXIS,
            "1.8.0",
        ),
        (
            pi_sdk_sidecar_node_claim(),
            PI_SDK_SIDECAR_NODE_AXIS,
            "22.23.3",
        ),
        (
            pi_sdk_sidecar_wire_claim(),
            PI_SDK_SIDECAR_WIRE_AXIS,
            "swallowtail-pi-sdk-jsonl-v1",
        ),
        (
            pi_sdk_sidecar_sidecar_claim(),
            PI_SDK_SIDECAR_SIDECAR_AXIS,
            swallowtail_adapter_pi::sidecar::PI_SDK_SIDECAR_SOURCE_TAG,
        ),
    ] {
        assert_eq!(claim.axis().as_str(), axis);
        assert!(matches!(
            claim.assess(&InterfaceVersion::new(version).expect("valid version")),
            InterfaceCompatibilityAssessment::Qualified(matched)
                if matched.support_status() == InterfaceSupportStatus::Maintained
                    && matched.behavior_revision().as_str() == "pi.sdk-sidecar-v1"
        ));
    }

    let qualified: Vec<String> = protocol["qualified_sdk_versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|version| version.as_str().unwrap().to_owned())
        .collect();
    let source_versions = SIDECAR
        .split("const QUALIFIED_SDK_VERSIONS = new Set(")
        .nth(1)
        .expect("sidecar has an exact SDK version allowlist")
        .split(");")
        .next()
        .expect("sidecar SDK version allowlist is closed");
    let source_versions: Vec<String> = source_versions
        .trim()
        .strip_prefix('[')
        .expect("sidecar SDK allowlist opens as an array")
        .strip_suffix(']')
        .expect("sidecar SDK allowlist closes as an array")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            serde_json::from_str(line.trim_end_matches(','))
                .expect("SDK allowlist entry is a JSON string")
        })
        .collect();
    assert_eq!(qualified, source_versions);
    assert_eq!(qualified.last().map(String::as_str), Some("1.8.0"));

    // Exact points share the existing behavior revision. Gaps are rejected,
    // not treated as unverified-newer or inferred ranges.
    let package = pi_sdk_sidecar_package_claim();
    for point in &qualified {
        assert!(matches!(
            package.assess(&InterfaceVersion::new(point).expect("valid version")),
            InterfaceCompatibilityAssessment::Qualified(_)
        ));
    }
    for gap in [
        "0.84.5", "0.85.2", "0.86.2", "0.87.2", "0.88.0", "0.99.3", "1.0.5", "1.1.1", "1.5.3",
        "1.8.1",
    ] {
        let gap = InterfaceVersion::new(gap).expect("valid version");
        assert!(!package.permits(&gap));
        assert!(!matches!(
            package.assess(&gap),
            InterfaceCompatibilityAssessment::UnverifiedNewer(_)
        ));
    }
    let sidecar = pi_sdk_sidecar_sidecar_claim();
    assert!(
        sidecar.permits(
            &InterfaceVersion::new(swallowtail_adapter_pi::sidecar::PI_SDK_SIDECAR_SOURCE_TAG)
                .expect("source tag is valid")
        )
    );
    assert!(
        swallowtail_adapter_pi::sidecar::PI_SDK_SIDECAR_SOURCE_TAG
            .starts_with(protocol["sidecar_source_tag_prefix"].as_str().unwrap())
    );
    assert!(SIDECAR.contains("cacheWarming: \"off\""));

    let node_claim = pi_sdk_sidecar_node_claim();
    assert!(node_claim.permits(&InterfaceVersion::new("22.23.2").expect("valid version")));
    assert!(!node_claim.permits(&InterfaceVersion::new("22.23.4").expect("valid version")));
}

#[test]
fn sidecar_keeps_session_paths_inside_the_approved_directory() {
    assert!(SIDECAR.contains("state.sessionManager.listAll(state.sessionDir)"));
    assert!(SIDECAR.contains("realpath(matches[0].path)"));
    assert!(SIDECAR.contains("sessionRef: session.sessionId"));
    assert!(!SIDECAR.contains("sessionRef: session.sessionFile"));
    assert!(!SIDECAR.contains("existsSync(sessionRef)"));
}

#[test]
fn node_hop_freezes_exact_distribution_classes_and_default_tls_failure_boundary() {
    let proof: Value = serde_json::from_str(NODE_TLS_PROOF).expect("Node TLS proof is valid JSON");
    assert_eq!(
        proof["schema"],
        "swallowtail-node22-pi-tls-offline-proof-v1"
    );
    assert_eq!(proof["network_scope"], "loopback-only");
    assert_eq!(proof["provider_requests"], false);
    assert_eq!(
        proof["tls_policy"],
        "default verification and hostname checks retained"
    );
    assert_eq!(proof["roots"]["22.23.2"]["count"], 145);
    assert_eq!(
        proof["roots"]["22.23.2"]["sorted_der_fingerprint_set_sha256"],
        "198226aedca48a2d2d256da63ffb5836367954a983de81a6a3482b0a3e34ec50"
    );
    assert_eq!(proof["roots"]["22.23.3"]["count"], 119);
    assert_eq!(
        proof["roots"]["22.23.3"]["sorted_der_fingerprint_set_sha256"],
        "f9509629db3d7460eb77ac966b63bd2894aebaecdef37a3ee07433131a1ec5ab"
    );
    for version in ["22.23.2", "22.23.3"] {
        assert_eq!(
            proof["offline_fetch"][version]["failure"],
            "DEPTH_ZERO_SELF_SIGNED_CERT"
        );
        assert_eq!(
            proof["offline_fetch"][version]["hostname_failure"],
            "ERR_TLS_CERT_ALTNAME_INVALID"
        );
    }

    let review: Value =
        serde_json::from_str(NODE_HOP_REVIEW).expect("Node hop review is valid JSON");
    assert_eq!(review["distribution"]["changed_file_count"], 393);
    assert_eq!(review["distribution"]["added_file_count"], 0);
    assert_eq!(review["distribution"]["removed_file_count"], 0);
    let categories = review["distribution"]["categories"]
        .as_array()
        .expect("distribution categories are an array");
    assert_eq!(categories.len(), 7);
    let recorded_categories = categories
        .iter()
        .map(|category| {
            (
                category["id"]
                    .as_str()
                    .expect("distribution category id is a string")
                    .to_owned(),
                usize::try_from(
                    category["count"]
                        .as_u64()
                        .expect("distribution category count is an integer"),
                )
                .unwrap(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(
        recorded_categories,
        BTreeMap::from([
            ("node_executable".to_owned(), 1),
            ("distribution_readme_changelog".to_owned(), 2),
            ("native_addon_build_metadata".to_owned(), 1),
            ("native_addon_public_headers".to_owned(), 3),
            ("openssl_native_build_headers".to_owned(), 172),
            ("embedded_corepack".to_owned(), 4),
            ("embedded_npm".to_owned(), 210),
        ])
    );
    let tree_diff: Value =
        serde_json::from_str(NODE_TREE_DIFF).expect("Node tree diff is valid JSON");
    assert_eq!(
        hex::encode(Sha256::digest(NODE_TREE_DIFF.as_bytes())),
        "7d27b45bd8822d0ce0dfd92191a3531b43f65d4e8a0e81601f4544fb3928d776"
    );
    assert_eq!(
        tree_diff["compared"],
        serde_json::json!(["22.23.2", "22.23.3"])
    );
    assert_eq!(tree_diff["added"].as_array().unwrap().len(), 0);
    assert_eq!(tree_diff["removed"].as_array().unwrap().len(), 0);
    assert_eq!(tree_diff["changed"].as_array().unwrap().len(), 393);
    assert_eq!(tree_diff["identical"].as_array().unwrap().len(), 5472);
    let mut classified = BTreeMap::new();
    for path in tree_diff["changed"].as_array().unwrap() {
        let path = path.as_str().expect("distribution path is a string");
        let category = node_distribution_category(path)
            .unwrap_or_else(|| panic!("unclassified Node distribution path: {path}"));
        *classified.entry(category).or_insert(0_usize) += 1;
    }
    assert_eq!(
        classified,
        BTreeMap::from([
            ("node_executable", 1),
            ("distribution_readme_changelog", 2),
            ("native_addon_build_metadata", 1),
            ("native_addon_public_headers", 3),
            ("openssl_native_build_headers", 172),
            ("embedded_corepack", 4),
            ("embedded_npm", 210),
        ])
    );
    let root_diff: Value =
        serde_json::from_str(NODE_ROOT_DIFF).expect("Node root diff is valid JSON");
    assert_eq!(
        hex::encode(Sha256::digest(NODE_ROOT_DIFF.as_bytes())),
        "e7d58cb8378359eb44646abfa925048a843b7a754af8704fc64ea27aa2ca7778"
    );
    assert_eq!(root_diff["baseline_count"], 145);
    assert_eq!(root_diff["target_count"], 119);
    assert_eq!(
        root_diff["removed_or_changed"].as_array().unwrap().len(),
        26
    );
    assert_eq!(root_diff["added_or_changed"].as_array().unwrap().len(), 0);
    assert_eq!(
        review["selected_source_changes"]["undici"]["from"],
        "6.28.0"
    );
    assert_eq!(review["selected_source_changes"]["undici"]["to"], "6.28.1");
    assert_eq!(
        review["selected_source_changes"]["tls"]["root_set_change"],
        "26 prior root identities removed or changed; no target additions"
    );
    assert_eq!(review["pi_source_path"]["tag"], "v0.84.2");
    assert_eq!(
        review["pi_source_path"]["sidecar_asset_sha256"],
        "8ad07d388e6e974d25345c7b35afd26b76ab7b360308133de652d22ce1114b45"
    );
    assert!(
        SDK_QUALIFICATION
            .contains("`10f308151743d528f865e7ec334ab68cb5a8641d6252af2765ed9eaa63685cec`")
    );
    assert_eq!(
        review["pi_source_path"]["commit"],
        "914cf1472e715297caa30db4b9535d534a9eb718"
    );
    assert_eq!(
        review["pi_source_path"]["route_call_path"]["provider_http"],
        "Pi provider HTTP defaults to options.fetch or globalThis.fetch; the sidecar supplies no custom fetch, so Node global Fetch uses its bundled Undici and TLS roots."
    );
    assert_eq!(
        review["pi_source_path"]["route_call_path"]["provider_websocket"],
        "Pi Codex auto transport uses globalThis.WebSocket; Node global WebSocket uses its bundled Undici implementation."
    );
    assert_eq!(
        review["qualification_decision"]["qualified_segment"],
        "22.23.2..=22.23.3"
    );
    assert_eq!(
        review["qualification_decision"]["other_axes_changed"],
        false
    );
}

#[test]
fn sidecar_uses_the_runtime_default_tls_path_without_tls_overrides() {
    assert_eq!(SIDECAR.matches("allowModelNetwork: false").count(), 2);
    assert_eq!(SIDECAR.matches("modelsPath: null").count(), 2);
    for forbidden in [
        "NODE_EXTRA_CA_CERTS",
        "NODE_USE_SYSTEM_CA",
        "NODE_TLS_REJECT_UNAUTHORIZED",
        "NODE_OPTIONS",
        "rejectUnauthorized",
        "setGlobalDispatcher",
        "ca:",
        "dispatcher:",
    ] {
        assert!(
            !SIDECAR.contains(forbidden),
            "sidecar must not override the Node TLS trust path with {forbidden}"
        );
    }
}

fn node_distribution_category(path: &str) -> Option<&'static str> {
    match path {
        "bin/node" => Some("node_executable"),
        "CHANGELOG.md" | "README.md" => Some("distribution_readme_changelog"),
        "include/node/common.gypi" => Some("native_addon_build_metadata"),
        "include/node/js_native_api.h"
        | "include/node/js_native_api_types.h"
        | "include/node/node_version.h" => Some("native_addon_public_headers"),
        _ if path.starts_with("include/node/openssl/") => Some("openssl_native_build_headers"),
        _ if path.starts_with("lib/node_modules/corepack/") => Some("embedded_corepack"),
        _ if path.starts_with("lib/node_modules/npm/") => Some("embedded_npm"),
        _ => None,
    }
}
