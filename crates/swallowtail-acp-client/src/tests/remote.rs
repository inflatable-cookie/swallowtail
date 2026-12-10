//! One complete shared ACP session and turn over each remote transport.

mod peer;

use super::{test_diagnostics, test_resource_lease};
use crate::{
    AcpConnection, AcpConnectionHooks, AcpSessionConfig, AcpSessionOpenContext, AcpTransport,
    RequestDisposition, open_acp_session_with_hooks,
};
use futures_executor::block_on;
use futures_util::StreamExt;
use peer::Peer;
use serde_json::{Value, json};
use std::sync::Arc;
use swallowtail_core::{
    ExecutionHostId, RemoteAcpTransport, ResourceAccess, ResourceRepresentation,
};
use swallowtail_runtime::{
    AuthorizedEndpoint, BoxFuture, CleanupOutcome, Deadline, EndpointRef, HostServices,
    InteractiveSessionHandle, MonotonicInstant, NetworkGrant, OperationContent, RequestId,
    ResourceLease, RuntimeFailure, RuntimeTurnId, ScopeId, SessionCleanupRequest, TerminalStatus,
    TurnRequest, WorkingResourceRef, WorkingResourceService,
};
use swallowtail_testkit::{FakeHost, RemoteAcpPreflightFixture};
use swallowtail_transport_acp_remote::{RemoteAcpClient, RemoteAcpConnectRequest};

/// Allows the one permission callback, so the turn runs to its own stop reason.
struct AllowPermission;

impl AcpConnectionHooks for AllowPermission {
    fn handle_request<'a>(
        &'a self,
        connection: &'a AcpConnection,
        id: Value,
        _method: &'a str,
        params: &'a Value,
    ) -> BoxFuture<'a, Result<RequestDisposition, RuntimeFailure>> {
        Box::pin(async move {
            connection.verify_session(params)?;
            connection
                .send_result(
                    id,
                    json!({"outcome": {"outcome": "selected", "optionId": "allow"}}),
                )
                .await?;
            Ok(RequestDisposition::Handled)
        })
    }
}

struct Resources;

impl WorkingResourceService for Resources {
    fn resolve(
        &self,
        _scope: ScopeId,
        _reference: WorkingResourceRef,
        _access: ResourceAccess,
        _representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        Box::pin(async { Ok(test_resource_lease()) })
    }

    fn create_temporary(
        &self,
        _scope: ScopeId,
        _access: ResourceAccess,
        _representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        Box::pin(async { Ok(test_resource_lease()) })
    }

    fn release(&self, _lease: ResourceLease) -> BoxFuture<'static, CleanupOutcome> {
        Box::pin(async { CleanupOutcome::NotApplicable })
    }
}

/// Connects through preflight, opens a session, runs one turn and closes,
/// returning the session cleanup outcome.
async fn session_and_turn(transport: RemoteAcpTransport, peer: &Peer) -> CleanupOutcome {
    let host_id = ExecutionHostId::new("fixture.host.acp-remote").expect("valid host");
    let services: HostServices = FakeHost::for_host(host_id.clone())
        .services()
        .with_working_resource(Arc::new(Resources));
    let plan = RemoteAcpPreflightFixture::new(transport, host_id.clone())
        .preflight()
        .expect("remote preflight");
    let scope = ScopeId::new("test:remote-session").expect("valid scope");
    let target = EndpointRef::from_instance_target(plan.instance_target_ref());
    let grant = NetworkGrant::new(
        scope.clone(),
        target.clone(),
        plan.endpoint_audience().clone(),
        AuthorizedEndpoint::new(peer.endpoint()).expect("valid endpoint"),
    );
    let connection = RemoteAcpClient
        .connect(
            &plan,
            RemoteAcpConnectRequest::new(scope.clone(), target),
            grant,
            services.clone(),
        )
        .await
        .expect("connects");

    let mut session = open_acp_session_with_hooks(
        AcpTransport::remote(connection),
        AcpSessionOpenContext {
            scope,
            request_id: RequestId::new("req-remote").expect("valid request id"),
            execution_host_id: host_id,
            resource: test_resource_lease(),
            services: services.clone(),
            config: AcpSessionConfig::new("test-acp", test_diagnostics()),
        },
        Arc::new(AllowPermission),
        |connection| async move {
            connection.initialize().await?;
            let opened = connection
                .request("session/new", json!({"cwd": "/fixture", "mcpServers": []}))
                .await?;
            Ok(opened["sessionId"].as_str().expect("session id").to_owned())
        },
    )
    .await
    .unwrap_or_else(|failure| panic!("session opens: {:?}", failure.0));

    let mut turn = session
        .start_turn(
            TurnRequest::new(
                RuntimeTurnId::new("turn-remote").expect("valid turn id"),
                OperationContent::new("fixture prompt").expect("valid content"),
            ),
            services.clone(),
        )
        .await
        .expect("turn starts");
    let events = turn
        .take_events()
        .expect("events")
        .collect::<Vec<_>>()
        .await;
    assert!(events.iter().all(Result::is_ok), "{events:?}");
    let terminal = turn.take_terminal_outcome().expect("terminal").await;
    assert_eq!(terminal.status(), &TerminalStatus::Completed);
    assert_eq!(
        terminal.output().map(OperationContent::as_str),
        Some("remote fixture response")
    );
    assert_eq!(turn.close().await, CleanupOutcome::NotApplicable);

    Box::new(session)
        .close(
            SessionCleanupRequest::new(Deadline::at(MonotonicInstant::from_ticks(10_000))),
            services,
        )
        .await
}

const EXCHANGE: [&str; 4] = ["initialize", "session/new", "session/prompt", "permission"];

#[test]
fn http2_remote_branch_runs_one_session_and_turn() {
    block_on(async {
        let peer = Peer::http2(false);
        let cleanup = session_and_turn(RemoteAcpTransport::StreamableHttpSse, &peer).await;
        assert_eq!(cleanup, CleanupOutcome::Clean);
        assert_eq!(peer.received(), [&EXCHANGE[..], &["DELETE"]].concat());
    });
}

#[test]
fn websocket_remote_branch_runs_one_session_and_turn() {
    block_on(async {
        let peer = Peer::websocket();
        let cleanup = session_and_turn(RemoteAcpTransport::WebSocket, &peer).await;
        assert_eq!(cleanup, CleanupOutcome::Clean);
        // The client sends the close frame without waiting for it to land.
        assert_eq!(peer.join(), [&EXCHANGE[..], &["close"]].concat());
    });
}

#[test]
fn refused_http_delete_fails_the_session_cleanup() {
    block_on(async {
        let peer = Peer::http2(true);
        let cleanup = session_and_turn(RemoteAcpTransport::StreamableHttpSse, &peer).await;
        let CleanupOutcome::Failed(diagnostic) = cleanup else {
            panic!("a refused DELETE must fail session cleanup: {cleanup:?}");
        };
        assert_eq!(diagnostic.code(), "swallowtail.remote_acp.cleanup_failed");
        assert_eq!(peer.received(), [&EXCHANGE[..], &["DELETE"]].concat());
    });
}
