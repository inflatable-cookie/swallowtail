use crate::error::{
    binding_error, capacity_error, endpoint_error, protocol_error, transport_error,
};
use crate::{RemoteAcpConnection, RemoteAcpErrorKind};
use futures_channel::mpsc;
use swallowtail_core::{ExecutionHostId, SafeDiagnostic};
use swallowtail_runtime::{BoxFuture, CleanupOutcome, HostServices, JoinedTask, RuntimeFailure};

struct FailingJoin;

impl JoinedTask for FailingJoin {
    fn join(self: Box<Self>) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        Box::pin(async {
            Err(RuntimeFailure::new(SafeDiagnostic::new(
                "fixture.join_failed",
                "Fixture join failed",
            )))
        })
    }
}

#[test]
fn cleanup_failure_is_explicit_and_redacted() {
    let (commands, _command_rx) = mpsc::channel(1);
    let (_event_tx, events) = mpsc::channel(1);
    let connection = RemoteAcpConnection {
        commands,
        events,
        terminal_error: std::sync::Arc::new(std::sync::Mutex::new(None)),
        close_failed: Default::default(),
        connection_task: Some(Box::new(FailingJoin)),
        deadline_task: None,
        deadline_done: None,
        _services: HostServices::new(
            ExecutionHostId::new("host.remote-acp-fixture").expect("host id is valid"),
        ),
    };

    let cleanup = futures_executor::block_on(connection.close());
    let CleanupOutcome::Failed(diagnostic) = cleanup else {
        panic!("failed join must produce failed cleanup");
    };
    assert_eq!(diagnostic.code(), "swallowtail.remote_acp.cleanup_failed");
    assert!(!diagnostic.message().contains("fixture.join_failed"));
}

#[test]
fn stable_errors_never_include_raw_transport_material() {
    let private = "private-endpoint-cookie-frame";
    for error in [
        binding_error(),
        endpoint_error(),
        capacity_error(),
        protocol_error(),
        transport_error(),
    ] {
        assert!(!format!("{error}").contains(private));
        assert!(!format!("{error:?}").contains(private));
        assert!(matches!(
            error.kind(),
            RemoteAcpErrorKind::BindingRejected
                | RemoteAcpErrorKind::EndpointRejected
                | RemoteAcpErrorKind::CapacityExceeded
                | RemoteAcpErrorKind::ProtocolRejected
                | RemoteAcpErrorKind::TransportFailed
        ));
    }
}

#[test]
fn frame_bound_conversion_rejects_values_exceeding_max() {
    let overflow = crate::config::validate_frame_bound_with_max(
        u64::from(u32::MAX) + 1,
        usize::try_from(u32::MAX).expect("u32 fits usize"),
    )
    .expect_err("frame bound above target usize max must fail at config time");
    assert_eq!(overflow.kind(), RemoteAcpErrorKind::CapacityExceeded);
    assert_eq!(
        crate::config::validate_frame_bound(64 * 1024).expect("valid frame bound converts"),
        64 * 1024
    );
}
