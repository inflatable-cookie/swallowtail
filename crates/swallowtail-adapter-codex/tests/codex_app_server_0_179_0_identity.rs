use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use swallowtail_adapter_codex::{
    codex_app_server_claim, codex_app_server_lifecycle_claim, codex_exec_claim,
};
use swallowtail_core::{
    InterfaceCompatibilityAssessment, InterfaceSupportStatus, InterfaceVersion,
};

const IDENTITY: &str = include_str!("fixtures/codex-app-server-0.179.0/identity.json");
const PROTOCOL: &str = include_str!("fixtures/codex-app-server-0.179.0/protocol.json");
const DIST: &str = include_str!("fixtures/codex-app-server-0.179.0/dist-inventory.json");
const SOURCE: &str = include_str!("fixtures/codex-app-server-0.179.0/source-inventory.json");

const PUBLISHED: [&str; 9] = [
    "0.175.0", "0.176.0", "0.176.1", "0.177.0", "0.177.1", "0.177.3", "0.177.4", "0.178.0",
    "0.179.0",
];

#[test]
fn exact_shipped_identity_and_selected_hop_ledgers_are_frozen() {
    for (label, ledger, expected) in [
        (
            "identity",
            IDENTITY,
            "fd369f09c9d097cd6f27c62f89d0aecc62a026557f30d8cec2ed77f999c3512c",
        ),
        (
            "protocol",
            PROTOCOL,
            "f4362cc299199b1f08a514072fc18bfe9041ffbf0a102e75f29d6a2467462223",
        ),
        (
            "npm tree",
            DIST,
            "83838584c2cb4e6cc374b439c2fd6b69b754dd23a580d168440a60e67d8a46fc",
        ),
        (
            "source tree",
            SOURCE,
            "1ed04f25ca7f949a6a1ff96847e1632aa3c0a6bd339ab856dbf3708916045eba",
        ),
    ] {
        assert_eq!(hex::encode(Sha256::digest(ledger)), expected, "{label}");
    }
    let identity: Value = serde_json::from_str(IDENTITY).unwrap();
    let protocol: Value = serde_json::from_str(PROTOCOL).unwrap();
    let packages: Value = serde_json::from_str(DIST).unwrap();
    assert_eq!(identity["published"], json!(PUBLISHED));
    assert_eq!(
        identity["host"]["bytesAndSha256"],
        identity["releases"]["0.179.0"]["packages"]["darwin-arm64"]["cli"]
    );
    for version in PUBLISHED {
        let release = &identity["releases"][version];
        let bwrap = &identity["linuxBwrap"]["versions"][version];
        let files = packages["packages"][version]["linux-x64"]
            .as_object()
            .unwrap();
        let bwrap_path = "vendor/x86_64-unknown-linux-musl/codex-resources/bwrap";
        assert_eq!(bwrap["bwrapSha256"], files[bwrap_path][1], "{version}");
        assert_eq!(bwrap["commit"], release["commit"], "{version}");
        assert_eq!(
            protocol["offlineDarwin"][version]["archiveRestoreDelete"], true,
            "{version}"
        );
        assert_eq!(
            protocol["offlineDarwin"][version]["approvalPolicy"], "never",
            "{version}"
        );
    }
    assert_eq!(
        protocol["astraBundledModels"]["0.177.3"][0]["id"],
        "gpt-6.3-astra"
    );
    assert_eq!(
        protocol["astraBundledModels"]["0.177.3"][0]["efforts"][6],
        "persistent"
    );
}

#[test]
fn app_server_and_lifecycle_qualify_published_hops_on_their_existing_revisions() {
    for (claim, revision) in [
        (
            codex_app_server_claim(),
            "codex.app-server.v2.protected-aws-workspace-roots",
        ),
        (
            codex_app_server_lifecycle_claim(),
            "codex.app-server.lifecycle.v1.best-effort-descendant-restore",
        ),
    ] {
        for version in PUBLISHED {
            let matched = claim
                .classify(&InterfaceVersion::new(version).unwrap())
                .unwrap();
            assert_eq!(matched.support_status(), InterfaceSupportStatus::Maintained);
            assert_eq!(matched.behavior_revision().as_str(), revision);
        }
        assert_eq!(
            claim.assess(&InterfaceVersion::new("0.177.2").unwrap()),
            InterfaceCompatibilityAssessment::Incompatible
        );
        let InterfaceCompatibilityAssessment::UnverifiedNewer(newer) =
            claim.assess(&InterfaceVersion::new("0.179.1").unwrap())
        else {
            panic!("app-server successor must remain unverified");
        };
        assert_eq!(newer.latest_qualified().as_str(), "0.179.0");
        assert_eq!(newer.behavior_revision().as_str(), revision);
    }
    let InterfaceCompatibilityAssessment::UnverifiedNewer(exec) =
        codex_exec_claim().assess(&InterfaceVersion::new("0.179.0").unwrap())
    else {
        panic!("exec needs independent qualification");
    };
    assert_eq!(exec.latest_qualified().as_str(), "0.174.0");
}
