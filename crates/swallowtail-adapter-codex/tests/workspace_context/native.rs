use super::{
    DESCRIPTOR, OTHER_DESCRIPTOR, REPO_MODEL, SKILL, UPDATED_DESCRIPTOR, Workspace, discover,
    skill_row, skills_changed, write, write_skill,
};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const RPC_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_FRAME_BYTES: u64 = 256 * 1024;

#[path = "offline.rs"]
mod offline;
use offline::{
    ARTIFACT_0179, DIGEST_0179, SANDBOX_EXEC, VERSION_0179, guarded_arguments,
    isolated_environment, pinned_artifact,
};

#[test]
fn native_workspace_context_on_codex_0_179_0() {
    run_pinned_probe(VERSION_0179, ARTIFACT_0179, DIGEST_0179);
}

#[test]
fn native_workspace_context_on_codex_0_174_0() {
    run_pinned_probe(
        "0.174.0",
        "SWALLOWTAIL_CODEX_WORKSPACE_0174",
        "5a636cfee64f3f39399a37ba9808fdeb737c6d90c5534dfa90deab7b8b9126c7",
    );
}

fn run_pinned_probe(version: &str, variable: &str, digest: &str) {
    let Some(artifact) = pinned_artifact(version, variable, digest) else {
        return;
    };
    prove_workspace_context(version, &artifact);
    eprintln!("Pinned Codex {version} workspace context observed offline.");
}

fn prove_workspace_context(version: &str, artifact: &Path) {
    let fixture = Workspace::new();
    let mut server = NativeServer::start(&fixture, artifact);
    let hello = server.call(
        "initialize",
        json!({
            "clientInfo": {"name": "offline-workspace-fixture", "version": "1"},
            "capabilities": {"experimentalApi": true}
        }),
    );
    assert_eq!(hello["codexHome"], json!(fixture.codex_home));
    assert!(
        hello["userAgent"]
            .as_str()
            .unwrap()
            .contains(&format!("/{version} "))
    );
    server.send(&json!({"method": "initialized"}));

    let roots = [
        fixture.repo.as_path(),
        fixture.nested.as_path(),
        fixture.wrong.as_path(),
    ];
    let initial = discover(|method, params| server.call(method, params), &roots, true);
    for index in 0..2 {
        assert_descriptor(
            skill_row(&initial, index).expect("linked repo skill"),
            &fixture.canonical,
            DESCRIPTOR,
        );
    }
    assert!(skill_row(&initial, 2).is_none());

    let trusted = server.call("config/read", json!({"cwd": fixture.repo}));
    assert_eq!(trusted["config"]["model"], REPO_MODEL);
    assert_eq!(trusted["config"]["features"]["hooks"], false);
    assert_eq!(
        trusted["config"]["mcp_servers"]["fixture"]["enabled"],
        false
    );
    assert_eq!(trusted["config"]["cli_auth_credentials_store"], "file");
    assert_eq!(trusted["config"]["web_search"], "disabled");
    let wrong = server.call("config/read", json!({"cwd": fixture.wrong}));
    assert_eq!(wrong["config"]["model"], "fixture-other-model");
    let untrusted = server.call("config/read", json!({"cwd": fixture.untrusted}));
    assert!(untrusted["config"]["model"].is_null());
    assert_eq!(untrusted["config"]["mcp_servers"], json!({}));

    let repo_doc = fixture.repo.join("AGENTS.md");
    let nested_doc = fixture.nested.join("AGENTS.override.md");
    assert_thread_sources(&mut server, &fixture.repo, &[&repo_doc], version);
    assert_thread_sources(
        &mut server,
        &fixture.nested,
        &[&repo_doc, &nested_doc],
        version,
    );
    assert_thread_sources(
        &mut server,
        &fixture.wrong,
        &[&fixture.wrong.join("AGENTS.md")],
        version,
    );
    assert_thread_sources(&mut server, &fixture.untrusted, &[], version);
    assert_eq!(
        fixture.linked_reference(&fixture.repo).as_deref(),
        Some(super::REFERENCE)
    );

    // Only the descriptor changes outside the repo. The project-local marker
    // gives the watcher a watched-root event with a distinct discovery result.
    write_skill(&fixture.canonical, UPDATED_DESCRIPTOR);
    let watcher_doc = fixture.repo.join(".agents/skills/watch-marker/SKILL.md");
    write(
        &watcher_doc,
        "---\nname: watch-marker\ndescription: Synthetic watcher marker.\n---\n",
    );
    server.wait_for_skills_change();
    let refreshed = discover(
        |method, params| server.call(method, params),
        &[&fixture.repo],
        true,
    );
    assert!(
        refreshed["data"][0]["skills"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| { row["name"] == "watch-marker" && row["path"] == json!(watcher_doc) })
    );
    assert_descriptor(
        skill_row(&refreshed, 0).expect("refreshed repo skill"),
        &fixture.canonical,
        UPDATED_DESCRIPTOR,
    );

    fixture.escape_reference();
    let escaped = discover(
        |method, params| server.call(method, params),
        &[&fixture.repo],
        true,
    );
    assert_descriptor(
        skill_row(&escaped, 0).expect("metadata survives an escaped relative reference"),
        &fixture.canonical,
        UPDATED_DESCRIPTOR,
    );
    assert!(fixture.linked_reference(&fixture.repo).is_none());

    // This sample stays within test scratch. Repo scope in Codex's reply
    // supplies provenance, while the fixture's selected target has changed.
    fixture.retarget(&fixture.other);
    let retargeted = discover(
        |method, params| server.call(method, params),
        &[&fixture.repo],
        true,
    );
    assert_descriptor(
        skill_row(&retargeted, 0).expect("retargeted repo skill"),
        &fixture.other,
        OTHER_DESCRIPTOR,
    );
    assert!(fixture.linked_reference(&fixture.repo).is_none());
    server.close();
    fixture.assert_no_effects();
}

fn assert_descriptor(row: &Value, directory: &Path, description: &str) {
    assert_eq!(row["name"], SKILL);
    assert_eq!(row["scope"], "repo");
    assert_eq!(row["enabled"], true);
    assert_eq!(row["description"], description);
    assert_eq!(row["path"], json!(directory.join("SKILL.md")));
}

fn assert_thread_sources(server: &mut NativeServer, cwd: &Path, sources: &[&Path], version: &str) {
    let thread = server.call(
        "thread/start",
        json!({
            "cwd": cwd,
            "runtimeWorkspaceRoots": [cwd],
            "approvalPolicy": "never",
            "sandbox": "workspace-write",
            "ephemeral": true
        }),
    );
    assert_eq!(thread["thread"]["cliVersion"], version);
    assert_eq!(thread["thread"]["ephemeral"], true);
    assert_eq!(thread["thread"]["turns"], json!([]));
    assert_eq!(thread["cwd"], json!(cwd));
    assert_eq!(thread["instructionSources"], json!(sources));
    assert_eq!(thread["runtimeWorkspaceRoots"], json!([cwd]));
    assert_eq!(thread["approvalPolicy"], "never");
    assert_eq!(
        thread["sandbox"],
        json!({
            "type": "workspaceWrite",
            "writableRoots": [],
            "networkAccess": false,
            "excludeTmpdirEnvVar": true,
            "excludeSlashTmp": true
        })
    );
}

struct NativeServer {
    child: Child,
    input: Option<ChildStdin>,
    frames: Receiver<Result<Value, String>>,
    reader: Option<JoinHandle<()>>,
    next_id: usize,
}

impl NativeServer {
    fn start(fixture: &Workspace, artifact: &Path) -> Self {
        let mut child = Command::new(SANDBOX_EXEC)
            .args(guarded_arguments(&fixture.root, artifact))
            .args(["app-server", "--listen", "stdio://"])
            .current_dir(&fixture.repo)
            .env_clear()
            .envs(isolated_environment(
                &fixture.home,
                &fixture.codex_home,
                &fixture.tmp,
            ))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("launch pinned app-server inside test guard");

        let input = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, frames) = mpsc::channel();
        let reader = thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = Vec::new();
                let frame = match reader
                    .by_ref()
                    .take(MAX_FRAME_BYTES)
                    .read_until(b'\n', &mut line)
                {
                    Ok(0) => break,
                    Ok(_) if line.ends_with(b"\n") => serde_json::from_slice(&line)
                        .map_err(|err| format!("decode native frame: {err}")),
                    Ok(_) => Err("unterminated or oversized native frame".into()),
                    Err(err) => Err(format!("read native frame: {err}")),
                };
                let failed = frame.is_err();
                if sender.send(frame).is_err() || failed {
                    break;
                }
            }
        });
        Self {
            child,
            input: Some(input),
            frames,
            reader: Some(reader),
            next_id: 0,
        }
    }

    fn send(&mut self, frame: &Value) {
        let input = self.input.as_mut().expect("app-server stdin");
        serde_json::to_writer(&mut *input, frame).expect("write native frame");
        input.write_all(b"\n").expect("finish native frame");
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        assert!(matches!(
            method,
            "initialize" | "skills/list" | "config/read" | "thread/start"
        ));
        self.next_id += 1;
        self.send(&json!({"id": self.next_id, "method": method, "params": params}));
        let deadline = Instant::now() + RPC_TIMEOUT;
        loop {
            let frame = self.receive(deadline, method);
            if frame.get("id").is_some() {
                assert!(frame.get("method").is_none(), "unexpected server request");
                assert_eq!(frame["id"], self.next_id);
                return frame
                    .get("result")
                    .unwrap_or_else(|| panic!("{method}: {}", frame["error"]))
                    .clone();
            }
        }
    }

    fn wait_for_skills_change(&self) {
        let deadline = Instant::now() + RPC_TIMEOUT;
        loop {
            let frame = self.receive(deadline, "skills/changed");
            assert!(frame.get("id").is_none(), "unexpected server request");
            if skills_changed(&frame) {
                return;
            }
        }
    }

    fn receive(&self, deadline: Instant, expected: &str) -> Value {
        self.frames
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|err| panic!("wait for {expected}: {err}"))
            .unwrap_or_else(|err| panic!("wait for {expected}: {err}"))
    }

    fn close(mut self) {
        drop(self.input.take());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.try_wait().expect("await app-server exit") {
                assert!(status.success(), "app-server shutdown: {status}");
                return;
            }
            assert!(Instant::now() < deadline, "app-server did not exit on EOF");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for NativeServer {
    fn drop(&mut self) {
        drop(self.input.take());
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(reader) = self.reader.take() {
            reader.join().expect("join offline app-server reader");
        }
    }
}
