use super::check_startup;
use super::gateway::Gateway;
use crate::driver::{OnInterrupt, race_with_wait};
use crate::failure::{failure, with_cleanup_failure};
use crate::http_v2::interrupted;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use swallowtail_host_local::{LocalExecutableLaunch, LocalProcessHost, LocalProcessLimits};
#[cfg(unix)]
use swallowtail_runtime::DurableStoreService as _;
use swallowtail_runtime::{
    Deadline, DiscoveryCancellation, DurableStoreIdentity, EnvironmentRef, ExecutableRef,
    HostServices, ProcessHandle, ProcessOutputStream, ProcessRequest, ProcessService,
    RuntimeFailure, ScopeId, WorkingResourceRef,
};
use swallowtail_transport_http::{HttpRequest, HttpTransport, Method, SecretHeader};
use zeroize::Zeroizing;

pub(super) struct ArtifactPin {
    pub(super) version: &'static str,
    bytes: u64,
    sha256: &'static str,
}

static ARTIFACT_PINS: [ArtifactPin; 2] = [
    ArtifactPin {
        version: crate::selection::OPENCODE_BASELINE_VERSION,
        bytes: 235_846_720,
        sha256: "946d56e33f6887931a8b4a77169084ac9efe8da5865d3f4f5b71cfb9f38d726d",
    },
    ArtifactPin {
        version: crate::selection::OPENCODE_LATEST_QUALIFIED_VERSION,
        bytes: 236_864_512,
        sha256: "d70e06a81dd8649f8b7fec89a3064d1f4690b05f356b10df7f0beec3ce6a250f",
    },
];

impl ArtifactPin {
    /// The baseline pin, for startup tests that stop before the artifact is read.
    #[cfg(test)]
    pub(super) fn baseline() -> &'static Self {
        &ARTIFACT_PINS[0]
    }

    #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
    pub(super) fn fake_artifact(path: &Path) -> std::io::Result<&'static Self> {
        const SCRIPT: &[u8] = include_bytes!("../../tests/fixtures/opencode-fake-launch.sh");
        static PIN: ArtifactPin = ArtifactPin {
            version: crate::selection::OPENCODE_BASELINE_VERSION,
            bytes: SCRIPT.len() as u64,
            sha256: "69dc63db30c0b16985e2d4de0689d58277f2eabd32d1264d1b0e923bad60c521",
        };
        fs::write(path, SCRIPT)?;
        Ok(&PIN)
    }

    pub(super) fn identify(path: &Path) -> Result<&'static Self, RuntimeFailure> {
        let size = fs::metadata(path).map_err(|_| artifact_rejected())?.len();
        let pin = ARTIFACT_PINS
            .iter()
            .find(|pin| pin.bytes == size)
            .ok_or_else(artifact_rejected)?;
        pin.verify(path, std::io::sink())?;
        Ok(pin)
    }

    fn verify(&self, path: &Path, mut output: impl Write) -> Result<(), RuntimeFailure> {
        let source = File::open(path).map_err(|_| artifact_rejected())?;
        let metadata = source.metadata().map_err(|_| artifact_rejected())?;
        if !metadata.is_file() || metadata.len() != self.bytes {
            return Err(artifact_rejected());
        }
        let mut input = source.take(self.bytes + 1);
        let mut digest = Sha256::new();
        let mut buffer = vec![0; 1024 * 1024];
        loop {
            let count = input.read(&mut buffer).map_err(|_| artifact_rejected())?;
            if count == 0 {
                break;
            }
            let chunk = &buffer[..count];
            digest.update(chunk);
            output.write_all(chunk).map_err(|_| artifact_rejected())?;
        }
        if hex::encode(digest.finalize()) != self.sha256 {
            return Err(artifact_rejected());
        }
        Ok(())
    }
}

#[derive(Clone)]
pub(crate) struct ControlEndpoint {
    pub(crate) url: String,
    pub(crate) auth: Option<SecretHeader>,
}

impl ControlEndpoint {
    pub(crate) fn request(&self, request: HttpRequest) -> HttpRequest {
        match &self.auth {
            Some(auth) => request.with_secret_header(auth.clone()),
            None => request,
        }
    }
}

pub(super) struct LaunchInput<'a> {
    pub(super) artifact: &'a Path,
    pub(super) artifact_pin: &'static ArtifactPin,
    pub(super) scratch_root: &'a Path,
    pub(super) durable: Option<&'a DurableHome>,
    pub(super) directory: &'a str,
    pub(super) model_id: &'a str,
    pub(super) provider_id: &'a str,
    pub(super) upstream_endpoint: String,
    pub(super) upstream_auth: SecretHeader,
    pub(super) image: bool,
    pub(super) allow_write: bool,
    pub(super) scope: ScopeId,
    pub(super) deadline: Deadline,
    pub(super) cancellation: &'a DiscoveryCancellation,
}

pub(super) struct DurableHome {
    pub(super) root: PathBuf,
    pub(super) identity: DurableStoreIdentity,
}

pub(super) struct OwnedServer {
    pub(super) gateway: Gateway,
    process: Option<Box<dyn ProcessHandle>>,
    root: LaunchRoot,
}

impl OwnedServer {
    pub(super) async fn launch(
        input: LaunchInput<'_>,
        services: &HostServices,
    ) -> Result<(Self, ControlEndpoint), RuntimeFailure> {
        let clock = services.time().ok_or_else(refusal)?;
        check_startup(input.cancellation, input.deadline, clock.as_ref())?;
        let root = LaunchRoot::new(input.scratch_root)?;
        let prepared = (|| {
            let home = root.0.join("home");
            let scratch = root.0.join("tmp");
            if input.durable.is_none() {
                fs::create_dir(&home).map_err(|_| refusal())?;
            }
            fs::create_dir(&scratch).map_err(|_| refusal())?;
            let executable = root.capture(input.artifact, input.artifact_pin)?;
            let gateway_token = token()?;
            let password = token()?;
            check_startup(input.cancellation, input.deadline, clock.as_ref())?;
            let gateway = Gateway::start(
                input.upstream_endpoint.clone(),
                input.upstream_auth.clone(),
                input.model_id.to_owned(),
                gateway_token.clone(),
                services.clone(),
                input.scope.clone(),
            )?;
            Ok((executable, gateway_token, password, gateway))
        })();
        let (executable, gateway_token, password, gateway) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return Err(root.record_removal(Some(error)).unwrap_or_else(refusal)),
        };
        let mut server = Self {
            gateway,
            process: None,
            root,
        };
        let result = async {
            let (host, request) =
                server.process_request(&input, executable, &gateway_token, &password)?;
            check_startup(input.cancellation, input.deadline, clock.as_ref())?;
            let process = match input.durable {
                #[cfg(unix)]
                Some(home) => host
                    .launch(input.scope.clone(), home.identity.clone(), request)
                    .await
                    .map_err(RuntimeFailure::from)?,
                #[cfg(not(unix))]
                Some(_) => return Err(refusal()),
                None => host.start(input.scope.clone(), request).await?,
            };
            let readiness_abort = AtomicBool::new(false);
            let race = race_with_wait(
                read_control_endpoint(process.as_ref(), &password),
                Some(input.cancellation.wait_requested()),
                Some(clock.wait_until(input.deadline)),
                &readiness_abort,
                OnInterrupt::Abandon,
            )
            .await;
            server.process = Some(process);
            match race.interrupt {
                Some(cause) => Err(interrupted(cause)),
                None => race.value.unwrap_or_else(|| Err(refusal())),
            }
        }
        .await;
        match result {
            Ok(endpoint) => Ok((server, endpoint)),
            Err(error) => Err(server.close_after_failed_open(error).await),
        }
    }

    fn process_request(
        &self,
        input: &LaunchInput<'_>,
        executable: PathBuf,
        gateway_token: &str,
        password: &str,
    ) -> Result<(LocalProcessHost, ProcessRequest), RuntimeFailure> {
        let root = &self.root;
        let home = root.0.join("home");
        let scratch = root.0.join("tmp");
        let config = config(input, self.gateway.port(), gateway_token);
        let profile = profile(
            &root.0,
            input.directory,
            self.gateway.port(),
            input.allow_write,
            input.durable.is_some(),
        )?;
        let exe_ref = ExecutableRef::new("opencode-owned-seatbelt").map_err(|_| refusal())?;
        let env_ref = EnvironmentRef::new("opencode-owned-environment").map_err(|_| refusal())?;
        let cwd_ref = WorkingResourceRef::new("opencode-owned-directory").map_err(|_| refusal())?;
        let launch = if input.durable.is_some() {
            // The store service supplies HOME after acquiring custody. Expand
            // that host value as one argument and replace the root process.
            LocalExecutableLaunch::new("/bin/sh").with_prefix_arguments([
                "-c".into(),
                r#"exec /usr/bin/sandbox-exec -D "store-home=$HOME" -p "$@""#.into(),
                "opencode-owned".into(),
                profile.into(),
                executable.into_os_string(),
            ])
        } else {
            LocalExecutableLaunch::new("/usr/bin/sandbox-exec").with_prefix_arguments([
                "-p".into(),
                profile.into(),
                executable.into_os_string(),
            ])
        };
        let mut environment = vec![
            ("TMPDIR".into(), scratch.into_os_string()),
            ("PATH".into(), "/usr/bin:/bin".into()),
            ("OPENCODE_CONFIG_CONTENT".into(), config.to_string().into()),
            ("OPENCODE_CONFIG_PROJECT_DISABLE".into(), "1".into()),
            ("OPENCODE_DISABLE_CLAUDE_CODE".into(), "1".into()),
            ("OPENCODE_DISABLE_AUTOUPDATE".into(), "1".into()),
            ("OPENCODE_DISABLE_MODELS_FETCH".into(), "1".into()),
            ("OPENCODE_SERVER_PASSWORD".into(), password.into()),
        ];
        if input.durable.is_some() {
            // Keep global configuration per launch even when HOME retains session data.
            environment.push((
                "XDG_CONFIG_HOME".into(),
                root.0.join("config").into_os_string(),
            ));
        } else {
            environment.push(("HOME".into(), home.into_os_string()));
        }
        let host = LocalProcessHost::builder(LocalProcessLimits::default())
            .approve_executable_launch(exe_ref.clone(), launch)
            .approve_environment(env_ref.clone(), environment)
            .approve_working_resource(cwd_ref.clone(), input.directory);
        #[cfg(unix)]
        let host = if let Some(home) = input.durable {
            host.approve_durable_store(
                home.identity.instance().clone(),
                &home.root,
                exe_ref.clone(),
            )
            .map_err(|_| swallowtail_runtime::DurableStoreError::StorageUnavailable)?
        } else {
            host
        };
        let request = ProcessRequest::new(exe_ref)
            .with_arguments(["serve", "--hostname", "127.0.0.1", "--port", "0"].map(str::to_owned))
            .with_environment([env_ref])
            .with_working_resource(cwd_ref);
        Ok((host.build(), request))
    }

    pub(super) async fn close(&mut self) -> Result<(), RuntimeFailure> {
        self.cleanup(None).await.map_or(Ok(()), Err)
    }

    pub(super) async fn close_after_failed_open(
        &mut self,
        error: RuntimeFailure,
    ) -> RuntimeFailure {
        self.cleanup(Some(error)).await.unwrap_or_else(refusal)
    }

    async fn cleanup(&mut self, mut failure: Option<RuntimeFailure>) -> Option<RuntimeFailure> {
        failure = record_cleanup(failure, "gateway join", self.gateway.close().await);
        if let Some(process) = self.process.take() {
            failure = record_cleanup(
                failure,
                "server stop",
                process.force_stop().await.map(|_| ()),
            );
            failure = record_cleanup(failure, "server join", process.wait().await.map(|_| ()));
        }
        self.root.record_removal(failure)
    }
}

fn record_cleanup(
    failure: Option<RuntimeFailure>,
    action: &str,
    result: Result<(), RuntimeFailure>,
) -> Option<RuntimeFailure> {
    match (failure, result) {
        (Some(error), Err(cleanup)) => Some(with_cleanup_failure(
            error,
            action,
            Some(cleanup.diagnostic()),
        )),
        (None, Err(cleanup)) => Some(cleanup),
        (failure, Ok(())) => failure,
    }
}

async fn read_control_endpoint(
    process: &dyn ProcessHandle,
    password: &str,
) -> Result<ControlEndpoint, RuntimeFailure> {
    let mut output = Vec::new();
    while let Some(chunk) = process.read_output().await? {
        if chunk.stream() != ProcessOutputStream::Stdout {
            continue;
        }
        output.extend_from_slice(chunk.bytes());
        if output.len() > 4096 {
            return Err(refusal());
        }
        if let Some(line_end) = output.iter().rposition(|byte| *byte == b'\n') {
            for line in output[..line_end].split(|byte| *byte == b'\n') {
                if let Some(value) = line.strip_prefix(b"server listening on http://127.0.0.1:") {
                    let port = std::str::from_utf8(value)
                        .ok()
                        .and_then(|raw| raw.trim_end().parse::<u16>().ok())
                        .filter(|port| *port != 0)
                        .ok_or_else(refusal)?;
                    let auth = SecretHeader::new(
                        "authorization",
                        format!("Basic {}", STANDARD.encode(format!("opencode:{password}"))),
                    )
                    .map_err(|_| refusal())?;
                    return Ok(ControlEndpoint {
                        url: format!("http://127.0.0.1:{port}"),
                        auth: Some(auth),
                    });
                }
            }
            output.drain(..=line_end);
        }
    }
    Err(failure(
        "swallowtail.opencode.managed.readiness_missing",
        "OpenCode managed process exited without its loopback endpoint",
    ))
}

pub(super) async fn verify_config(
    endpoint: &ControlEndpoint,
    directory: &str,
    scope: ScopeId,
    services: &HostServices,
    cancel: Arc<AtomicBool>,
) -> Result<(), RuntimeFailure> {
    let get = |path| {
        endpoint.request(
            HttpRequest::new(Method::Get, path).with_query("location[directory]", directory),
        )
    };
    let transport = HttpTransport::new();
    let time = services.time().ok_or_else(refusal)?;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(refusal());
        }
        let response = transport
            .execute(
                scope.clone(),
                &endpoint.url,
                get("/api/plugin"),
                services,
                Arc::clone(&cancel),
            )
            .await
            .map_err(|_| refusal())?;
        let plugins: Value = serde_json::from_slice(&response.body).map_err(|_| refusal())?;
        if response.status != 200 {
            return Err(refusal());
        }
        if plugins
            .get("data")
            .and_then(Value::as_array)
            .is_some_and(|plugins| !plugins.is_empty())
        {
            break;
        }
        let deadline = Deadline::at(
            time.now()
                .saturating_add_duration(Duration::from_millis(25)),
        );
        time.wait_until(deadline).await;
    }
    let response = transport
        .execute(
            scope.clone(),
            &endpoint.url,
            get("/api/config"),
            services,
            Arc::clone(&cancel),
        )
        .await
        .map_err(|_| refusal())?;
    let rows: Vec<Value> = serde_json::from_slice(&response.body).map_err(|_| refusal())?;
    let document = rows
        .iter()
        .filter(|row| row.get("type").and_then(Value::as_str) == Some("document"))
        .collect::<Vec<_>>();
    if response.status != 200
        || rows.len() != 2
        || document.len() != 1
        || document[0].get("path").is_some()
        || document[0]
            .pointer("/info/agents/title/disabled")
            .and_then(Value::as_bool)
            != Some(true)
    {
        return Err(failure(
            "swallowtail.opencode.managed.config_rejected",
            "OpenCode effective configuration did not match the owned launch",
        ));
    }
    let response = transport
        .execute(scope, &endpoint.url, get("/api/agent"), services, cancel)
        .await
        .map_err(|_| refusal())?;
    let agents: Value = serde_json::from_slice(&response.body).map_err(|_| refusal())?;
    if response.status != 200
        || agents
            .get("data")
            .and_then(Value::as_array)
            .is_none_or(|agents| {
                agents.is_empty()
                    || agents
                        .iter()
                        .any(|agent| agent.get("id").and_then(Value::as_str) == Some("title"))
            })
    {
        return Err(failure(
            "swallowtail.opencode.managed.title_not_suppressed",
            "OpenCode effective agent inventory did not confirm title suppression",
        ));
    }
    Ok(())
}

fn config(input: &LaunchInput<'_>, port: u16, token: &str) -> Value {
    let model = format!("{}/{}", input.provider_id, input.model_id);
    let media = if input.image {
        json!(["text", "image"])
    } else {
        json!(["text"])
    };
    json!({
        "model": model,
        "agents": {"title": {"disabled": true}},
        "compaction": {"auto": false},
        "providers": {
            input.provider_id: {
                "name": input.provider_id,
                "package": "@opencode/ai/providers/openai-compatible",
                "settings": {
                    "baseURL": format!("http://127.0.0.1:{port}/v1"),
                    "apiKey": token,
                    "transport": "http"
                },
                "models": {
                    input.model_id: {
                        "modelID": input.model_id,
                        "capabilities": {"tools": true, "input": media, "output": ["text"]},
                        "limit": {"context": 32768, "output": 8192}
                    }
                }
            }
        }
    })
}

fn profile(
    root: &Path,
    directory: &str,
    port: u16,
    allow_write: bool,
    durable: bool,
) -> Result<String, RuntimeFailure> {
    let root = root.to_str().ok_or_else(refusal)?;
    // JSON's quoted, escaped string subset is also a Seatbelt string literal
    // for the paths admitted by the local launch.
    let quote = |path: &str| {
        if path.chars().any(char::is_control) {
            return Err(refusal());
        }
        serde_json::to_string(path).map_err(|_| refusal())
    };
    let root = quote(root)?;
    let write = if allow_write {
        format!("(allow file-write* (subpath {}))", quote(directory)?)
    } else {
        String::new()
    };
    let store_write = if durable {
        r#"(allow file-write* (subpath (param "store-home")))"#
    } else {
        ""
    };
    Ok(format!(
        r#"(version 1)
(allow default)
(deny network*)
(deny process-fork)
(deny mach-lookup)
(deny file-read* (subpath "/Library/Application Support/opencode") (subpath "/Library/Managed Preferences"))
(deny file-write*)
(allow file-write* (subpath {root}))
{store_write}
{write}
(allow network-bind (local ip "localhost:*"))
(allow network-inbound (local ip "localhost:*"))
(allow network-outbound (remote tcp4 "localhost:{port}"))"#
    ))
}

struct LaunchRoot(PathBuf);

impl LaunchRoot {
    fn new(base: &Path) -> Result<Self, RuntimeFailure> {
        let root = base
            .canonicalize()
            .map_err(|_| refusal())?
            .join(format!("opencode-{}", token()?.as_str()));
        let mut builder = DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&root).map_err(|_| refusal())?;
        Ok(Self(root))
    }

    fn capture(&self, artifact: &Path, pin: &ArtifactPin) -> Result<PathBuf, RuntimeFailure> {
        let target = self.0.join("opencode");
        let output = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&target)
            .map_err(|_| artifact_rejected())?;
        pin.verify(artifact, &output)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            output
                .set_permissions(fs::Permissions::from_mode(0o500))
                .map_err(|_| artifact_rejected())?;
        }
        Ok(target)
    }

    fn record_removal(&self, failure: Option<RuntimeFailure>) -> Option<RuntimeFailure> {
        let result = match fs::remove_dir_all(&self.0) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(crate::failure::failure(
                "swallowtail.opencode.managed.launch_root_cleanup_failed",
                "OpenCode managed launch directory could not be removed",
            )),
        };
        record_cleanup(failure, "launch-directory removal", result)
    }
}

impl Drop for LaunchRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn token() -> Result<Zeroizing<String>, RuntimeFailure> {
    let mut value = Zeroizing::new([0; 24]);
    getrandom::fill(value.as_mut()).map_err(|_| refusal())?;
    Ok(Zeroizing::new(
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(value.as_ref()),
    ))
}

fn refusal() -> RuntimeFailure {
    failure(
        "swallowtail.opencode.managed.launch_refused",
        "OpenCode managed launch evidence could not be verified",
    )
}

fn artifact_rejected() -> RuntimeFailure {
    failure(
        "swallowtail.opencode.managed.artifact_rejected",
        "OpenCode executable did not match the exact qualified artifact",
    )
}

#[cfg(test)]
pub(crate) fn prove_gateway_egress(root: &Path) {
    use std::net::TcpListener;
    use std::process::Command;

    let gateway = TcpListener::bind("127.0.0.1:0").unwrap();
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    let allowed_port = gateway.local_addr().unwrap().port();
    let blocked_port = other.local_addr().unwrap().port();
    let profile = profile(root, root.to_str().unwrap(), allowed_port, false, false).unwrap();
    let connect = |port: u16| {
        Command::new("/usr/bin/sandbox-exec")
            .args(["-p", &profile, "/usr/bin/nc", "-G", "1", "-z", "127.0.0.1"])
            .arg(port.to_string())
            .env_clear()
            .output()
            .unwrap()
    };
    assert!(connect(allowed_port).status.success());
    assert!(!connect(blocked_port).status.success());
    other.set_nonblocking(true).unwrap();
    assert_eq!(
        other.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
