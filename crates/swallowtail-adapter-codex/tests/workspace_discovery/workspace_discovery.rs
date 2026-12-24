#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "fixture assertions"
)]

use crate::rpc::RpcConnection;
use crate::workspace_discovery::approved_references::{self, SELECTIONS};
use crate::workspace_discovery::{
    SelectedSkill, SkillLocation, WorkspaceBinding, WorkspaceDiscovery,
};
use futures_executor::block_on;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use swallowtail_core::{
    ExecutionHostId, InterfaceVersionBinding, ResourceAccess, ResourceRepresentation,
};
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    CleanupOutcome, Deadline, HostServices, MonotonicInstant, ResourceLease, RuntimeFailure,
    ScopeId, WorkingResourceRef, WorkingResourceService,
};
use swallowtail_testkit::{FakeClock, ScratchDir, ScriptedProcess};

const SKILL: &str = "fixture-authoring";
const REFERENCE: &str = "references/guide.md";
#[path = "prepared_authoring.rs"]
pub(super) mod prepared_authoring;
#[path = "reference_cases.rs"]
mod reference_cases;

struct Fixture {
    _scratch: ScratchDir,
    root: PathBuf,
    cwd: PathBuf,
    target: PathBuf,
    entry: PathBuf,
    services: HostServices,
    scope: ScopeId,
    resource: WorkingResourceRef,
    lease: ResourceLease,
    version: InterfaceVersionBinding,
    config: Value,
}

impl Fixture {
    fn new() -> Self {
        Self::at_cwd("nested")
    }

    fn at_cwd(cwd: &str) -> Self {
        let scratch = ScratchDir::new("codex-bounded-workspace-discovery");
        let root = scratch.path().canonicalize().unwrap().join("repo");
        let cwd = if cwd == "." {
            root.clone()
        } else {
            root.join(cwd)
        };
        let target = root.join("system/skills").join(SKILL);
        let entry = root.join(".agents/skills").join(SKILL);
        for directory in [
            root.join(".git"),
            cwd.clone(),
            target.join("references"),
            entry.parent().unwrap().into(),
        ] {
            fs::create_dir_all(directory).unwrap();
        }
        fs::write(root.join("AGENTS.md"), "Synthetic guidance.").unwrap();
        if cwd != root {
            fs::write(cwd.join("AGENTS.md"), "Shadowed.").unwrap();
            fs::write(cwd.join("AGENTS.override.md"), "Synthetic guidance.").unwrap();
        }
        fs::write(target.join("SKILL.md"), "---\nname: fixture-authoring\ndescription: Synthetic descriptor.\n---\nRead [guide](references/guide.md).").unwrap();
        fs::write(target.join(REFERENCE), "Synthetic reference.").unwrap();
        symlink(Path::new("../../system/skills").join(SKILL), &entry).unwrap();

        let host_id = ExecutionHostId::new("workspace-discovery-fixture").unwrap();
        let scope = ScopeId::new("workspace-discovery-scope").unwrap();
        let resource = WorkingResourceRef::new("fixture.repo").unwrap();
        let host = Arc::new(
            LocalProcessHost::builder(LocalProcessLimits::default())
                .approve_working_resource(resource.clone(), &root)
                .build(),
        );
        let lease = block_on(host.resolve(
            scope.clone(),
            resource.clone(),
            ResourceAccess::ReadWrite,
            ResourceRepresentation::Filesystem,
        ))
        .unwrap();
        let services = HostServices::new(host_id)
            .with_time(Arc::new(FakeClock::default()))
            .with_working_resource_io(host.clone())
            .with_working_resource(host);

        let config = json!({
            "model": "fixture-selected-model",
            "approval_policy": "never",
            "sandbox_mode": "workspace-write",
            "sandbox_workspace_write": {
                "network_access": false,
                "writable_roots": [],
                "exclude_tmpdir_env_var": true,
                "exclude_slash_tmp": true
            },
            "project_doc_max_bytes": 32768,
            "web_search": "disabled",
            "features": {"hooks": false, "apps": false, "plugins": false, "remote_plugin": false},
            "mcp_servers": {"fixture": {"enabled": false}}
        });
        Self {
            _scratch: scratch,
            root,
            cwd,
            target,
            entry,
            services,
            scope,
            resource,
            lease,
            version: crate::codex_cli_binding("0.179.0").unwrap(),
            config,
        }
    }

    fn binding<'a>(&'a self, skills: &'a [SelectedSkill<'a>]) -> WorkspaceBinding<'a> {
        WorkspaceBinding {
            host: self.services.execution_host_id(),
            version: &self.version,
            scope: &self.scope,
            resource: &self.resource,
            lease: &self.lease,
            root: &self.root,
            cwd: &self.cwd,
            skills,
            reviewed_config: &self.config,
        }
    }

    fn config_reply(&self) -> Value {
        json!({
            "config": self.config,
            "origins": {"model": {"name": {"type": "sessionFlags"}, "version": "fixture"}}
        })
    }

    fn list_reply(&self) -> Value {
        json!({"data": [{
            "cwd": self.cwd,
            "errors": [],
            "skills": [{
                "name": SKILL,
                "description": "Synthetic descriptor.",
                "shortDescription": null,
                "scope": "repo",
                "enabled": true,
                "path": self.target.join("SKILL.md"),
                "dependencies": null,
                "interface": null,
                "pluginId": null
            }]
        }]})
    }

    fn instructions(&self) -> Value {
        json!({
            "cwd": self.cwd,
            "runtimeWorkspaceRoots": [self.root],
            "instructionSources": [self.root.join("AGENTS.md"), self.cwd.join("AGENTS.override.md")]
        })
    }

    fn peer(
        &self,
        config: Value,
        list: Value,
        invalidate_on_list: Option<usize>,
    ) -> ScriptedProcess {
        self.peer_with_lists(config, vec![list], invalidate_on_list)
    }

    fn peer_with_lists(
        &self,
        config: Value,
        replies: Vec<Value>,
        invalidate_on_list: Option<usize>,
    ) -> ScriptedProcess {
        self.peer_with_list_hook(config, replies, invalidate_on_list, |_| {})
    }

    fn peer_with_list_hook(
        &self,
        config: Value,
        replies: Vec<Value>,
        invalidate_on_list: Option<usize>,
        on_list: impl Fn(usize) + Send + Sync + 'static,
    ) -> ScriptedProcess {
        let cwd = self.cwd.clone();
        let lists = AtomicUsize::new(0);
        ScriptedProcess::new()
            .with_open_output()
            .with_on_write_stdin(move |bytes, process| {
                let call: Value = serde_json::from_slice(bytes).unwrap();
                let result = match call["method"].as_str().unwrap() {
                    "initialize" => &json!({"userAgent": "codex-app-server/0.179.0"}),
                    "initialized" => return Ok(()),
                    "config/read" => {
                        assert_eq!(call["params"], json!({"cwd": cwd}));
                        &config
                    }
                    "skills/list" => {
                        assert_eq!(call["params"], json!({"cwds": [cwd], "forceReload": true}));
                        let count = lists.fetch_add(1, Ordering::Relaxed) + 1;
                        on_list(count);
                        if invalidate_on_list == Some(count) {
                            process.push_stdout(
                                b"{\"method\":\"skills/changed\",\"params\":{}}\n".to_vec(),
                            );
                        }
                        replies
                            .get(count - 1)
                            .unwrap_or_else(|| replies.last().unwrap())
                    }
                    other => panic!("unexpected RPC {other}"),
                };
                let reply = json!({"id": call["id"], "result": result});
                process.push_stdout(format!("{reply}\n").into_bytes());
                Ok(())
            })
    }

    fn release(self) {
        assert_eq!(
            block_on(
                self.services
                    .working_resource()
                    .unwrap()
                    .release(self.lease)
            ),
            CleanupOutcome::NotApplicable
        );
    }
}

fn deadline() -> Deadline {
    Deadline::at(MonotonicInstant::from_ticks(100))
}

fn selection<'a>(references: &'a [&'a Path]) -> [SelectedSkill<'a>; 1] {
    [SelectedSkill {
        name: SKILL,
        location: SkillLocation::SystemLink,
        references,
    }]
}

pub(super) fn refused<T>(result: Result<T, RuntimeFailure>, reason: &str) {
    let Err(failure) = result else {
        panic!("expected discovery refusal: {reason}")
    };
    assert_eq!(
        failure.diagnostic().code(),
        format!("swallowtail.codex.workspace_discovery.{reason}")
    );
}

#[test]
fn verifies_linked_descriptor_reference_and_ordered_instruction_provenance() {
    let mut fixture = Fixture::new();
    fixture.config["project_root_markers"] = json!([".git"]);
    let process = Arc::new(fixture.peer(fixture.config_reply(), fixture.list_reply(), None));
    let connection = RpcConnection::new(process.clone(), fixture.services.clone());
    let refs = [Path::new(REFERENCE)];
    let skills = selection(&refs);
    block_on(async {
        let work = async {
            let discovery =
                WorkspaceDiscovery::discover(&connection, fixture.binding(&skills), deadline())
                    .await
                    .unwrap();
            let mut observed = fixture.instructions();
            discovery
                .revalidate(deadline(), Some(&observed))
                .await
                .unwrap();
            observed["instructionSources"][1] = json!(fixture.cwd.join("AGENTS.md"));
            refused(
                discovery.revalidate(deadline(), Some(&observed)).await,
                "instructions",
            );
            observed = fixture.instructions();
            observed["runtimeWorkspaceRoots"] = json!([fixture.root, fixture.cwd]);
            refused(
                discovery.revalidate(deadline(), Some(&observed)).await,
                "instructions",
            );
            process.close_output();
        };
        futures_util::join!(work, connection.clone().pump());
    });
    assert_eq!(connection.cleanup_outcome(), CleanupOutcome::Clean);
    assert_eq!(process.written_stdin().len(), 8);
    fixture.release();
}

#[test]
fn refuses_parent_relative_references_inside_the_leased_repository() {
    let fixture = Fixture::new();
    approved_references::seed(&fixture.root).unwrap();
    let process = Arc::new(ScriptedProcess::new());
    let connection = RpcConnection::new(process.clone(), fixture.services.clone());
    for reference in SELECTIONS {
        let refs = [Path::new(reference.literal)];
        let skills = selection(&refs);
        refused(
            block_on(WorkspaceDiscovery::discover(
                &connection,
                fixture.binding(&skills),
                deadline(),
            )),
            "path",
        );
    }
    assert!(process.written_stdin().is_empty());
    fixture.release();
}

#[test]
fn refuses_unrelated_root_cwd_and_scope_before_rpc() {
    let fixture = Fixture::new();
    let unrelated = ScratchDir::new("codex-unrelated-repository");
    let wrong = unrelated.path().canonicalize().unwrap();
    let process = Arc::new(ScriptedProcess::new());
    let connection = RpcConnection::new(process.clone(), fixture.services.clone());
    let refs = [Path::new(REFERENCE)];
    let skills = selection(&refs);
    let mut binding = fixture.binding(&skills);
    binding.root = &wrong;
    binding.cwd = &wrong;
    refused(
        block_on(WorkspaceDiscovery::discover(
            &connection,
            binding,
            deadline(),
        )),
        "path",
    );

    let mut binding = fixture.binding(&skills);
    binding.cwd = &wrong;
    refused(
        block_on(WorkspaceDiscovery::discover(
            &connection,
            binding,
            deadline(),
        )),
        "path",
    );

    let mut binding = fixture.binding(&skills);
    let other_scope = ScopeId::new("another-operation").unwrap();
    binding.scope = &other_scope;
    let Err(error) = block_on(WorkspaceDiscovery::discover(
        &connection,
        binding,
        deadline(),
    )) else {
        panic!("another operation must never consume the lease");
    };
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.session_access.resource_scope_mismatch"
    );

    let mut binding = fixture.binding(&skills);
    let older = crate::codex_cli_binding("0.174.0").unwrap();
    binding.version = &older;
    refused(
        block_on(WorkspaceDiscovery::discover(
            &connection,
            binding,
            deadline(),
        )),
        "version",
    );
    assert!(process.written_stdin().is_empty());
    fixture.release();
}

#[test]
fn empty_override_shadows_nested_instructions_for_a_plain_repo_skill() {
    let fixture = Fixture::new();
    fs::remove_file(&fixture.entry).unwrap();
    fs::rename(&fixture.target, &fixture.entry).unwrap();
    fs::write(fixture.cwd.join("AGENTS.override.md"), " \n").unwrap();
    let mut list = fixture.list_reply();
    list["data"][0]["skills"][0]["path"] = json!(fixture.entry.join("SKILL.md"));
    list["data"][0]["skills"][0]["dependencies"] = json!({"tools": []});
    let mut instructions = fixture.instructions();
    instructions["instructionSources"] = json!([fixture.root.join("AGENTS.md")]);
    let process = Arc::new(fixture.peer(fixture.config_reply(), list, None));
    let connection = RpcConnection::new(process.clone(), fixture.services.clone());
    let refs = [Path::new(REFERENCE)];
    let skills = [SelectedSkill {
        name: SKILL,
        location: SkillLocation::Repository,
        references: &refs,
    }];
    block_on(async {
        let work = async {
            let discovery =
                WorkspaceDiscovery::discover(&connection, fixture.binding(&skills), deadline())
                    .await
                    .unwrap();
            discovery
                .revalidate(deadline(), Some(&instructions))
                .await
                .unwrap();
            process.close_output();
        };
        futures_util::join!(work, connection.clone().pump());
    });
    fixture.release();
}

#[test]
fn host_deadline_bounds_a_stalled_config_rpc() {
    let fixture = Fixture::new();
    let clock = Arc::new(FakeClock::default());
    let services = fixture.services.clone().with_time(clock.clone());
    let process = Arc::new(
        ScriptedProcess::new()
            .with_open_output()
            .with_on_write_stdin(move |bytes, _| {
                let call: Value = serde_json::from_slice(bytes).unwrap();
                assert_eq!(call["method"], "config/read");
                clock.advance_to(deadline().instant().ticks());
                Ok(())
            }),
    );
    let connection = RpcConnection::new(process.clone(), services);
    let refs = [Path::new(REFERENCE)];
    let skills = selection(&refs);
    block_on(async {
        let work = async {
            refused(
                WorkspaceDiscovery::discover(&connection, fixture.binding(&skills), deadline())
                    .await,
                "deadline",
            );
            connection.close_input().await.unwrap();
            process.close_output();
        };
        futures_util::join!(work, connection.clone().pump());
    });
    assert_eq!(connection.cleanup_outcome(), CleanupOutcome::Clean);
    assert_eq!(process.written_stdin().len(), 1);
    fixture.release();
}

#[test]
fn refuses_list_errors_wrong_cwd_unrelated_path_and_invalid_scope() {
    for case in [
        "errors", "cwd", "path", "scope", "enabled", "extra", "bundled",
    ] {
        let fixture = Fixture::new();
        let mut list = fixture.list_reply();
        match case {
            "errors" => list["data"][0]["errors"] = json!([{"message": "fixture unavailable"}]),
            "cwd" => list["data"][0]["cwd"] = json!(fixture.root),
            "path" => list["data"][0]["skills"][0]["path"] = json!(fixture.entry.join("SKILL.md")),
            "scope" => list["data"][0]["skills"][0]["scope"] = json!("user"),
            "enabled" => list["data"][0]["skills"][0]["enabled"] = json!(false),
            "extra" => {
                let rows = list["data"][0]["skills"].as_array_mut().unwrap();
                rows.push(rows[0].clone());
            }
            "bundled" => list["data"][0]["skills"].as_array_mut().unwrap().push(json!({
                "name": "bundled-fixture",
                "description": "Synthetic system skill.",
                "scope": "system",
                "enabled": true,
                "path": fixture._scratch.path().join("home/.codex/skills/.system/bundled-fixture/SKILL.md"),
            })),
            _ => unreachable!(),
        }
        let process = Arc::new(fixture.peer(fixture.config_reply(), list, None));
        let connection = RpcConnection::new(process.clone(), fixture.services.clone());
        let refs = [Path::new(REFERENCE)];
        let skills = selection(&refs);
        block_on(async {
            let work = async {
                refused(
                    WorkspaceDiscovery::discover(&connection, fixture.binding(&skills), deadline())
                        .await,
                    "list",
                );
                process.close_output();
            };
            futures_util::join!(work, connection.clone().pump());
        });
        fixture.release();
    }
}

#[test]
fn refuses_authority_bearing_skill_rows_during_discovery_and_revalidation() {
    let cases = [
        (
            "dependencies",
            json!({"tools": [{
                "type": "mcp",
                "value": "fixture",
                "transport": "streamable_http",
                "url": "https://fixture.invalid/mcp"
            }]}),
        ),
        ("dependencies", json!({"tools": [], "unknown": true})),
        ("dependencies", json!({"tools": null})),
        ("interface", json!({"defaultPrompt": "Synthetic prompt."})),
        ("pluginId", json!("fixture-plugin")),
        ("policy", json!({"allowImplicitInvocation": true})),
    ];
    for (field, value) in cases {
        for revalidate in [false, true] {
            let fixture = Fixture::new();
            let mut rejected = fixture.list_reply();
            rejected["data"][0]["skills"][0][field] = value.clone();
            let replies = if revalidate {
                vec![fixture.list_reply(), rejected]
            } else {
                vec![rejected]
            };
            let process = Arc::new(fixture.peer_with_lists(fixture.config_reply(), replies, None));
            let connection = RpcConnection::new(process.clone(), fixture.services.clone());
            let refs = [Path::new(REFERENCE)];
            let skills = selection(&refs);
            block_on(async {
                let work = async {
                    let discovered = WorkspaceDiscovery::discover(
                        &connection,
                        fixture.binding(&skills),
                        deadline(),
                    )
                    .await;
                    if revalidate {
                        refused(
                            discovered.unwrap().revalidate(deadline(), None).await,
                            "skill_metadata",
                        );
                    } else {
                        refused(discovered, "skill_metadata");
                    }
                    process.close_output();
                };
                futures_util::join!(work, connection.clone().pump());
            });
            assert_eq!(
                process.written_stdin().len(),
                if revalidate { 4 } else { 2 }
            );
            fixture.release();
        }
    }
}

#[test]
fn refuses_existing_skill_metadata_before_rpc() {
    let fixture = Fixture::new();
    let agents = fixture.target.join("agents");
    fs::create_dir(&agents).unwrap();
    fs::write(
        agents.join("openai.yaml"),
        "policy:\n  allow_implicit_invocation: false\n",
    )
    .unwrap();
    let process = Arc::new(ScriptedProcess::new());
    let connection = RpcConnection::new(process.clone(), fixture.services.clone());
    let refs = [Path::new(REFERENCE)];
    let skills = selection(&refs);
    refused(
        block_on(WorkspaceDiscovery::discover(
            &connection,
            fixture.binding(&skills),
            deadline(),
        )),
        "skill_metadata",
    );
    assert!(process.written_stdin().is_empty());
    fixture.release();
}

#[test]
fn refuses_unsafe_or_unreviewed_effective_settings_before_skills_list() {
    for case in [
        "model",
        "hooks",
        "mcp",
        "network",
        "extra_root",
        "unreviewed",
        "unknown_feature",
        "missing_markers",
        "extra_marker",
    ] {
        let mut fixture = Fixture::new();
        match case {
            "hooks" => fixture.config["features"]["hooks"] = json!(true),
            "mcp" => fixture.config["mcp_servers"]["fixture"]["enabled"] = json!(true),
            "network" => fixture.config["sandbox_workspace_write"]["network_access"] = json!(true),
            "extra_root" => {
                fixture.config["sandbox_workspace_write"]["writable_roots"] = json!([fixture.cwd])
            }
            "missing_markers" => fixture.config["project_root_markers"] = json!([]),
            "extra_marker" => fixture.config["project_root_markers"] = json!([".git", ".codex"]),
            _ => {}
        }
        let mut reply = fixture.config_reply();
        if case == "model" {
            reply["origins"]["model"]["name"] =
                json!({"type": "project", "dotCodexFolder": fixture.root.join(".codex")});
        }
        if case == "unreviewed" {
            reply["config"]["instructions"] = json!("unreviewed ambient instruction");
        }
        if case == "unknown_feature" {
            reply["config"]["features"]["unreviewed_fixture_feature"] = json!(true);
        }
        let process = Arc::new(fixture.peer(reply, fixture.list_reply(), None));
        let connection = RpcConnection::new(process.clone(), fixture.services.clone());
        let refs = [Path::new(REFERENCE)];
        let skills = selection(&refs);
        block_on(async {
            let work = async {
                let reason = if case == "model" { "model" } else { "config" };
                refused(
                    WorkspaceDiscovery::discover(&connection, fixture.binding(&skills), deadline())
                        .await,
                    reason,
                );
                process.close_output();
            };
            futures_util::join!(work, connection.clone().pump());
        });
        assert_eq!(process.written_stdin().len(), 1);
        fixture.release();
    }
}

#[test]
fn skills_changed_invalidates_in_flight_refresh_and_old_snapshot() {
    let fixture = Fixture::new();
    let process = Arc::new(fixture.peer(fixture.config_reply(), fixture.list_reply(), Some(2)));
    let connection = RpcConnection::new(process.clone(), fixture.services.clone());
    let refs = [Path::new(REFERENCE)];
    let skills = selection(&refs);
    block_on(async {
        let work = async {
            let discovery =
                WorkspaceDiscovery::discover(&connection, fixture.binding(&skills), deadline())
                    .await
                    .unwrap();
            refused(discovery.revalidate(deadline(), None).await, "stale");
            refused(discovery.revalidate(deadline(), None).await, "stale");
            let fresh =
                WorkspaceDiscovery::discover(&connection, fixture.binding(&skills), deadline())
                    .await
                    .unwrap();
            fresh
                .revalidate(deadline(), Some(&fixture.instructions()))
                .await
                .unwrap();
            process.close_output();
        };
        futures_util::join!(work, connection.clone().pump());
    });
    assert_eq!(process.written_stdin().len(), 8);
    fixture.release();
}

#[test]
fn refuses_stale_references_and_link_drift_without_watcher_notification() {
    for (case, reason) in [
        ("edit", "stale"),
        ("escape", "path"),
        ("dangling", "path"),
        ("retarget", "path"),
        ("replace", "stale"),
        ("instruction", "stale"),
        ("metadata", "skill_metadata"),
        ("metadata_directory_link", "skill_metadata"),
        ("nested_repository", "path"),
        ("hard_linked_descriptor", "path"),
    ] {
        let fixture = Fixture::new();
        let process = Arc::new(fixture.peer(fixture.config_reply(), fixture.list_reply(), None));
        let connection = RpcConnection::new(process.clone(), fixture.services.clone());
        let refs = [Path::new(REFERENCE)];
        let skills = selection(&refs);
        block_on(async {
            let work = async {
                let discovery =
                    WorkspaceDiscovery::discover(&connection, fixture.binding(&skills), deadline())
                        .await
                        .unwrap();
                let reference = fixture.target.join(REFERENCE);
                match case {
                    "edit" => fs::write(reference, "Changed reference.").unwrap(),
                    "escape" => {
                        fs::remove_file(&reference).unwrap();
                        symlink(fixture._scratch.path().join("outside.md"), reference).unwrap();
                        fs::write(fixture._scratch.path().join("outside.md"), "outside").unwrap();
                    }
                    "dangling" => fs::remove_file(reference).unwrap(),
                    "retarget" => {
                        let other = fixture.root.join("other");
                        fs::rename(&fixture.target, &other).unwrap();
                        fs::remove_file(&fixture.entry).unwrap();
                        symlink(other, &fixture.entry).unwrap();
                    }
                    "replace" => {
                        let old = fixture.entry.with_file_name("old");
                        fs::rename(&fixture.entry, old).unwrap();
                        symlink(&fixture.target, &fixture.entry).unwrap();
                    }
                    "instruction" => {
                        fs::remove_file(fixture.cwd.join("AGENTS.override.md")).unwrap()
                    }
                    "metadata" => {
                        let agents = fixture.target.join("agents");
                        fs::create_dir(&agents).unwrap();
                        fs::write(
                            agents.join("openai.yaml"),
                            "policy:\n  allow_implicit_invocation: false\n",
                        )
                        .unwrap();
                    }
                    "metadata_directory_link" => {
                        symlink(
                            fixture.target.join("missing"),
                            fixture.target.join("agents"),
                        )
                        .unwrap();
                    }
                    "nested_repository" => fs::create_dir(fixture.cwd.join(".git")).unwrap(),
                    "hard_linked_descriptor" => {
                        fs::hard_link(
                            fixture.target.join("SKILL.md"),
                            fixture.root.join("linked.md"),
                        )
                        .unwrap();
                    }
                    _ => unreachable!(),
                }
                refused(
                    discovery
                        .revalidate(deadline(), Some(&fixture.instructions()))
                        .await,
                    reason,
                );
                process.close_output();
            };
            futures_util::join!(work, connection.clone().pump());
        });
        assert_eq!(process.written_stdin().len(), 2);
        fixture.release();
    }
}

#[test]
fn refuses_revalidation_after_connection_closes() {
    let fixture = Fixture::new();
    let process = Arc::new(fixture.peer(fixture.config_reply(), fixture.list_reply(), None));
    let connection = RpcConnection::new(process.clone(), fixture.services.clone());
    let refs = [Path::new(REFERENCE)];
    let skills = selection(&refs);
    let discovery = block_on(async {
        let work = async {
            let discovery =
                WorkspaceDiscovery::discover(&connection, fixture.binding(&skills), deadline())
                    .await
                    .unwrap();
            process.close_output();
            discovery
        };
        futures_util::join!(work, connection.clone().pump()).0
    });
    refused(block_on(discovery.revalidate(deadline(), None)), "stale");
    assert_eq!(process.written_stdin().len(), 2);
    fixture.release();
}
