use std::fmt::Write;

use serde_json::Value;
use sha2::{Digest, Sha256};
use swallowtail_adapter_pi::{
    PI_PACKAGE_BASELINE_VERSION, PI_PACKAGE_LATEST_QUALIFIED_VERSION, pi_rpc_claim,
};
use swallowtail_core::{
    InterfaceCompatibilityAssessment, InterfaceSupportStatus, InterfaceVersion,
};

const IDENTITY: &str = include_str!("fixtures/pi-rpc-1.8.0/identity.json");
const INVENTORY: &str = include_str!("fixtures/pi-rpc-1.8.0/dist-inventory.tsv");
const SOURCES: &str = include_str!("fixtures/pi-rpc-1.8.0/source-correlation.tsv");
const VERSIONS: [&str; 4] = ["1.6.0", "1.6.1", "1.7.0", "1.8.0"];

#[test]
fn hop_identity_inventory_source_correlation_and_claim_match_frozen_1_8_0_evidence() {
    assert_eq!(
        sha256(IDENTITY),
        "f6954b493de6872c1d95919c09eddcc23f90009a529b9bc3586fb0d8bd52641b"
    );
    assert_eq!(
        sha256(INVENTORY),
        "11d7324b944218407785c6faa64b422f135fdd18b84fa6d2ed15fba694f70c5b"
    );
    assert_eq!(
        sha256(SOURCES),
        "b8e9518553abd6dd35eb2abb21bdd44009ddc233cf3c368267d4240cee96a48e"
    );

    let identity: Value = serde_json::from_str(IDENTITY).expect("frozen Pi 1.8.0 identity is JSON");
    assert_eq!(identity["npm_latest"], "1.8.0");
    assert_eq!(identity["github_latest_stable"], "v1.8.0");

    let mut rows = INVENTORY.lines();
    let header = rows.next().expect("inventory has a header");
    assert!(header.split('\t').skip(2).eq(VERSIONS));

    let mut trees: [String; VERSIONS.len()] = std::array::from_fn(|_| String::new());
    let mut counts = [0; VERSIONS.len()];
    for row in rows {
        let mut columns = row.split('\t');
        let path = columns.next().expect("inventory row has a path");
        let _class = columns.next().expect("inventory row has a class");
        assert_eq!(columns.clone().count(), VERSIONS.len());
        for (i, digest) in columns.enumerate() {
            if digest != "-" {
                writeln!(trees[i], "{path}\t{digest}").expect("write to string");
                counts[i] += 1;
            }
        }
    }

    let expected_loop_hash = "2d4a6334d2f2bb73c1c106ccaf5b5e83c5a47abe274260dadc6a33286199d452";
    for (i, version) in VERSIONS.iter().enumerate() {
        let artifact = &identity["artifacts"][version];
        assert_eq!(artifact["npm_file_count"], counts[i], "{version}");
        assert_eq!(artifact["npm_tree_sha256"], sha256(&trees[i]), "{version}");
        assert_eq!(artifact["provenance_commit"], artifact["github_commit"]);
        assert_eq!(
            artifact["bundled_parallel_tool_loop_sha256"], expected_loop_hash,
            "{version} parallel tool loop matches 1.6.0"
        );
    }

    // Verify source correlation header and agent-loop invariance across 1.6.0..1.8.0.
    let mut src_rows = SOURCES.lines();
    let src_header = src_rows.next().expect("source correlation has a header");
    assert!(src_header.split('\t').skip(3).eq(VERSIONS));
    let agent_loop_row = src_rows
        .find(|row| row.starts_with("agent\tdist/agent-loop.js.map\t"))
        .expect("agent-loop correlation row exists");
    let loop_digests: Vec<&str> = agent_loop_row.split('\t').skip(3).collect();
    assert_eq!(loop_digests.len(), VERSIONS.len());
    assert!(
        loop_digests.iter().all(|d| *d == loop_digests[0]),
        "agent-loop.ts is byte-identical across 1.6.0..1.8.0"
    );

    assert_eq!(PI_PACKAGE_BASELINE_VERSION, "0.80.10");
    assert_eq!(PI_PACKAGE_LATEST_QUALIFIED_VERSION, "1.8.0");
    let claim = pi_rpc_claim();
    assert_eq!(claim.id().as_str(), "pi.rpc.package-window-2");

    for version in [
        "1.1.0", "1.2.0", "1.3.0", "1.4.0", "1.5.0", "1.5.1", "1.5.2",
    ] {
        assert!(
            matches!(
                claim.assess(&version_value(version)),
                InterfaceCompatibilityAssessment::Qualified(matched)
                    if matched.behavior_revision().as_str()
                        == "pi.rpc.strict-lf-v1.1.0-aborted-settled"
                        && matched.support_status() == InterfaceSupportStatus::Deprecated
            ),
            "{version} stays on deprecated 1.1.0 aborted-settled revision"
        );
    }
    for version in ["1.6.0", "1.6.1", "1.7.0", "1.8.0"] {
        assert!(
            matches!(
                claim.assess(&version_value(version)),
                InterfaceCompatibilityAssessment::Qualified(matched)
                    if matched.behavior_revision().as_str()
                        == "pi.rpc.strict-lf-v1.6.0-aborted-tool-pairs"
                        && matched.support_status() == InterfaceSupportStatus::Maintained
            ),
            "{version} is maintained on 1.6.0 aborted-tool-pairs revision"
        );
    }
    for gap in [
        "1.1.1", "1.2.1", "1.3.1", "1.4.1", "1.5.3", "1.6.2", "1.7.1", "1.0.5", "0.99.3",
    ] {
        assert!(
            matches!(
                claim.assess(&version_value(gap)),
                InterfaceCompatibilityAssessment::Incompatible
            ),
            "{gap} stays incompatible"
        );
    }
    let InterfaceCompatibilityAssessment::UnverifiedNewer(newer) =
        claim.assess(&version_value("1.8.1"))
    else {
        panic!("stable after 1.8.0 remains unverified");
    };
    assert_eq!(
        newer.behavior_revision().as_str(),
        "pi.rpc.strict-lf-v1.6.0-aborted-tool-pairs"
    );
    assert!(!claim.permits(&version_value("1.8.1-rc.1")));
}

fn sha256(bytes: &str) -> String {
    hex::encode(Sha256::digest(bytes.as_bytes()))
}

fn version_value(value: &str) -> InterfaceVersion {
    InterfaceVersion::new(value).expect("version fixture is valid")
}
