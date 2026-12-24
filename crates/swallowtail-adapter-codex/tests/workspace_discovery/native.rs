#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "fixture assertions"
)]

use super::workspace_discovery::refused;
use crate::app_server::close_connection;
use crate::process_close::{AppServerTask, close_budget, force_cleanup};
use crate::rpc::RpcConnection;
use crate::workspace_discovery::approved_references::{
    self, LINK_TEXT, Manifest, SELECTIONS, expected_receipts,
};
use crate::workspace_discovery::{
    SelectedSkill, SkillLocation, WorkspaceBinding, WorkspaceDiscovery,
};
use futures_executor::block_on;
use futures_util::FutureExt;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::symlink;
use std::panic::{AssertUnwindSafe, resume_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use swallowtail_core::{ExecutionHostId, ResourceAccess, ResourceRepresentation, SafeDiagnostic};
use swallowtail_host_local::{LocalExecutableLaunch, LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    CleanupOutcome, Deadline, DeadlineBound, ExecutableRef, HostServices, ProcessRequest, ScopeId,
    WorkingResourceRef,
};
use swallowtail_testkit::ScratchDir;

#[path = "../workspace_context/offline.rs"]
mod offline;
use offline::{
    ARTIFACT_0179, DIGEST_0179, SANDBOX_EXEC, VERSION_0179, guarded_arguments,
    isolated_environment, pinned_artifact,
};

const SKILL: &str = "fixture-authoring";
const REFERENCE: &str = "references/guide.md";
const MODEL: &str = "fixture-selected-model";
const CONFIG: &str = r#"
approval_policy = "never"
sandbox_mode = "workspace-write"
web_search = "disabled"
cli_auth_credentials_store = "file"
mcp_oauth_credentials_store = "file"
allow_login_shell = false
check_for_update_on_startup = false
project_doc_max_bytes = 32768

[sandbox_workspace_write]
writable_roots = []
network_access = false
exclude_tmpdir_env_var = true
exclude_slash_tmp = true

[analytics]
enabled = false

[feedback]
enabled = false

[features]
hooks = false
apps = false
plugins = false
remote_plugin = false
api_key_model_discovery = false
shell_snapshot = false

[skills.bundled]
enabled = false

[mcp_servers.fixture]
command = "/usr/bin/touch"
enabled = false
"#;

struct Workspace {
    _scratch: ScratchDir,
    root: PathBuf,
    repo: PathBuf,
    nested: PathBuf,
    codex_home: PathBuf,
    skill: PathBuf,
}

impl Workspace {
    fn new() -> Self {
        let scratch = ScratchDir::new("codex-native-leased-discovery");
        let root = scratch.path().canonicalize().unwrap();
        let repo = root.join("repo");
        let nested = repo.join("nested");
        let codex_home = root.join("home/.codex");
        let skill = repo.join("system/skills").join(SKILL);
        write(&repo.join(".git/HEAD"), "ref: refs/heads/fixture\n");
        fs::create_dir_all(repo.join(".git/objects")).unwrap();
        fs::create_dir_all(repo.join(".git/refs")).unwrap();
        write(&repo.join("AGENTS.md"), "Synthetic repository guidance.\n");
        write(&nested.join("AGENTS.md"), "Shadowed nested guidance.\n");
        write(&nested.join("AGENTS.override.md"), "Synthetic override.\n");
        write(
            &skill.join("SKILL.md"),
            concat!(
                "---\nname: fixture-authoring\ndescription: Synthetic passive skill.\n---\n",
                "Read [the reference](references/guide.md).\n",
            ),
        );
        let descriptor = skill.join("SKILL.md");
        let body = fs::read_to_string(&descriptor).unwrap();
        write(&descriptor, &format!("{body}{LINK_TEXT}"));
        write(&skill.join(REFERENCE), "Synthetic reference.\n");
        write(
            &codex_home.join("skills/.system/fixture-bundled/SKILL.md"),
            "---\nname: fixture-bundled\ndescription: Synthetic bundled cache entry.\n---\n",
        );
        fs::create_dir_all(repo.join(".agents/skills")).unwrap();
        approved_references::seed(&repo).unwrap();
        symlink(
            "../../system/skills/fixture-authoring",
            repo.join(".agents/skills").join(SKILL),
        )
        .unwrap();
        let marker = json!(root.join("mcp.marker"));
        write(
            &codex_home.join("config.toml"),
            &format!(
                "{CONFIG}args = [{marker}]\n[projects.{}]\ntrust_level = \"trusted\"\n",
                json!(repo)
            ),
        );
        fs::create_dir(root.join("tmp")).unwrap();
        Self {
            _scratch: scratch,
            root,
            repo,
            nested,
            codex_home,
            skill,
        }
    }

    fn reviewed_config(&self) -> Value {
        // Fill only paths assigned by this fixture. The rest is static review
        // input, including the pinned release's default and null settings.
        let mut config: Value = serde_json::from_str(include_str!("config-0.179.0.json")).unwrap();
        config["projects"] = json!({(self.repo.to_str().unwrap()): {"trust_level": "trusted"}});
        config["mcp_servers"]["fixture"]["args"] = json!([self.root.join("mcp.marker")]);
        config
    }

    fn launch(&self, artifact: &Path) -> LocalExecutableLaunch {
        LocalExecutableLaunch::new(SANDBOX_EXEC)
            .with_prefix_arguments(guarded_arguments(&self.root, artifact))
            .with_bootstrap_environment(isolated_environment(
                &self.root.join("home"),
                &self.codex_home,
                &self.root.join("tmp"),
            ))
    }
}

#[test]
fn leased_workspace_discovery_on_codex_0_179_0() {
    let Some(artifact) = pinned_artifact(VERSION_0179, ARTIFACT_0179, DIGEST_0179) else {
        return;
    };
    let workspace = Workspace::new();
    block_on(run(&workspace, &artifact));
    eprintln!("Pinned Codex {VERSION_0179} leased workspace discovery observed offline.");
}

async fn run(workspace: &Workspace, artifact: &Path) {
    let version = crate::codex_cli_binding(VERSION_0179).unwrap();
    let reviewed_config = workspace.reviewed_config();
    let scope = ScopeId::new("codex-native-leased-discovery").unwrap();
    let resource = WorkingResourceRef::new("fixture.repo").unwrap();
    let executable = ExecutableRef::new("fixture.seatbelt").unwrap();
    let host = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_working_resource(resource.clone(), &workspace.repo)
        .approve_executable_launch(executable.clone(), workspace.launch(artifact))
        .build_services(ExecutionHostId::new("codex-native-discovery-fixture").unwrap());
    let services = host.services();
    let resources = services.working_resource().unwrap();
    let lease = resources
        .resolve(
            scope.clone(),
            resource.clone(),
            ResourceAccess::ReadWrite,
            ResourceRepresentation::Filesystem,
        )
        .await
        .unwrap();
    let request = ProcessRequest::new(executable)
        .with_arguments([
            "-c".into(),
            format!("model='{}'", MODEL),
            "app-server".into(),
            "--listen".into(),
            "stdio://".into(),
        ])
        .with_working_resource(resource.clone());
    let process = match services
        .process()
        .unwrap()
        .start(scope.clone(), request)
        .await
    {
        Ok(process) => process,
        Err(error) => {
            let release = resources.release(lease).await;
            panic!("launch offline app-server: {error:?}, lease release: {release:?}");
        }
    };
    let connection = RpcConnection::new(Arc::from(process), services.clone());
    let task = match AppServerTask::spawn(
        services.task().unwrap().clone(),
        scope.clone(),
        Box::pin(connection.clone().pump()),
    ) {
        Ok(task) => task,
        Err(error) => {
            let cleanup = force_cleanup(connection.process(), services, || {
                SafeDiagnostic::new(
                    "fixture.cleanup_failed",
                    "Could not reap offline app-server",
                )
            })
            .await;
            let release = resources.release(lease).await;
            panic!("spawn pump: {error:?}, cleanup: {cleanup:?}, lease release: {release:?}");
        }
    };
    let result = AssertUnwindSafe(exercise(
        workspace,
        &connection,
        WorkspaceBinding {
            host: services.execution_host_id(),
            version: &version,
            scope: &scope,
            resource: &resource,
            lease: &lease,
            root: &workspace.repo,
            cwd: &workspace.repo,
            skills: &[],
            reviewed_config: &reviewed_config,
        },
    ))
    .catch_unwind()
    .await;
    let cleanup = close_connection(
        &connection,
        task,
        close_budget(services, Some(deadline(services, 10))),
    )
    .await;
    let release = resources.release(lease).await;
    assert_eq!(cleanup, CleanupOutcome::Clean);
    let exit = connection.process().wait().await.unwrap();
    assert!(exit.success(), "offline app-server exit: {:?}", exit.code());
    assert_eq!(connection.skills_generation(), None);
    assert_eq!(release, CleanupOutcome::NotApplicable);
    assert!(!workspace.codex_home.join("auth.json").exists());
    assert!(!workspace.root.join("mcp.marker").exists());
    assert!(!workspace.repo.join("reference.marker").exists());
    if let Err(panic) = result {
        resume_unwind(panic);
    }
}

async fn exercise(
    workspace: &Workspace,
    connection: &RpcConnection,
    binding: WorkspaceBinding<'_>,
) {
    let time = connection.services().time().unwrap();
    let limit = deadline(connection.services(), 40);
    let bound = DeadlineBound::new(time.clone(), limit);
    let hello = call(
        &bound,
        connection,
        "initialize",
        json!({
            "clientInfo": {"name": "offline-leased-discovery", "version": "1"},
            "capabilities": {"experimentalApi": true}
        }),
    )
    .await;
    assert_eq!(hello["codexHome"], json!(workspace.codex_home));
    assert!(hello["userAgent"].as_str().unwrap().contains("/0.179.0 "));
    bound
        .run(connection.notify("initialized", json!({})))
        .await
        .unwrap()
        .unwrap();

    let references = [Path::new(REFERENCE)];
    let skills = [selected_skill(&references)];
    let root = WorkspaceBinding {
        skills: &skills,
        ..binding
    };
    let nested = WorkspaceBinding {
        cwd: &workspace.nested,
        ..root
    };
    let root_snapshot =
        verify_cwd(workspace, connection, &bound, WorkspaceBinding { ..root }).await;
    let nested_snapshot = verify_cwd(workspace, connection, &bound, nested).await;

    for selection in SELECTIONS {
        let references = [Path::new(selection.literal)];
        let skills = [selected_skill(&references)];
        refused(
            WorkspaceDiscovery::discover(
                connection,
                WorkspaceBinding {
                    skills: &skills,
                    ..root
                },
                limit,
            )
            .await,
            "path",
        );
    }

    // Read through the host fixture alongside the native discovery snapshot.
    // Revalidation still requires the native list to contain only the selected row.
    let mut manifest = Manifest::approve(&root_snapshot, SKILL, &SELECTIONS, limit).unwrap();
    for (selection, expected) in SELECTIONS.iter().zip(expected_receipts()) {
        assert_eq!(
            manifest
                .read(&root_snapshot, root.lease, selection.literal, None)
                .await
                .unwrap(),
            expected,
        );
    }

    let drift_config = workspace.nested.join(".codex/config.toml");
    write(&drift_config, "project_doc_max_bytes = 16384\n");
    refused(nested_snapshot.revalidate(limit, None).await, "config");
    root_snapshot.revalidate(limit, None).await.unwrap();
    fs::remove_file(drift_config).unwrap();
    nested_snapshot.revalidate(limit, None).await.unwrap();

    let reference = workspace.skill.join(REFERENCE);
    write(&reference, "Changed synthetic reference.\n");
    refused(root_snapshot.revalidate(limit, None).await, "stale");

    let outside = workspace.root.join("outside-reference.md");
    write(&outside, "Synthetic reference outside the lease.\n");
    fs::remove_file(&reference).unwrap();
    symlink(&outside, &reference).unwrap();
    refused(
        WorkspaceDiscovery::discover(connection, WorkspaceBinding { ..root }, limit).await,
        "path",
    );
    refused(root_snapshot.revalidate(limit, None).await, "path");
    fs::remove_file(&reference).unwrap();
    write(&reference, "Synthetic reference.\n");

    let fresh = WorkspaceDiscovery::discover(connection, WorkspaceBinding { ..root }, limit)
        .await
        .unwrap();
    let generation = connection.skills_generation().unwrap();
    write(
        &workspace.repo.join(".agents/skills/watch-marker/SKILL.md"),
        "---\nname: watch-marker\ndescription: Synthetic watcher marker.\n---\n",
    );
    bound
        .run(async {
            while connection.skills_generation() == Some(generation) {
                let wake_at = time
                    .now()
                    .saturating_add_duration(Duration::from_millis(20));
                time.wait_until(Deadline::at(wake_at)).await;
            }
        })
        .await
        .expect("native skills/changed");
    assert!(connection.skills_generation().unwrap() > generation);
    refused(fresh.revalidate(limit, None).await, "stale");
    refused(
        WorkspaceDiscovery::discover(connection, root, limit).await,
        "list",
    );
}

async fn verify_cwd<'a>(
    workspace: &Workspace,
    connection: &'a RpcConnection,
    bound: &DeadlineBound,
    binding: WorkspaceBinding<'a>,
) -> WorkspaceDiscovery<'a> {
    let cwd = binding.cwd;
    let config = call(bound, connection, "config/read", json!({"cwd": cwd})).await;
    assert_eq!(&config["config"], binding.reviewed_config);
    assert_eq!(config["origins"]["model"]["name"]["type"], "sessionFlags");
    assert!(config["origins"].get("project_root_markers").is_none());
    let list = call(
        bound,
        connection,
        "skills/list",
        json!({"cwds": [cwd], "forceReload": true}),
    )
    .await;
    // The sole row has no short description, dependencies or interface.
    // The supported bundled-skill switch excludes even the seeded cache entry.
    assert_eq!(
        list,
        json!({"data": [{
            "cwd": cwd,
            "errors": [],
            "skills": [{
                "name": SKILL,
                "description": "Synthetic passive skill.",
                "path": workspace.skill.join("SKILL.md"),
                "scope": "repo",
                "enabled": true,
                "pluginId": null
            }]
        }]})
    );

    let limit = deadline(connection.services(), 15);
    let discovery = WorkspaceDiscovery::discover(connection, binding, limit)
        .await
        .unwrap();
    let thread = call(
        bound,
        connection,
        "thread/start",
        json!({
            "cwd": cwd,
            "runtimeWorkspaceRoots": [workspace.repo],
            "ephemeral": true
        }),
    )
    .await;
    assert_eq!(thread["thread"]["cliVersion"], VERSION_0179);
    assert_eq!(thread["thread"]["ephemeral"], true);
    assert_eq!(thread["thread"]["turns"], json!([]));
    assert_eq!(thread["model"], MODEL);
    assert_eq!(thread["approvalPolicy"], "never");
    // The legacy projection carries the materialized workspace root
    // explicitly when it differs from cwd.
    let writable_roots = if cwd == workspace.repo {
        json!([])
    } else {
        json!([workspace.repo])
    };
    assert_eq!(
        thread["sandbox"],
        json!({
            "type": "workspaceWrite",
            "writableRoots": writable_roots,
            "networkAccess": false,
            "excludeTmpdirEnvVar": true,
            "excludeSlashTmp": true
        })
    );
    discovery.revalidate(limit, Some(&thread)).await.unwrap();
    discovery
}

fn selected_skill<'a>(references: &'a [&'a Path]) -> SelectedSkill<'a> {
    SelectedSkill {
        name: SKILL,
        location: SkillLocation::SystemLink,
        references,
    }
}

async fn call(
    bound: &DeadlineBound,
    connection: &RpcConnection,
    method: &str,
    params: Value,
) -> Value {
    bound
        .run(connection.request(method, params))
        .await
        .expect("offline RPC deadline")
        .unwrap_or_else(|error| panic!("{method}: {error:?}"))
}

fn deadline(services: &HostServices, seconds: u64) -> Deadline {
    Deadline::at(
        services
            .time()
            .unwrap()
            .now()
            .saturating_add_duration(Duration::from_secs(seconds)),
    )
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn public_trusted_project_opens_pinned_native_checkout_without_a_turn() {
    use super::workspace_discovery::prepared_authoring::prepare_target;
    use crate::{CODEX_CLI_AXIS, CodexModelSelection, CodexSessionProfileInput};
    use swallowtail_core::{
        InterfaceVersionAxis, ModelId, ModelRouteId, ModelRouteRevision, ProviderApprovalPolicy,
    };
    use swallowtail_runtime::{EnvironmentRef, RequestId, SessionCleanupRequest, SessionOptions};

    let Some(artifact) = pinned_artifact(VERSION_0179, ARTIFACT_0179, DIGEST_0179) else {
        return;
    };
    let workspace = Workspace::new();
    let resource = WorkingResourceRef::new("fixture.repo").unwrap();
    let (builder, target) = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_working_resource(resource.clone(), &workspace.repo)
        .approve_environment(EnvironmentRef::new("fixture-isolated-stdio").unwrap(), [])
        .approve_installed_executable_launch(
            ExecutableRef::new("fixture.seatbelt").unwrap(),
            InterfaceVersionAxis::new(CODEX_CLI_AXIS).unwrap(),
            workspace.launch(&artifact),
        );
    let host = builder.build_services(ExecutionHostId::new("native-project-fixture").unwrap());
    let services = host.services();
    block_on(async {
        let integration = prepare_target(services, false, target, deadline(services, 20)).await;
        for approval in [
            ProviderApprovalPolicy::Never,
            ProviderApprovalPolicy::ConsumerMediated,
        ] {
            let request = CodexSessionProfileInput::new(
                RequestId::new(format!("native-project-{approval:?}")).unwrap(),
                CodexModelSelection::new(
                    ModelRouteId::new("fixture.native-project").unwrap(),
                    ModelRouteRevision::new("1").unwrap(),
                    ModelId::new(MODEL).unwrap(),
                ),
                resource.clone(),
                None,
                SessionOptions::default(),
            );
            let prepared = integration
                .prepare_trusted_project_session(request, approval)
                .unwrap();
            let session = prepared.open_session(services.clone()).await.unwrap();
            assert_eq!(
                session
                    .close(
                        SessionCleanupRequest::new(deadline(services, 10)),
                        services.clone()
                    )
                    .await,
                CleanupOutcome::Clean
            );
        }
    });
    assert!(!workspace.root.join("mcp.marker").exists());
}
