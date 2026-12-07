use crate::{EndpointDescriptor, EndpointPreset, PreparationInput, PreparedChat, PreparedRun};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::num::NonZeroU64;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use swallowtail_core::{
    AccessProfile, AccessProfileId, AccessStatus, ConfiguredInstanceId, CredentialMechanism,
    CredentialState, EndpointAudience, EndpointAuthorization, EntitlementMetering,
    EntitlementState, ExecutionHostId, InstanceRevision, InstanceTargetRef, ModelId, ModelRoute,
    ModelRouteId, ModelRouteRevision, RuntimeReadiness, SafeDiagnostic, SupportAuthority,
};
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    BlockingJob, BlockingWorkService, BoxFuture, CleanupOutcome, CredentialLease, CredentialRef,
    CredentialService, Deadline, EndpointRef, HostServices, OperationContent, OperationPolicy,
    PreparedAccessEvidence, RequestId, RuntimeFailure, ScopeId, SecretLease, StructuredRunRequest,
};

const FIXTURE_KEY: &str = "fixture-only-bearer-key";
const SOCKET_BOUND: Duration = Duration::from_secs(7);

#[derive(Clone, Copy)]
pub struct Facade {
    pub preset: EndpointPreset,
    pub model: &'static str,
    pub output: &'static str,
    pub catalogue: Option<&'static str>,
    pub hosted: Option<HostedFacade>,
    api_path: &'static str,
    output_limit_field: &'static str,
    stream: &'static str,
}

#[derive(Clone, Copy)]
pub struct HostedFacade {
    pub base: &'static str,
    pub audience: &'static str,
}

impl Facade {
    pub const OLLAMA: Self = Self {
        preset: EndpointPreset::Ollama,
        model: "fixture-ollama:latest",
        output: "Ollama fixture",
        catalogue: Some(include_str!("../fixtures/ollama-models.json")),
        hosted: None,
        api_path: "/v1",
        output_limit_field: "max_tokens",
        stream: include_str!("../fixtures/ollama-chat.sse"),
    };

    pub const LLAMA: Self = Self {
        preset: EndpointPreset::LlamaCpp,
        model: "swallowtail-fixture-stories260k",
        output: "Fixture output",
        catalogue: Some(include_str!("../fixtures/llama-models.json")),
        hosted: None,
        api_path: "/v1",
        output_limit_field: "max_tokens",
        stream: include_str!("../fixtures/llama-chat.sse"),
    };

    pub const KIMI: Self = Self {
        preset: EndpointPreset::KimiPlatform,
        model: "kimi-k3",
        output: "Kimi fixture",
        catalogue: Some(include_str!("../fixtures/kimi-models.json")),
        hosted: Some(HostedFacade {
            base: "https://api.moonshot.ai/v1",
            audience: "api.moonshot.ai",
        }),
        api_path: "/v1",
        output_limit_field: "max_completion_tokens",
        stream: include_str!("../fixtures/kimi-chat.sse"),
    };

    pub const ALIBABA: Self = Self {
        preset: EndpointPreset::AlibabaModelStudio,
        model: "qwen-fixture",
        output: "Alibaba fixture",
        catalogue: None,
        hosted: Some(HostedFacade {
            base: "https://llm-fixture.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1",
            audience: "llm-fixture.ap-southeast-1.maas.aliyuncs.com",
        }),
        api_path: "/compatible-mode/v1",
        output_limit_field: "max_tokens",
        stream: include_str!("../fixtures/alibaba-chat.sse"),
    };
}

pub enum Reply {
    Catalogue,
    Complete,
    WaitForCancel,
    MismatchedModel,
    Disconnect,
}

pub struct FakeServer {
    pub base: String,
    pub address: SocketAddr,
    worker: Option<JoinHandle<()>>,
}

impl FakeServer {
    pub fn start(facade: Facade, replies: Vec<Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let base = format!("http://{address}{}", facade.api_path);
        listener.set_nonblocking(true).unwrap();
        let worker = thread::spawn(move || {
            for reply in replies {
                let mut stream = accept(&listener);
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(SOCKET_BOUND)).unwrap();
                stream.set_write_timeout(Some(SOCKET_BOUND)).unwrap();
                verify_request(&mut stream, facade, &reply);
                send(&mut stream, facade, reply);
            }
        });
        Self {
            base,
            address,
            worker: Some(worker),
        }
    }

    pub fn finish(mut self) {
        self.worker
            .take()
            .unwrap()
            .join()
            .expect("every expected request completed and socket closed");
    }
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn accept(listener: &TcpListener) -> TcpStream {
    let until = Instant::now() + SOCKET_BOUND;
    loop {
        match listener.accept() {
            Ok((stream, _)) => return stream,
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < until =>
            {
                thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("fake facade did not see expected request: {error}"),
        }
    }
}

fn verify_request(stream: &mut TcpStream, facade: Facade, reply: &Reply) {
    let mut wire = BufReader::new(stream);
    let mut line = String::new();
    wire.read_line(&mut line).unwrap();
    if matches!(reply, Reply::Catalogue) {
        assert_eq!(
            line.trim_end(),
            format!("GET {}/models HTTP/1.1", facade.api_path)
        );
    } else {
        assert_eq!(
            line.trim_end(),
            format!("POST {}/chat/completions HTTP/1.1", facade.api_path)
        );
    }
    let mut size = 0;
    let mut authorization = None;
    loop {
        line.clear();
        assert_ne!(wire.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("authorization:") {
            let value = line.split_once(':').unwrap().1.trim();
            assert!(authorization.replace(value.to_owned()).is_none());
        }
        if let Some(length) = lower.strip_prefix("content-length:") {
            size = length.trim().parse().unwrap();
        }
    }
    if facade.hosted.is_some() {
        assert!(authorization.as_deref() == Some(&format!("Bearer {FIXTURE_KEY}")));
    } else {
        assert!(authorization.is_none());
    }
    if !matches!(reply, Reply::Catalogue) {
        let mut body = vec![0; size];
        wire.read_exact(&mut body).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["model"], facade.model);
        assert_eq!(body["stream"], true);
        assert_eq!(body["stream_options"]["include_usage"], true);
        assert_eq!(body[facade.output_limit_field], 32);
        let other_limit = if facade.output_limit_field == "max_tokens" {
            "max_completion_tokens"
        } else {
            "max_tokens"
        };
        assert!(body.get(other_limit).is_none());
        assert_eq!(
            body["messages"],
            serde_json::json!([{"role":"user","content":"fixture prompt"}])
        );
    }
}

fn send(stream: &mut TcpStream, facade: Facade, reply: Reply) {
    if matches!(reply, Reply::Catalogue) {
        let catalogue = facade.catalogue.expect("selected facade exposes a listing");
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{catalogue}", catalogue.len()).unwrap();
        return;
    }
    stream
        .write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        )
        .unwrap();
    match reply {
        Reply::Complete => {
            for fragment in facade.stream.as_bytes().chunks(23) {
                if stream.write_all(fragment).is_err() {
                    break;
                }
            }
        }
        Reply::WaitForCancel => {
            let first = format!(
                "data: {{\"model\":\"{}\",\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"before cancel\"}}}}]}}\n\n",
                facade.model
            );
            stream.write_all(first.as_bytes()).unwrap();
            let mut probe = [0_u8; 1];
            assert_eq!(
                stream
                    .read(&mut probe)
                    .expect("client closes the stalled exchange"),
                0
            );
        }
        Reply::MismatchedModel => {
            let wire = facade
                .stream
                .replace(facade.model, "unselected-private-model");
            let _ = stream.write_all(wire.as_bytes());
        }
        Reply::Disconnect => {
            stream
                .write_all(
                    facade
                        .stream
                        .split("data: [DONE]")
                        .next()
                        .unwrap()
                        .as_bytes(),
                )
                .unwrap();
        }
        Reply::Catalogue => unreachable!(),
    }
}

pub struct Fixture {
    pub chat: PreparedChat,
    pub services: HostServices,
}

pub fn prepare(preset: EndpointPreset, selected: &str, approved: &str) -> Fixture {
    prepare_with_credentials(
        EndpointDescriptor::new(preset, selected).unwrap(),
        approved,
        None,
    )
}

pub fn prepare_with_credentials(
    endpoint: EndpointDescriptor,
    approved: &str,
    credentials: Option<Arc<dyn CredentialService>>,
) -> Fixture {
    let target = InstanceTargetRef::new("fixture.target").unwrap();
    let services = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_endpoint(
            EndpointRef::from_instance_target(&target),
            endpoint.audience().clone(),
            approved,
        )
        .build_services(ExecutionHostId::new("fixture.host").unwrap())
        .services()
        .clone()
        .with_blocking_work(Arc::new(ThreadedBlocking));
    let profile = AccessProfileId::new("fixture.access").unwrap();
    let authority = SupportAuthority::ProviderSupported;
    let (access, credential_state, services) = if let Some(credentials) = credentials {
        let access = AccessProfile::new(
            profile.clone(),
            CredentialMechanism::ApiKey,
            EntitlementMetering::PayAsYouGo,
            endpoint.audience().clone(),
            authority,
        )
        .with_credential_reference(CredentialRef::new("fixture.credential").unwrap());
        (
            access,
            CredentialState::Ready,
            services.with_credential(credentials),
        )
    } else {
        let access = AccessProfile::new(
            profile.clone(),
            CredentialMechanism::Unauthenticated,
            EntitlementMetering::LocalCompute,
            endpoint.audience().clone(),
            authority,
        );
        (access, CredentialState::NotRequired, services)
    };
    let evidence = PreparedAccessEvidence::caller_asserted(AccessStatus::new(
        profile,
        credential_state,
        EntitlementState::Available,
        EndpointAuthorization::Allowed,
        RuntimeReadiness::Ready,
        authority,
    ));
    let chat = crate::prepare(
        endpoint,
        PreparationInput {
            instance_id: ConfiguredInstanceId::new("fixture.instance").unwrap(),
            revision: InstanceRevision::new("1").unwrap(),
            target,
            access,
            evidence,
        },
        &services,
    )
    .unwrap();
    Fixture { chat, services }
}

impl Fixture {
    pub fn run(&self, model: &str, request_id: &str, deadline: Option<Deadline>) -> PreparedRun {
        let model = ModelRoute::new(
            ModelRouteId::new("fixture.selected").unwrap(),
            ModelRouteRevision::new("1").unwrap(),
            self.chat.instance().id().clone(),
            ModelId::new(model).unwrap(),
            self.chat.instance().capabilities().clone(),
        );
        let mut request = StructuredRunRequest::new(
            RequestId::new(request_id).unwrap(),
            OperationContent::new("fixture prompt").unwrap(),
            OperationPolicy::offline(),
        )
        .with_maximum_output_tokens(NonZeroU64::new(32).unwrap());
        if let Some(deadline) = deadline {
            request = request.with_deadline(deadline);
        }
        self.chat.prepare_run(&model, &request).unwrap()
    }
}

pub struct FixtureCredentials {
    audience: EndpointAudience,
    acquired: AtomicUsize,
    released: AtomicUsize,
}

impl FixtureCredentials {
    pub fn new(audience: &str) -> Self {
        Self {
            audience: EndpointAudience::new(audience).unwrap(),
            acquired: AtomicUsize::new(0),
            released: AtomicUsize::new(0),
        }
    }

    pub fn assert_settled(&self, exchanges: usize) {
        assert_eq!(self.acquired.load(Ordering::SeqCst), exchanges);
        assert_eq!(self.released.load(Ordering::SeqCst), exchanges);
    }
}

impl CredentialService for FixtureCredentials {
    fn acquire(
        &self,
        scope: ScopeId,
        reference: CredentialRef,
        audience: EndpointAudience,
    ) -> BoxFuture<'static, Result<CredentialLease, RuntimeFailure>> {
        assert_eq!(audience, self.audience);
        assert_eq!(reference.as_host_value(), "fixture.credential");
        self.acquired.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            Ok(CredentialLease::Secret(SecretLease::new(
                scope,
                reference,
                FIXTURE_KEY.as_bytes().to_vec(),
                audience,
            )))
        })
    }

    fn release(&self, lease: CredentialLease) -> BoxFuture<'static, CleanupOutcome> {
        assert_eq!(lease.audience(), &self.audience);
        assert_eq!(lease.reference().as_host_value(), "fixture.credential");
        self.released.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            drop(lease);
            CleanupOutcome::Clean
        })
    }
}

struct ThreadedBlocking;

impl BlockingWorkService for ThreadedBlocking {
    fn run(
        &self,
        _scope: ScopeId,
        job: BlockingJob,
    ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        let (send, receive) = futures_channel::oneshot::channel();
        let worker = thread::spawn(move || {
            let _ = send.send(job());
        });
        Box::pin(async move {
            let result = receive.await;
            worker.join().map_err(|_| {
                RuntimeFailure::new(SafeDiagnostic::new(
                    "fixture.blocking_failed",
                    "The fake facade blocking worker failed",
                ))
            })?;
            result.expect("blocking worker sent its result")
        })
    }
}
