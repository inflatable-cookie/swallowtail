use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use swallowtail_testkit::ScratchDir;

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[path = "workspace_context/native.rs"]
mod native;

const SKILL: &str = "fixture-authoring";
const DESCRIPTOR: &str = "Synthetic authoring descriptor.";
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const UPDATED_DESCRIPTOR: &str = "Synthetic updated descriptor.";
const OTHER_DESCRIPTOR: &str = "Synthetic descriptor outside the canonical skill root.";
const GUIDANCE: &str = "Synthetic repository guidance.\n";
const REFERENCE: &str = "Synthetic reference content.\n";
const REPO_MODEL: &str = "fixture-repo-model";

struct Workspace {
    _scratch: ScratchDir,
    root: PathBuf,
    repo: PathBuf,
    nested: PathBuf,
    wrong: PathBuf,
    untrusted: PathBuf,
    home: PathBuf,
    codex_home: PathBuf,
    tmp: PathBuf,
    canonical: PathBuf,
    other: PathBuf,
    link: PathBuf,
}

impl Workspace {
    fn new() -> Self {
        let scratch = ScratchDir::new("codex-workspace-context");
        let root = scratch.path().canonicalize().unwrap();
        let repo = root.join("repo");
        let nested = repo.join("nested");
        let wrong = root.join("wrong");
        let untrusted = root.join("untrusted");
        let home = root.join("home");
        let codex_home = home.join(".codex");
        let tmp = root.join("tmp");
        let canonical = root.join("system/skills").join(SKILL);
        let other = root.join("other/skills").join(SKILL);
        let link = repo.join(".agents/skills").join(SKILL);

        for checkout in [&repo, &wrong, &untrusted] {
            write(&checkout.join(".git/HEAD"), "ref: refs/heads/fixture\n");
            fs::create_dir_all(checkout.join(".git/objects")).unwrap();
            fs::create_dir_all(checkout.join(".git/refs")).unwrap();
            write(&checkout.join("AGENTS.md"), GUIDANCE);
        }
        write(&nested.join("AGENTS.md"), "Synthetic shadowed guidance.\n");
        write(&nested.join("AGENTS.override.md"), GUIDANCE);
        fs::create_dir(&tmp).unwrap();
        let fixture = Self {
            _scratch: scratch,
            root,
            repo,
            nested,
            wrong,
            untrusted,
            home,
            codex_home,
            tmp,
            canonical,
            other,
            link,
        };
        fixture.write_configuration();
        write_skill(&fixture.canonical, DESCRIPTOR);
        write_skill(&fixture.other, OTHER_DESCRIPTOR);
        fs::create_dir_all(fixture.link.parent().unwrap()).unwrap();
        symlink(&fixture.canonical, &fixture.link).unwrap();
        fixture
    }

    fn write_configuration(&self) {
        let repo = json!(self.repo);
        let wrong = json!(self.wrong);
        let untrusted = json!(self.untrusted);
        write(
            &self.codex_home.join("config.toml"),
            &format!(
                r#"approval_policy = "never"
sandbox_mode = "workspace-write"
web_search = "disabled"
cli_auth_credentials_store = "file"
check_for_update_on_startup = false

[sandbox_workspace_write]
network_access = false
exclude_tmpdir_env_var = true
exclude_slash_tmp = true

[analytics]
enabled = false

[feedback]
enabled = false

[features]
hooks = false
plugins = false
apps = false
remote_plugin = false
api_key_model_discovery = false
shell_snapshot = false

[skills.bundled]
enabled = false

[projects.{repo}]
trust_level = "trusted"

[projects.{wrong}]
trust_level = "trusted"

[projects.{untrusted}]
trust_level = "untrusted"
"#
            ),
        );
        let mcp_marker = json!(self.root.join("mcp.marker"));
        write(
            &self.repo.join(".codex/config.toml"),
            &format!(
                r#"model = "{REPO_MODEL}"

[mcp_servers.fixture]
command = "/usr/bin/touch"
args = [{mcp_marker}]
enabled = false
"#
            ),
        );
        write(
            &self.untrusted.join(".codex/config.toml"),
            "model = \"fixture-untrusted-model\"\n",
        );
        write(
            &self.wrong.join(".codex/config.toml"),
            "model = \"fixture-other-model\"\n",
        );
        let hook_marker = self.root.join("hook.marker");
        let command = format!("/usr/bin/touch '{}'", hook_marker.display());
        write(
            &self.repo.join(".codex/hooks.json"),
            &json!({"hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": command}]}]}}).to_string(),
        );
    }

    fn escape_reference(&self) {
        let reference = self.canonical.join("reference.md");
        fs::remove_file(&reference).unwrap();
        symlink(self.other.join("reference.md"), &reference).unwrap();
    }

    fn retarget(&self, target: &Path) {
        fs::remove_file(&self.link).unwrap();
        symlink(target, &self.link).unwrap();
    }

    // Read the relative reference only after checking the exact leased fixture
    // identities. This simulates local resolution, without a Codex invocation.
    fn linked_reference(&self, cwd: &Path) -> Option<String> {
        if cwd.canonicalize().ok()? != self.repo {
            return None;
        }
        let doc = self.link.join("SKILL.md").canonicalize().ok()?;
        let reference = self.link.join("reference.md").canonicalize().ok()?;
        if doc != self.canonical.join("SKILL.md")
            || reference != self.canonical.join("reference.md")
            || !fs::read_to_string(doc).ok()?.contains("](reference.md)")
        {
            return None;
        }
        fs::read_to_string(reference).ok()
    }

    fn assert_no_effects(&self) {
        assert!(!self.root.join("hook.marker").exists());
        assert!(!self.root.join("mcp.marker").exists());
        assert!(!self.codex_home.join("auth.json").exists());
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn write_skill(directory: &Path, descriptor: &str) {
    write(
        &directory.join("SKILL.md"),
        &format!(
            "---\nname: {SKILL}\ndescription: {descriptor}\n---\nRead [the fixture reference](reference.md).\n"
        ),
    );
    write(&directory.join("reference.md"), REFERENCE);
}

fn discover(call: impl FnOnce(&str, Value) -> Value, cwds: &[&Path], force_reload: bool) -> Value {
    let result = call(
        "skills/list",
        json!({"cwds": cwds, "forceReload": force_reload}),
    );
    let entries = result["data"].as_array().expect("skills list entries");
    assert_eq!(entries.len(), cwds.len());
    for (entry, cwd) in entries.iter().zip(cwds) {
        assert_eq!(entry["cwd"], json!(cwd));
        assert_eq!(entry["errors"], json!([]));
    }
    result
}

fn skills_changed(frame: &Value) -> bool {
    if frame["method"] != "skills/changed" {
        return false;
    }
    assert!(frame.get("id").is_none());
    assert_eq!(frame["params"], json!({}));
    true
}

fn skill_row(result: &Value, index: usize) -> Option<&Value> {
    let rows = result["data"][index]["skills"]
        .as_array()
        .expect("skills array");
    let mut matching = rows.iter().filter(|row| row["name"] == SKILL);
    let row = matching.next();
    assert!(matching.next().is_none(), "duplicate fixture descriptor");
    row
}

#[test]
fn fake_app_server_workspace_discovery_and_local_reference_have_distinct_evidence() {
    let fixture = Workspace::new();
    // Scripted protocol replies can report descriptors. They cannot prove that
    // an upstream loader opened either the skill body or its relative reference.
    let list = discover(
        |method, params| {
            assert_eq!(method, "skills/list");
            assert_eq!(
                params,
                json!({"cwds": [fixture.repo, fixture.wrong], "forceReload": true})
            );
            json!({"data": [
                {"cwd": fixture.repo, "skills": [{
                    "name": SKILL, "description": DESCRIPTOR, "scope": "repo",
                    "path": fixture.canonical.join("SKILL.md"), "enabled": true
                }], "errors": []},
                {"cwd": fixture.wrong, "skills": [], "errors": []}
            ]})
        },
        &[&fixture.repo, &fixture.wrong],
        true,
    );
    let row = skill_row(&list, 0).unwrap();
    assert_eq!(row["description"], DESCRIPTOR);
    assert!(skill_row(&list, 1).is_none());
    assert!(skills_changed(
        &json!({"method": "skills/changed", "params": {}})
    ));
    assert_eq!(
        fixture.linked_reference(&fixture.repo).as_deref(),
        Some(REFERENCE)
    );
    assert_eq!(fixture.linked_reference(&fixture.wrong), None);

    let reference = fixture.canonical.join("reference.md");
    fixture.escape_reference();
    assert_eq!(fixture.linked_reference(&fixture.repo), None);
    fs::remove_file(&reference).unwrap();
    write(&reference, REFERENCE);
    fixture.retarget(&fixture.other);
    assert_eq!(fixture.linked_reference(&fixture.repo), None);
    fixture.retarget(&fixture.canonical);
    assert_eq!(
        fixture.linked_reference(&fixture.repo).as_deref(),
        Some(REFERENCE)
    );

    assert_eq!(
        fs::read_to_string(fixture.repo.join("AGENTS.md")).unwrap(),
        fs::read_to_string(fixture.nested.join("AGENTS.override.md")).unwrap()
    );
    assert!(fixture.home.is_dir());
    assert!(fixture.tmp.is_dir());
    fixture.assert_no_effects();
}
