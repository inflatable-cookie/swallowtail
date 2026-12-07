use serde_json::Value;
use sha2::{Digest, Sha256};
use swallowtail_adapter_codex::{
    CODEX_LATEST_QUALIFIED_VERSION, codex_app_server_claim, codex_app_server_lifecycle_claim,
    codex_exec_claim,
};
use swallowtail_core::{
    InterfaceCompatibilityAssessment, InterfaceSupportStatus, InterfaceVersion,
};

const IDENTITY: &str = include_str!("fixtures/codex-exec-0.174.0/identity.json");
const PROTOCOL: &str = include_str!("fixtures/codex-exec-0.174.0/protocol.json");
const DIST: &str = include_str!("fixtures/codex-exec-0.174.0/dist-inventory.json");
const SOURCE: &str = include_str!("fixtures/codex-exec-0.174.0/source-inventory.json");

const EXPECTED_VERSIONS: [&str; 4] = ["0.171.0", "0.172.0", "0.173.0", "0.174.0"];

fn json(value: &str) -> Value {
    serde_json::from_str(value).expect("frozen corpus JSON is valid")
}

fn version(value: &str) -> InterfaceVersion {
    InterfaceVersion::new(value).expect("fixture version is valid")
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn assert_sha256(value: &Value) {
    let value = value.as_str().expect("digest is text");
    assert_eq!(value.len(), 64, "{value}");
    assert!(value.bytes().all(|byte| byte.is_ascii_hexdigit()));
}

#[test]
fn channels_host_and_three_published_hops_are_frozen() {
    assert_eq!(
        sha256_hex(IDENTITY.as_bytes()),
        "b8a17817d9e0cc55a86bcc299b33890fe6e1bece88d147471882342d99ca5aa4"
    );

    let identity = json(IDENTITY);
    assert_eq!(identity["axis"], "codex.cli");
    assert_eq!(identity["package"], "@openai/codex");
    assert_eq!(identity["routes"], serde_json::json!(["codex.exec"]));
    assert_eq!(
        identity["siblingRoutesQualifiedInSameFamilyRun"],
        serde_json::json!(["codex.app-server"])
    );
    assert_eq!(identity["previousCeiling"], "0.171.0");
    assert_eq!(identity["officialLatest"], "0.174.0");
    assert_eq!(identity["channelsAgree"], true);
    assert_eq!(identity["prereleaseIgnored"], "0.176.0-alpha.35");
    assert_eq!(identity["downloadedArtifactsExecuted"], false);
    assert_eq!(identity["platformBinariesDownloaded"], true);
    assert_eq!(identity["syntheticUnverifiedNewer"], "0.174.1");

    let host = &identity["hostObservation"];
    assert_eq!(host["version"], "0.174.0");
    assert_eq!(host["cliOutput"], "codex-cli 0.174.0");
    assert_eq!(host["matchesOfficialDarwinArm64Cli"], true);
    assert_eq!(
        host["sha256"],
        "5a636cfee64f3f39399a37ba9808fdeb737c6d90c5534dfa90deab7b8b9126c7"
    );

    let hops = identity["hops"].as_array().expect("hops");
    assert_eq!(hops.len(), EXPECTED_VERSIONS.len());
    for (hop, expected) in hops.iter().zip(EXPECTED_VERSIONS) {
        assert_eq!(hop["version"], expected);
        assert_eq!(hop["githubTag"], format!("rust-v{expected}"));
        assert_sha256(&hop["wrapper"]["sha256"]);
        assert_sha256(&hop["wrapper"]["binCodexJsSha256"]);
        assert_sha256(&hop["darwinArm64"]["sha256"]);
        assert_sha256(&hop["darwinArm64"]["cliSha256"]);
        assert_sha256(&hop["linuxX64"]["sha256"]);
        assert_sha256(&hop["linuxX64"]["cliSha256"]);
        assert_sha256(&hop["linuxX64"]["bwrapSha256"]);
    }
    assert_eq!(
        hops.last().expect("0.174.0 hop")["darwinArm64"]["cliSha256"],
        host["sha256"]
    );
}

#[test]
fn bwrap_trusted_sigstore_provenance_covers_every_new_hop() {
    let identity = json(IDENTITY);
    let anchor = &identity["sigstoreTrustAnchor"];
    assert_eq!(
        anchor["trustedRootSha256"],
        "b751601b8a079b8cbacff365715fa4f4dd769f90aed105cf517debc3903fcd91"
    );
    assert_eq!(anchor["rekorBaseUrl"], "https://rekor.sigstore.dev");

    let bwrap = identity["bwrapProvenance"]
        .as_object()
        .expect("bwrapProvenance");
    for (version, expected_bwrap) in [
        (
            "0.172.0",
            "512b7d47b27de10e13e86525a03d43c1a85422021b013bb15dc6384ae51f6425",
        ),
        (
            "0.173.0",
            "da9054d94cd60449bc998be430706ccd9d3fb8a1fcde0df86cbf134150e2848a",
        ),
        (
            "0.174.0",
            "512b7d47b27de10e13e86525a03d43c1a85422021b013bb15dc6384ae51f6425",
        ),
    ] {
        let entry = bwrap.get(version).expect("bwrap entry for version");
        assert_eq!(entry["sha256"], expected_bwrap, "{version}");
        assert_sha256(&entry["sigstoreBundleSha256"]);
        assert_sha256(&entry["leafCertDerSha256"]);
        assert_eq!(
            entry["rekorLogId"], "c0d23d6ad406973f9559f3ba2d1ca01f84147d8ffc5b8445c224f98b9591801d",
            "{version}"
        );
        assert!(entry["rekorLogIndex"].as_u64().is_some(), "{version}");
        assert!(entry["rekorIntegratedTime"].as_u64().is_some(), "{version}");
        assert_eq!(entry["rekorHashMatches"], true, "{version}");
        assert_eq!(
            entry["rekorSetVerifiedAgainstTrustedRoot"], true,
            "{version}"
        );
        assert_eq!(
            entry["fulcioChainVerifiedAtIntegratedTime"], true,
            "{version}"
        );
        assert_eq!(
            entry["blobSignatureVerifiedAgainstLeafCert"], true,
            "{version}"
        );
        assert_eq!(entry["embeddedInLinuxCodexBinary"], true, "{version}");
        assert_eq!(
            entry["oidcIssuer"], "https://token.actions.githubusercontent.com",
            "{version}"
        );
        assert_eq!(
            entry["fulcioWorkflowRef"],
            format!(
                "https://github.com/openai/codex/.github/workflows/rust-release.yml@refs/tags/rust-v{version}"
            )
        );
        assert_eq!(
            entry["sourceRepositoryDigest"],
            identity["hops"]
                .as_array()
                .expect("hops")
                .iter()
                .find(|hop| hop["version"] == version)
                .expect("hop")["commit"],
            "{version}"
        );
    }
    assert_eq!(
        bwrap["0.172.0"]["sha256"], bwrap["0.174.0"]["sha256"],
        "0.172.0 and 0.174.0 ship the same bwrap bytes"
    );
}

#[test]
fn exec_and_sibling_claims_qualify_through_0_174_0() {
    assert_eq!(CODEX_LATEST_QUALIFIED_VERSION, "0.174.0");

    let exec_claim = codex_exec_claim();
    for v in EXPECTED_VERSIONS {
        let InterfaceCompatibilityAssessment::Qualified(matched) = exec_claim.assess(&version(v))
        else {
            panic!("codex.exec {v} must be qualified");
        };
        assert_eq!(matched.behavior_revision().as_str(), "codex.exec.jsonl-v1");
        assert_eq!(matched.support_status(), InterfaceSupportStatus::Maintained);
    }
    // 0.171.1 is now inside the maintained window.
    let InterfaceCompatibilityAssessment::Qualified(interior) =
        exec_claim.assess(&version("0.171.1"))
    else {
        panic!("0.171.1 must be qualified once the ceiling reaches 0.174.0");
    };
    assert_eq!(interior.behavior_revision().as_str(), "codex.exec.jsonl-v1");

    let InterfaceCompatibilityAssessment::UnverifiedNewer(newer) =
        exec_claim.assess(&version("0.174.1"))
    else {
        panic!("0.174.1 must remain unverified newer for codex.exec");
    };
    assert_eq!(newer.latest_qualified().as_str(), "0.174.0");

    for gap in [
        "0.82.0", "0.83.0", "0.108.0", "0.109.0", "0.149.2", "0.150.2", "0.151.1", "0.152.2",
        "0.154.1", "0.155.2",
    ] {
        assert_eq!(
            exec_claim.assess(&version(gap)),
            InterfaceCompatibilityAssessment::Incompatible,
            "retained gap {gap} stays incompatible"
        );
    }

    let InterfaceCompatibilityAssessment::UnverifiedNewer(app_newer) =
        codex_app_server_claim().assess(&version("0.174.1"))
    else {
        panic!("codex.app-server 0.174.1 must remain unverified newer");
    };
    assert_eq!(app_newer.latest_qualified().as_str(), "0.174.0");

    let InterfaceCompatibilityAssessment::UnverifiedNewer(lifecycle_newer) =
        codex_app_server_lifecycle_claim().assess(&version("0.174.1"))
    else {
        panic!("codex.app-server lifecycle 0.174.1 must remain unverified newer");
    };
    assert_eq!(lifecycle_newer.latest_qualified().as_str(), "0.174.0");
}

#[test]
fn protocol_managed_config_and_per_hop_inventories_are_mutation_sensitive() {
    assert_eq!(
        sha256_hex(PROTOCOL.as_bytes()),
        "7ea88d50228b0259c881c0964ea9de3bd4c006f4290d6a798a2cd6c0590c08e0"
    );
    assert_eq!(
        sha256_hex(DIST.as_bytes()),
        "910403804b85260eaa72506572fd338e067aed0c8ff3d58971ab76c82c89b349"
    );
    assert_eq!(
        sha256_hex(SOURCE.as_bytes()),
        "0d8e70839152564351d07c8bdd544f7d30bdf767b485cc187d90c06c17f2ecf0"
    );

    let protocol = json(PROTOCOL);
    assert_eq!(protocol["route"], "codex.exec");
    assert_eq!(protocol["selectedMappedSubsetUnchanged"], true);
    assert_eq!(protocol["noPrompt"], true);
    assert_eq!(protocol["noLiveSession"], true);
    assert_eq!(protocol["noHostMutation"], true);
    assert_eq!(protocol["downloadedBinariesExecuted"], false);

    let managed = &protocol["managedConfigServerClassification"];
    assert_eq!(managed["introducedInCloudConfig"], "0.165.0");
    assert_eq!(managed["wiredIntoExec"], "0.166.0");
    assert_eq!(
        managed["subsequentChanges"],
        serde_json::json!(["0.168.0", "0.171.0", "0.172.0", "0.173.0", "0.174.0"])
    );
    assert_eq!(managed["nonInteractiveAuth"], true);
    assert_eq!(managed["requiresOperatorRuling"], false);
    assert_eq!(
        managed["embeddedBootstrapRetainsConfigServer"],
        "0.166.0..=0.174.0"
    );
    assert_eq!(
        managed["applicationNetworkConsumesManagedLoader"],
        "0.166.0..=0.174.0"
    );

    let bwrap_gate = &protocol["bwrapGateResolution"];
    assert_eq!(bwrap_gate["research463GateClosed"], true);
    assert_eq!(bwrap_gate["allFourPointsTrustedSigstoreVerified"], true);
    assert_eq!(bwrap_gate["fulcioChainVerifiedAtIntegratedTime"], true);
    assert_eq!(bwrap_gate["rekorSetVerifiedAgainstTrustedKey"], true);
    assert_eq!(bwrap_gate["allFourHopsEmbeddedInLinuxCodex"], true);
    assert_eq!(bwrap_gate["bwrapSourceAndVendorCByteIdentical"], true);

    let identical = protocol["byteIdenticalAcrossAllFourPoints"]
        .as_object()
        .expect("byteIdenticalAcrossAllFourPoints");
    assert_eq!(identical.len(), 10);
    assert_eq!(
        identical["codex-rs/exec/src/exec_events.rs"],
        "dafa872d7e86a099e56e28a329dcb9c03db90ed768c3b88cca8c91d46dc1d0e5"
    );
    assert_eq!(
        identical["codex-rs/linux-sandbox/src/bundled_bwrap.rs"],
        "f2825debef7272c72ae039d94d8bec7ca9e84e3ab534c3d59a9c26ae02a2ed80"
    );

    let source = json(SOURCE);
    let feeding = source["selectedFeedingFiles"]
        .as_array()
        .expect("selectedFeedingFiles");
    assert_eq!(feeding.len(), 23);
    let hashes = source["selectedFeedingFileSha256"]
        .as_object()
        .expect("selectedFeedingFileSha256");
    let per_hop = source["perHopSelectedFeedingChanges"]
        .as_object()
        .expect("perHopSelectedFeedingChanges");
    assert_eq!(per_hop.len(), 3);
    for pair in EXPECTED_VERSIONS.windows(2) {
        let hop_key = format!("{}->{}", pair[0], pair[1]);
        let mut expected_changed: Vec<&str> = feeding
            .iter()
            .filter_map(Value::as_str)
            .filter(|path| hashes[pair[0]][path] != hashes[pair[1]][path])
            .collect();
        expected_changed.sort_unstable();
        let recorded: Vec<&str> = per_hop[&hop_key]
            .as_array()
            .expect("hop array")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(recorded, expected_changed, "hop mismatch for {hop_key}");
    }

    let dist = json(DIST);
    let artifact_hops = dist["artifactHops"].as_object().expect("artifactHops");
    assert_eq!(artifact_hops.len(), 3);
    for (hop, expected_wrapper, expected_bwrap_changed) in [
        ("0.171.0->0.172.0", vec!["package.json"], true),
        ("0.172.0->0.173.0", vec!["package.json"], true),
        (
            "0.173.0->0.174.0",
            vec!["bin/codex.js", "package.json"],
            true,
        ),
    ] {
        let entry = &artifact_hops[hop];
        assert_eq!(
            entry["wrapper"]["changed"],
            serde_json::json!(expected_wrapper),
            "wrapper changed mismatch for {hop}"
        );
        let lx_changed = entry["linuxX64"]["changed"]
            .as_array()
            .expect("linuxX64 changed");
        assert_eq!(
            lx_changed
                .iter()
                .any(|path| path == "vendor/x86_64-unknown-linux-musl/codex-resources/bwrap"),
            expected_bwrap_changed,
            "bwrap changed mismatch for {hop}"
        );
    }
}
