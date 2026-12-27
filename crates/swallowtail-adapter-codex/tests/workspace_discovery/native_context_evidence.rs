//! Opt-in discovery evidence through the public signed-in session handle.

use super::{
    Fixture, NEVER, THREAD, assert_redacted, close, peer, prepare, profile_input, settle,
    thread_reply, turn_request, version_probe,
};
use crate::{
    CodexNativeDiscoveryEvidence, CodexNativeDiscoveryRequest,
    CodexPreparedSignedInTrustedProjectSession, CodexSignedInTrustedProjectSessionHandle,
};
use futures_executor::block_on;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use swallowtail_core::EntitlementMetering;
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    Deadline, HostServices, InteractiveSessionHandle, MonotonicInstant, RequestId, RuntimeFailure,
    TerminalStatus,
};
use swallowtail_testkit::{FakeTaskService, ScriptedProcess, ScriptedProcessService};

const SKILL: &str = "fixture-authoring";
const REFERENCE: &str = "references/guide.md";
const LINKED: &str = "tools/authoring";
const OUTSIDE: &str = "/fixture-outside/AGENTS.md";
const PRIVATE_SKILL: &str = "fixture-private-skill";
const PRIVATE_SETTING: &str = "fixture-private-setting";
const DISCOVERY: [&str; 5] = [
    "config/read",
    "getAuthStatus",
    "account/read",
    "config/read",
    "skills/list",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    ReadWrite,
    ReadOnly,
}

type ListChange = fn(&mut Value, &Path);
type Drift = fn(&Case);

/// Replies the scripted peer reads on every call, so a test can drift them.
struct Wire {
    config: Value,
    account: Value,
    list: Value,
    sources: Value,
    invalidate_on_list: bool,
}

struct Case {
    fixture: Fixture,
    wire: Arc<Mutex<Wire>>,
    services: HostServices,
    peers: Vec<ScriptedProcess>,
    mode: Mode,
}

impl Case {
    fn new(mode: Mode) -> Self {
        let fixture = Fixture::at_cwd(".");
        // Link to an ordinary directory in the checkout, chosen by the repository.
        fs::create_dir_all(fixture.root.join("tools")).unwrap();
        fs::rename(&fixture.target, fixture.root.join(LINKED)).unwrap();
        fs::remove_file(&fixture.entry).unwrap();
        symlink(Path::new("../..").join(LINKED), &fixture.entry).unwrap();

        let mut config = super::first_party_config();
        config["config"] = serde_json::from_str(include_str!("config-0.179.0.json")).unwrap();
        config["config"]["model_provider"] = json!("openai");
        config["config"]["developer_instructions"] = json!(PRIVATE_SETTING);
        config["config"]["projects"] =
            json!({(fixture.root.to_str().unwrap()): {"trust_level": "trusted"}});
        if mode == Mode::ReadOnly {
            config["config"]["sandbox_mode"] = json!("read-only");
        }
        let wire = Arc::new(Mutex::new(Wire {
            config,
            account: peer::chatgpt_account(),
            list: json!({"data": [{"cwd": fixture.root, "errors": [], "skills": [
                row(SKILL, &fixture.root.join(LINKED).join("SKILL.md"), "repo"),
                row(PRIVATE_SKILL, Path::new("/fixture-unrelated-home/SKILL.md"), "user"),
            ]}]}),
            sources: json!([fixture.root.join("AGENTS.md")]),
            invalidate_on_list: false,
        }));
        let peers = [false, true]
            .map(|resume| scripted(&fixture.root, mode, resume, Arc::clone(&wire)))
            .to_vec();
        let services = fixture
            .services
            .clone()
            .with_process(Arc::new(ScriptedProcessService::with_processes([
                version_probe(),
                peers[0].clone(),
                peers[1].clone(),
            ])))
            .with_task(Arc::new(FakeTaskService::threaded()));
        Self {
            fixture,
            wire,
            services,
            peers,
            mode,
        }
    }

    async fn prepared(&self) -> CodexPreparedSignedInTrustedProjectSession {
        let integration = prepare(&self.services, true).await;
        let input = profile_input(&self.fixture, false);
        match self.mode {
            Mode::ReadWrite => integration.prepare_signed_in_trusted_project_session(input, NEVER),
            Mode::ReadOnly => {
                integration.prepare_signed_in_read_only_trusted_project_session(input)
            }
        }
        .unwrap()
    }

    async fn open(&self) -> CodexSignedInTrustedProjectSessionHandle {
        self.prepared()
            .await
            .open_session(self.services.clone())
            .await
            .unwrap()
    }

    async fn discover(
        &self,
        session: &mut CodexSignedInTrustedProjectSessionHandle,
    ) -> Result<CodexNativeDiscoveryEvidence, RuntimeFailure> {
        session
            .discover_native_context(request(), self.services.clone())
            .await
    }

    async fn revalidate(
        &self,
        session: &mut CodexSignedInTrustedProjectSessionHandle,
        evidence: &CodexNativeDiscoveryEvidence,
    ) -> Result<(), RuntimeFailure> {
        session
            .revalidate_native_context(evidence, deadline(), self.services.clone())
            .await
    }

    fn wire<T>(&self, change: impl FnOnce(&mut Wire) -> T) -> T {
        change(&mut self.wire.lock().unwrap())
    }

    fn refused<T>(&self, result: Result<T, RuntimeFailure>, reason: &str) {
        let Err(error) = result else {
            panic!("expected discovery refusal: {reason}")
        };
        assert_eq!(
            error.diagnostic().code(),
            format!("swallowtail.codex.workspace_discovery.{reason}")
        );
        self.redacted(&format!("{error:?}"));
    }

    fn redacted(&self, text: &str) {
        assert_redacted(text, &self.fixture.root);
        for private in ["fixture-unrelated-home", PRIVATE_SKILL, PRIVATE_SETTING] {
            assert!(!text.contains(private), "private detail leaked: {text}");
        }
        assert!(!text.contains("Synthetic"), "content leaked: {text}");
    }

    async fn finish(&self, session: CodexSignedInTrustedProjectSessionHandle) {
        self.peers[0].close_output();
        close(Box::new(session), &self.services).await;
    }

    /// Drives one refusal per changed reply or file on a fresh session.
    fn refuses(mode: Mode, reason: &str, change: impl FnOnce(&Self)) {
        let case = Self::new(mode);
        block_on(async {
            change(&case);
            let mut session = case.open().await;
            case.refused(case.discover(&mut session).await, reason);
            case.finish(session).await;
        });
        case.fixture.release();
    }
}

fn row(name: &str, path: &Path, scope: &str) -> Value {
    json!({
        "name": name, "description": "Synthetic descriptor.", "shortDescription": null,
        "scope": scope, "enabled": true, "path": path,
        "dependencies": null, "interface": null, "pluginId": null
    })
}

fn deadline() -> Deadline {
    Deadline::at(MonotonicInstant::from_ticks(100))
}

fn request() -> CodexNativeDiscoveryRequest {
    CodexNativeDiscoveryRequest::new(deadline()).with_skill(SKILL, [REFERENCE])
}

fn paths(values: &[&str]) -> Vec<PathBuf> {
    values.iter().map(PathBuf::from).collect()
}

#[test]
fn both_modes_opt_in_to_bounded_evidence_and_need_fresh_discovery_after_resume() {
    for mode in [Mode::ReadWrite, Mode::ReadOnly] {
        let case = Case::new(mode);
        case.wire(|wire| wire.sources = json!([OUTSIDE, case.fixture.root.join("AGENTS.md")]));
        block_on(async {
            let prepared = case.prepared().await;
            let mut session = prepared.open_session(case.services.clone()).await.unwrap();
            let before = peer::methods(&case.peers[0]);
            assert!(!before.contains(&"skills/list".to_owned()));

            let evidence = case.discover(&mut session).await.unwrap();
            assert_eq!(peer::methods(&case.peers[0])[before.len()..], DISCOVERY);
            assert_eq!(evidence.instruction_sources(), paths(&["AGENTS.md"]));
            assert!(evidence.outside_instruction_source_observed());
            assert_eq!(evidence.unselected_skill_count(), 1);
            let [skill] = evidence.skills() else {
                panic!("expected the selected skill")
            };
            assert_eq!(skill.name(), SKILL);
            assert_eq!(skill.descriptor(), Path::new("tools/authoring/SKILL.md"));
            assert_eq!(
                skill.references(),
                paths(&["tools/authoring/references/guide.md"])
            );
            assert!(!evidence.model_invocation_verified());
            case.redacted(&format!("{evidence:?}"));

            // Account observations stay a separate claim with their own unknowns.
            assert!(!session.auth_evidence().account_continuity_verified());
            assert_eq!(
                session.auth_evidence().effective_metering(),
                EntitlementMetering::Unknown
            );
            case.revalidate(&mut session, &evidence).await.unwrap();

            let turn = session
                .start_turn(turn_request("read"), case.services.clone())
                .await
                .unwrap();
            assert_eq!(settle(turn).await.0.status(), &TerminalStatus::Completed);
            case.revalidate(&mut session, &evidence).await.unwrap();

            let binding = session.resume_binding().unwrap().clone();
            let account = session.auth_evidence().fingerprint().clone();
            case.peers[0].close_output();
            close(Box::new(session), &case.services).await;

            let mut resumed = prepared
                .resume_session(
                    RequestId::new("discovery-resume").unwrap(),
                    binding,
                    account,
                    case.services.clone(),
                )
                .unwrap()
                .await
                .unwrap();
            let sent = peer::methods(&case.peers[1]).len();
            case.refused(case.revalidate(&mut resumed, &evidence).await, "stale");
            assert_eq!(peer::methods(&case.peers[1]).len(), sent);
            let fresh = case.discover(&mut resumed).await.unwrap();
            assert_eq!(fresh.instruction_sources(), evidence.instruction_sources());
            case.peers[1].close_output();
            close(Box::new(resumed), &case.services).await;
        });
        case.fixture.release();
    }
}

#[test]
fn outside_instruction_flag_reports_a_parent_agents_file_without_provenance() {
    for mode in [Mode::ReadWrite, Mode::ReadOnly] {
        let case = Case::new(mode);
        let outside = case.fixture.root.parent().unwrap().join("AGENTS.md");
        let sentinel = "Synthetic parent guidance.";
        fs::write(&outside, sentinel).unwrap();
        case.wire(|wire| {
            wire.sources = json!([outside.clone(), case.fixture.root.join("AGENTS.md")]);
        });
        block_on(async {
            let mut session = case.open().await;
            let evidence = case.discover(&mut session).await.unwrap();
            assert_eq!(evidence.instruction_sources(), paths(&["AGENTS.md"]));
            assert!(evidence.outside_instruction_source_observed());
            let rendered = format!("{evidence:?}");
            assert!(!rendered.contains(outside.to_str().unwrap()));
            assert!(!rendered.contains(sentinel));
            case.redacted(&rendered);
            case.finish(session).await;
        });
        case.fixture.release();
    }
}

#[test]
fn instruction_sources_must_match_the_checkout_root_chain() {
    // A root override shadows its sibling. A nested override belongs to
    // another cwd and stays absent from a thread attached at the root.
    let case = Case::new(Mode::ReadOnly);
    let root = &case.fixture.root;
    fs::write(root.join("AGENTS.override.md"), "Synthetic override.").unwrap();
    fs::create_dir_all(root.join("nested")).unwrap();
    fs::write(root.join("nested/AGENTS.override.md"), "Synthetic nested.").unwrap();
    case.wire(|wire| wire.sources = json!([root.join("AGENTS.override.md")]));
    block_on(async {
        let mut session = case.open().await;
        let evidence = case.discover(&mut session).await.unwrap();
        assert_eq!(
            evidence.instruction_sources(),
            paths(&["AGENTS.override.md"])
        );
        assert!(!evidence.outside_instruction_source_observed());
        case.finish(session).await;
    });
    case.fixture.release();

    for sources in [
        // Codex omits project instructions for an untrusted checkout.
        |_: &Path| json!([]),
        |_: &Path| Value::Null,
        |_: &Path| json!(["/fixture-unrelated-home/other/AGENTS.md"]),
        |root: &Path| {
            json!([
                root.join("AGENTS.md"),
                root.join("nested/AGENTS.override.md")
            ])
        },
        |root: &Path| json!([root.join("AGENTS.md"), root.join("AGENTS.md")]),
        |root: &Path| json!([root.join("AGENTS.md"), OUTSIDE]),
        |root: &Path| json!([OUTSIDE, OUTSIDE, root.join("AGENTS.md")]),
        |root: &Path| json!(["/fixture-unrelated-home/notes.md", root.join("AGENTS.md")]),
        |root: &Path| json!(["../AGENTS.md", root.join("AGENTS.md")]),
        |root: &Path| json!([root.join("../AGENTS.md"), root.join("AGENTS.md")]),
    ] {
        Case::refuses(Mode::ReadWrite, "instructions", |case| {
            let reported = sources(&case.fixture.root);
            case.wire(|wire| wire.sources = reported);
        });
    }
}

#[test]
fn trust_and_project_instruction_settings_are_required() {
    for projects in [
        json!({}),
        Value::Null,
        json!({"/fixture-unrelated-home/other": {"trust_level": "trusted"}}),
    ] {
        Case::refuses(Mode::ReadWrite, "trust", |case| {
            case.wire(|wire| wire.config["config"]["projects"] = projects);
        });
    }
    for (key, value) in [
        ("project_root_markers", json!([])),
        ("project_root_markers", json!([".git", ".hg"])),
        ("project_doc_fallback_filenames", json!(["NOTES.md"])),
        ("project_doc_max_bytes", json!(4)),
        ("project_doc_max_bytes", Value::Null),
    ] {
        Case::refuses(Mode::ReadWrite, "config", |case| {
            case.wire(|wire| wire.config["config"][key] = value);
        });
    }
    // The .git marker bounds native instruction loading at the leased root.
    Case::refuses(Mode::ReadOnly, "path", |case| {
        fs::remove_dir_all(case.fixture.root.join(".git")).unwrap();
    });
}

#[test]
fn selected_skills_refuse_ambiguous_foreign_disabled_and_missing_rows() {
    let cases: [(&str, ListChange); 12] = [
        ("skill_ambiguous", |skills, _| {
            skills[1]["name"] = json!(SKILL);
        }),
        ("skill_disabled", |skills, _| {
            skills[0]["enabled"] = json!(false);
        }),
        ("skill_foreign", |skills, _| {
            skills[0]["scope"] = json!("user");
        }),
        ("skill_foreign", |skills, _| {
            skills[0]["path"] = json!("/fixture-unrelated-home/SKILL.md");
        }),
        // Codex reports canonical descriptors, never the link location.
        ("skill_foreign", |skills, root| {
            skills[0]["path"] = json!(root.join(".agents/skills").join(SKILL).join("SKILL.md"));
        }),
        ("skill_missing", |skills, _| {
            skills.as_array_mut().unwrap().remove(0);
        }),
        ("skill_metadata", |skills, _| {
            skills[0]["dependencies"] = json!({"tools": [{"type": "mcp"}]});
        }),
        ("skill_metadata", |skills, _| {
            skills[0]["pluginId"] = json!("fixture");
        }),
        ("list", |skills, _| skills[0]["enabled"] = json!("yes")),
        ("list", |skills, _| {
            skills[0]["description"] = json!("x".repeat(2048));
        }),
        ("list", |skills, _| skills[1] = json!("fixture")),
        ("list", |skills, _| {
            *skills = Value::Array(vec![skills[1].clone(); 1025]);
        }),
    ];
    for (reason, change) in cases {
        Case::refuses(Mode::ReadWrite, reason, |case| {
            case.wire(|wire| change(&mut wire.list["data"][0]["skills"], &case.fixture.root));
        });
    }
    for (key, value) in [
        ("cwd", json!("/fixture-unrelated-home/other")),
        (
            "errors",
            json!([{"path": "/fixture-unrelated-home/SKILL.md"}]),
        ),
    ] {
        Case::refuses(Mode::ReadOnly, "list", |case| {
            case.wire(|wire| wire.list["data"][0][key] = value);
        });
    }
}

#[test]
fn skill_links_and_references_stay_inside_the_checkout() {
    // A plain directory needs no link, and a session may select nothing.
    let case = Case::new(Mode::ReadWrite);
    let entry = case.fixture.entry.clone();
    fs::remove_file(&entry).unwrap();
    fs::rename(case.fixture.root.join(LINKED), &entry).unwrap();
    case.wire(|wire| {
        wire.list["data"][0]["skills"][0]["path"] = json!(entry.join("SKILL.md"));
    });
    block_on(async {
        let mut session = case.open().await;
        let evidence = case.discover(&mut session).await.unwrap();
        assert_eq!(
            evidence.skills()[0].descriptor(),
            Path::new(".agents/skills/fixture-authoring/SKILL.md")
        );
        let none = session
            .discover_native_context(
                CodexNativeDiscoveryRequest::new(deadline()),
                case.services.clone(),
            )
            .await
            .unwrap();
        assert!(none.skills().is_empty());
        assert_eq!(none.unselected_skill_count(), 2);

        for request in [
            CodexNativeDiscoveryRequest::new(deadline()).with_skill(SKILL, ["../other/SKILL.md"]),
            CodexNativeDiscoveryRequest::new(deadline()).with_skill(SKILL, ["missing.md"]),
            CodexNativeDiscoveryRequest::new(deadline()).with_skill("../escape", [""; 0]),
            request().with_skill(SKILL, [""; 0]),
        ] {
            case.refused(
                session
                    .discover_native_context(request, case.services.clone())
                    .await,
                "path",
            );
        }
        case.finish(session).await;
    });
    case.fixture.release();

    let links: [fn(&Path, &Path); 4] = [
        // Escaped, dangling, chained, and self-identical content elsewhere.
        |_, entry| symlink("/", entry).unwrap(),
        |_, entry| symlink("../../tools/missing", entry).unwrap(),
        |root, entry| {
            symlink("authoring", root.join("tools/alias")).unwrap();
            symlink("../../tools/alias", entry).unwrap();
        },
        |root, entry| {
            let outside = root.parent().unwrap().join("outside");
            fs::create_dir_all(&outside).unwrap();
            fs::copy(root.join(LINKED).join("SKILL.md"), outside.join("SKILL.md")).unwrap();
            symlink("../../../outside", entry).unwrap();
        },
    ];
    for link in links {
        Case::refuses(Mode::ReadWrite, "path", |case| {
            fs::remove_file(&case.fixture.entry).unwrap();
            link(&case.fixture.root, &case.fixture.entry);
        });
    }
    Case::refuses(Mode::ReadWrite, "skill_metadata", |case| {
        let agents = case.fixture.root.join(LINKED).join("agents");
        fs::create_dir_all(&agents).unwrap();
        fs::write(agents.join("openai.yaml"), "policy: {}").unwrap();
    });
}

#[test]
fn lexical_link_target_must_match_the_provider_reported_path_without_outside_reads() {
    let case = Case::new(Mode::ReadWrite);
    let root = case.fixture.root.clone();
    let entry = case.fixture.entry.clone();
    let outside = root.parent().unwrap().join("outside-authoring");
    let outside_nested = outside.join("nested");
    let outside_skill = outside.join("authoring");
    fs::create_dir_all(&outside_nested).unwrap();
    fs::create_dir_all(&outside_skill).unwrap();
    let sentinel = "Synthetic outside skill.";
    fs::write(outside_skill.join("SKILL.md"), sentinel).unwrap();

    // direct_link_target resolves `tools/alias/../authoring` lexically to
    // root/tools/authoring, while on-disk resolution follows the alias out of
    // the checkout before applying `..`.
    symlink(&outside_nested, root.join("tools/alias")).unwrap();
    fs::remove_file(&entry).unwrap();
    symlink("../../tools/alias/../authoring", &entry).unwrap();
    let lexical = root.join(LINKED);
    assert_eq!(
        fs::canonicalize(&entry).unwrap(),
        fs::canonicalize(&outside_skill).unwrap()
    );
    assert_ne!(
        fs::canonicalize(&entry).unwrap(),
        fs::canonicalize(&lexical).unwrap()
    );

    let reported = outside_skill.join("SKILL.md");
    case.wire(|wire| {
        wire.list["data"][0]["skills"][0]["path"] = json!(reported.clone());
    });
    block_on(async {
        let mut session = case.open().await;
        let before = peer::methods(&case.peers[0]).len();
        let error = match case.discover(&mut session).await {
            Err(error) => error,
            Ok(_) => panic!("expected refusal on a different provider-reported path"),
        };
        // Capture reads only the lexical in-root path. If it followed the disk
        // target, the lease boundary would refuse before skills/list and this
        // list comparison would never run.
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.codex.workspace_discovery.skill_foreign"
        );
        assert_eq!(peer::methods(&case.peers[0])[before..], DISCOVERY);
        let rendered = format!("{error:?}");
        assert!(!rendered.contains(reported.to_str().unwrap()));
        assert!(!rendered.contains(outside.to_str().unwrap()));
        assert!(!rendered.contains(sentinel));
        case.redacted(&rendered);
        case.finish(session).await;
    });
    case.fixture.release();
}

#[test]
fn drift_and_revocation_invalidate_evidence_without_ending_the_session() {
    let drifts: [(&str, Drift); 5] = [
        ("stale", |case| {
            fs::write(case.fixture.root.join("AGENTS.md"), "Synthetic edit.").unwrap();
        }),
        ("stale", |case| {
            let reference = case.fixture.root.join(LINKED).join(REFERENCE);
            fs::write(reference, "Synthetic edit.").unwrap();
        }),
        ("stale", |case| {
            // Same text at a new canonical location.
            let moved = case.fixture.root.join("tools/moved");
            fs::rename(case.fixture.root.join(LINKED), &moved).unwrap();
            fs::remove_file(&case.fixture.entry).unwrap();
            symlink("../../tools/moved", &case.fixture.entry).unwrap();
        }),
        ("trust", |case| {
            let root = case.fixture.root.to_str().unwrap();
            case.wire(|wire| {
                wire.config["config"]["projects"][root]["trust_level"] = json!("untrusted");
            });
        }),
        ("stale", |case| {
            // Codex sees one more skill than the evidence recorded.
            case.wire(|wire| {
                let skills = wire.list["data"][0]["skills"].as_array_mut().unwrap();
                skills.push(row("fixture-added", Path::new("/fixture"), "user"));
            });
        }),
    ];
    for (reason, drift) in drifts {
        let case = Case::new(Mode::ReadWrite);
        block_on(async {
            let mut session = case.open().await;
            let evidence = case.discover(&mut session).await.unwrap();
            drift(&case);
            case.refused(case.revalidate(&mut session, &evidence).await, reason);
            let turn = session
                .start_turn(turn_request("read"), case.services.clone())
                .await
                .unwrap();
            assert_eq!(settle(turn).await.0.status(), &TerminalStatus::Completed);
            case.finish(session).await;
        });
        case.fixture.release();
    }

    // Notifications invalidate both the in-flight result and older evidence.
    let case = Case::new(Mode::ReadOnly);
    block_on(async {
        let mut session = case.open().await;
        let evidence = case.discover(&mut session).await.unwrap();
        case.wire(|wire| wire.invalidate_on_list = true);
        case.refused(case.discover(&mut session).await, "stale");
        case.wire(|wire| wire.invalidate_on_list = false);
        case.refused(case.revalidate(&mut session, &evidence).await, "stale");
        case.discover(&mut session).await.unwrap();
        case.finish(session).await;
    });
    case.fixture.release();
}

#[test]
fn host_authority_deadline_turn_and_account_are_checked() {
    let case = Case::new(Mode::ReadWrite);
    block_on(async {
        let mut session = case.open().await;
        let sent = peer::methods(&case.peers[0]).len();
        let expired =
            CodexNativeDiscoveryRequest::new(Deadline::at(MonotonicInstant::from_ticks(0)));
        case.refused(
            session
                .discover_native_context(expired, case.services.clone())
                .await,
            "deadline",
        );
        let other_host =
            HostServices::new(swallowtail_core::ExecutionHostId::new("another-host").unwrap());
        assert!(
            session
                .discover_native_context(request(), other_host)
                .await
                .is_err()
        );
        let turn = session
            .start_turn(turn_request("hold"), case.services.clone())
            .await
            .unwrap();
        let during = peer::methods(&case.peers[0]).len();
        case.refused(case.discover(&mut session).await, "turn_active");
        assert_eq!(peer::methods(&case.peers[0]).len(), during);
        turn.cancellation().request().await.unwrap();
        settle(turn).await;
        assert!(!peer::methods(&case.peers[0])[..sent].contains(&"skills/list".to_owned()));

        // A host that did not issue the lease, or no longer honours it,
        // refuses the read.
        let foreign = LocalProcessHost::builder(LocalProcessLimits::default())
            .approve_working_resource(case.fixture.resource.clone(), &case.fixture.root)
            .build();
        let revoked = case
            .services
            .clone()
            .with_working_resource_io(Arc::new(foreign));
        case.refused(
            session.discover_native_context(request(), revoked).await,
            "path",
        );
        case.discover(&mut session).await.unwrap();

        case.wire(|wire| wire.account["userId"] = json!("another-fixture-person"));
        let error = case.discover(&mut session).await.unwrap_err();
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.codex.preflight.account_mismatch"
        );
        assert!(!format!("{error:?}").contains("another-fixture-person"));
        case.finish(session).await;
    });
    case.fixture.release();
}

fn scripted(root: &Path, mode: Mode, resume: bool, wire: Arc<Mutex<Wire>>) -> ScriptedProcess {
    let root = root.to_path_buf();
    peer::scripted(move |request, process| {
        let wire = wire.lock().unwrap();
        let params = &request["params"];
        let result = match request["method"].as_str() {
            Some("initialize") => json!({"userAgent": "codex-app-server/0.179.0"}),
            Some("initialized") => return,
            Some("config/read") => {
                assert_eq!(params, &json!({"includeLayers": false, "cwd": root}));
                wire.config.clone()
            }
            Some("getAuthStatus") => peer::auth_status(Some("chatgpt")),
            Some("account/read") => wire.account.clone(),
            Some("skills/list") => {
                assert_eq!(params, &json!({"cwds": [root], "forceReload": true}));
                if wire.invalidate_on_list {
                    peer::push(process, json!({"method": "skills/changed", "params": {}}));
                }
                wire.list.clone()
            }
            Some("thread/read") => json!({"thread": {"id": THREAD, "cwd": root}}),
            Some(method @ ("thread/start" | "thread/resume")) => {
                assert_eq!(resume, method == "thread/resume");
                let mut reply = thread_reply(&root);
                reply["thread"]["cwd"] = json!(root);
                reply["approvalPolicy"] = json!("never");
                reply["instructionSources"] = wire.sources.clone();
                if mode == Mode::ReadOnly {
                    reply["sandbox"] = json!({"type": "readOnly"});
                }
                reply
            }
            Some("turn/start") => {
                let turn = params["input"][0]["text"].as_str().unwrap();
                peer::reply(process, request, json!({"turn": {"id": turn}}));
                if turn != "hold" {
                    peer::finish(process, turn, "Done.");
                }
                return;
            }
            Some("turn/interrupt") => {
                peer::reply(process, request, json!({}));
                peer::terminal(process, "hold", "interrupted");
                return;
            }
            other => panic!("unexpected discovery peer RPC {other:?}"),
        };
        peer::reply(process, request, result);
    })
}
