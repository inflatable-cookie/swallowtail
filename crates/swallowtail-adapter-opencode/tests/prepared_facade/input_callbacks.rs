use super::fixture::PreparedFixture;
use crate::runtime_suite::http_support::StreamFixture;
use futures_executor::block_on;
use futures_util::StreamExt;
use std::sync::atomic::Ordering;
use swallowtail_adapter_opencode::{OpenCodeRunProfileInput, OpenCodeSessionProfileInput};
use swallowtail_core::{Capability, ResourceAccess};
use swallowtail_runtime::{
    AttachmentDescriptor, AttachmentRole, BoxEventStream, CallbackFailureKind, CallbackPayload,
    CallbackRequest, CallbackRequestKind, CallbackResponse, CallbackResult, CleanupOutcome,
    HarnessQuestionId, HarnessQuestionOptionId, HarnessUserInputAnswer, HarnessUserInputResponse,
    OperationContent, ProviderObservation, RequestId, RuntimeEventKind, RuntimeTurnId,
    TerminalStatus, TokenUsage, TurnRequest,
};

#[test]
fn prepared_session_dispatches_one_image_and_correlated_permission_and_question_responses() {
    let fixture = PreparedFixture::new_with_fixture(
        "opencode.input-callback.session",
        "1.19.5",
        StreamFixture::MessageLifecycleCallbacks,
    );
    let prepared = fixture.prepared();
    let profile = prepared
        .prepare_session(
            OpenCodeSessionProfileInput::new(
                RequestId::new("opencode-input-callback-session").unwrap(),
                fixture.model(),
                fixture.resource.clone(),
            )
            .with_image_attachments()
            .with_provider_callbacks(),
        )
        .expect("input and callback session prepares");
    assert!(
        profile
            .plan()
            .requirements()
            .capabilities()
            .any(|requirement| requirement.capability() == Capability::Attachments)
    );
    assert_eq!(
        profile
            .plan()
            .requirements()
            .session_access_policy()
            .and_then(|policy| policy.resource_access()),
        Some(ResourceAccess::ReadWrite)
    );
    assert_eq!(
        profile
            .plan()
            .requirements()
            .extension_namespaces()
            .map(swallowtail_core::ExtensionNamespace::as_str)
            .collect::<Vec<_>>(),
        vec!["opencode/permission", "opencode/question"]
    );

    let services = fixture.services_with_host_clock();
    let mut session = block_on(profile.open_session(services.clone())).expect("session opens");
    let turn_id = RuntimeTurnId::new("opencode-input-callback-turn").unwrap();
    let mut turn = block_on(
        session.start_turn(
            TurnRequest::new(
                turn_id.clone(),
                OperationContent::new("inspect the approved image").unwrap(),
            )
            .with_attachments([fixture.attachment()]),
            services,
        ),
    )
    .expect("turn starts");
    let mut callbacks = turn.take_callbacks().expect("callback exchange exists");
    let mut requests = callbacks.take_requests().expect("callback stream exists");
    let responder = callbacks.responder();

    let permission = next_callback(&mut requests);
    assert_extension(&permission, "opencode/permission", "permission");
    let persistent = block_on(responder.respond(CallbackResponse::new(
        permission.callback_id().clone(),
        turn_id.clone(),
        CallbackResult::Success(
            CallbackPayload::new(br#"{"reply":"always"}"#, 256).expect("reply is bounded"),
        ),
    )))
    .expect_err("persistent permission is rejected");
    assert_eq!(
        persistent.diagnostic().code(),
        "swallowtail.opencode.callback_malformed"
    );
    let permission_response = CallbackResponse::new(
        permission.callback_id().clone(),
        turn_id.clone(),
        CallbackResult::Success(
            CallbackPayload::new(br#"{"reply":"once"}"#, 256).expect("reply is bounded"),
        ),
    );
    block_on(responder.respond(permission_response.clone())).expect("one-shot reply is accepted");
    let duplicate =
        block_on(responder.respond(permission_response)).expect_err("duplicate reply is rejected");
    assert_eq!(
        duplicate.diagnostic().code(),
        "swallowtail.opencode.callback_unknown_or_duplicate"
    );

    let question = next_callback(&mut requests);
    let CallbackRequestKind::HarnessUserInput(user_input) = question.kind() else {
        panic!("question is typed user input");
    };
    assert_eq!(user_input.questions().len(), 1);
    block_on(
        responder.respond(CallbackResponse::new(
            question.callback_id().clone(),
            turn_id,
            CallbackResult::UserInput(
                HarnessUserInputResponse::new(
                    [HarnessUserInputAnswer::selected(
                        HarnessQuestionId::new("question-0").unwrap(),
                        [HarnessQuestionOptionId::new("Safe").unwrap()],
                        None,
                    )],
                    1,
                    256,
                )
                .unwrap(),
            ),
        )),
    )
    .expect("ordered answer is accepted");

    assert_gitlab_turn_events(turn.take_events().expect("turn exposes events"));
    let outcome = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome exists"),
    );
    assert_eq!(outcome.status(), &TerminalStatus::Completed);
    assert_eq!(
        outcome.output().map(OperationContent::as_str),
        Some("Owned direct response")
    );
    assert_eq!(block_on(turn.close()), CleanupOutcome::Clean);
    assert_eq!(
        block_on(fixture.close_session(session)),
        CleanupOutcome::Clean
    );
    assert_eq!(fixture.attachment_releases.load(Ordering::SeqCst), 1);

    let requests = fixture.server.requests();
    assert!(requests.iter().any(|request| {
        request.contains("/session/ses_fixture/prompt_async?")
            && request.contains(r#""type":"file""#)
            && request.contains(r#""mime":"image/png""#)
            && request.contains(r#""filename":"approved-image.png""#)
            && request.contains("data:image/png;base64,iVBORw0KGgo=")
    }));
    assert!(requests.iter().any(|request| {
        request.contains("/permission/per_fixture/reply?")
            && request.contains(r#"{"reply":"once"}"#)
    }));
    assert!(requests.iter().any(|request| {
        request.contains("/question/que_fixture/reply?")
            && request.contains(r#"{"answers":[["Safe"]]}"#)
    }));
    assert!(requests.iter().any(|request| {
        request.starts_with("POST /session?directory=")
            && request.contains(r#""permission":"*""#)
            && request.contains(r#""action":"ask""#)
    }));
}

#[test]
fn prepared_run_uses_run_correlation_and_reject_paths_without_persistent_authority() {
    let fixture = PreparedFixture::new_with_fixture(
        "opencode.input-callback.run",
        "1.19.5",
        StreamFixture::MessageLifecycleCallbacks,
    );
    let prepared = fixture.prepared();
    let profile = prepared
        .prepare_run(
            OpenCodeRunProfileInput::new(
                RequestId::new("opencode-input-callback-run").unwrap(),
                fixture.model(),
                OperationContent::new("inspect the approved image").unwrap(),
                fixture.resource.clone(),
            )
            .with_attachments([fixture.attachment()])
            .with_provider_callbacks(),
        )
        .expect("input and callback run prepares");
    let services = fixture.services();
    let mut run = block_on(profile.start_run(services)).expect("run starts");
    let run_id = run.run_id().clone();
    let mut callbacks = run.take_callbacks().expect("callback exchange exists");
    let mut requests = callbacks.take_requests().expect("callback stream exists");
    let responder = callbacks.responder();

    let permission = next_callback(&mut requests);
    assert_eq!(permission.run_id(), Some(&run_id));
    assert!(permission.turn_id().is_none());
    let mismatch = block_on(responder.respond(CallbackResponse::new(
        permission.callback_id().clone(),
        RuntimeTurnId::new("wrong-operation").unwrap(),
        CallbackResult::Success(
            CallbackPayload::new(br#"{"reply":"reject"}"#, 256).expect("reply is bounded"),
        ),
    )))
    .expect_err("turn response cannot answer a run callback");
    assert_eq!(
        mismatch.diagnostic().code(),
        "swallowtail.opencode.callback_operation_mismatch"
    );
    block_on(responder.respond(CallbackResponse::for_run(
        permission.callback_id().clone(),
        run_id.clone(),
        CallbackResult::Success(
            CallbackPayload::new(br#"{"reply":"reject"}"#, 256).expect("reply is bounded"),
        ),
    )))
    .expect("explicit rejection is accepted");

    let question = next_callback(&mut requests);
    assert_eq!(question.run_id(), Some(&run_id));
    block_on(responder.respond(CallbackResponse::for_run(
        question.callback_id().clone(),
        run_id,
        CallbackResult::Failure {
            kind: CallbackFailureKind::ConsumerFailed,
            detail: None,
        },
    )))
    .expect("question rejection is accepted");

    assert_gitlab_turn_events(run.take_events().expect("run exposes events"));
    let outcome = block_on(
        run.take_terminal_outcome()
            .expect("terminal outcome exists"),
    );
    assert_eq!(outcome.status(), &TerminalStatus::Completed);
    assert_eq!(
        outcome.output().map(OperationContent::as_str),
        Some("Owned direct response")
    );
    assert_eq!(
        outcome.remote_resource_deletion(swallowtail_core::OwnedRemoteResourceKind::Session),
        Some(swallowtail_runtime::RemoteResourceDeletionOutcome::Confirmed)
    );
    assert_eq!(block_on(run.close()), CleanupOutcome::Clean);
    assert_eq!(fixture.attachment_releases.load(Ordering::SeqCst), 1);

    let requests = fixture.server.requests();
    assert!(requests.iter().any(|request| {
        request.contains("/permission/per_fixture/reply?")
            && request.contains(r#""reply":"reject""#)
            && request.contains("Consumer rejected the one-shot request.")
    }));
    assert!(
        requests
            .iter()
            .any(|request| { request.contains("/question/que_fixture/reject?") })
    );
    assert!(
        !requests
            .iter()
            .any(|request| request.contains(r#""reply":"always""#))
    );
}

fn assert_gitlab_turn_events(mut events: BoxEventStream) {
    let observed = block_on(async {
        let mut observed = Vec::new();
        while let Some(event) = events.next().await {
            observed.push(event.expect("runtime event succeeds"));
        }
        observed
    });
    assert!(
        observed
            .windows(2)
            .all(|pair| pair[0].sequence() < pair[1].sequence())
    );
    let contents = observed
        .iter()
        .filter_map(|event| event.content().map(OperationContent::as_str))
        .collect::<Vec<_>>();
    assert_eq!(contents, ["Owned direct response", "Owned direct response"]);
    assert_eq!(
        observed.last().expect("usage is present").kind(),
        &RuntimeEventKind::ProviderObservation(ProviderObservation::Usage(
            TokenUsage::new(Some(34), Some(10))
                .with_reasoning_tokens(Some(0))
                .with_cache_tokens(Some(4), Some(6)),
        )),
    );
}

#[test]
fn cancellation_stops_in_flight_callbacks_before_attachment_cleanup() {
    let mut fixture = PreparedFixture::new_with_fixture(
        "opencode.input-callback.cancel",
        "1.18.10",
        StreamFixture::GatedCallbackReply,
    );
    let prepared = fixture.prepared();
    let profile = prepared
        .prepare_session(
            OpenCodeSessionProfileInput::new(
                RequestId::new("opencode-input-callback-cancel").unwrap(),
                fixture.model(),
                fixture.resource.clone(),
            )
            .with_image_attachments()
            .with_provider_callbacks(),
        )
        .expect("session prepares");
    let services = fixture.services_with_host_clock();
    let mut session = block_on(profile.open_session(services.clone())).expect("session opens");
    let turn_id = RuntimeTurnId::new("opencode-input-callback-cancel-turn").unwrap();
    let mut turn = block_on(
        session.start_turn(
            TurnRequest::new(
                turn_id.clone(),
                OperationContent::new("wait for permission").unwrap(),
            )
            .with_attachments([fixture.attachment()]),
            services,
        ),
    )
    .expect("turn starts");
    let mut callbacks = turn.take_callbacks().expect("callback exchange exists");
    let mut requests = callbacks.take_requests().expect("callback stream exists");
    let pending = next_callback(&mut requests);
    let responder = callbacks.responder();
    let reply = CallbackResponse::new(
        pending.callback_id().clone(),
        turn_id.clone(),
        CallbackResult::Success(
            CallbackPayload::new(br#"{"reply":"once"}"#, 256).expect("reply is bounded"),
        ),
    );
    let in_flight = {
        let responder = responder.clone();
        std::thread::spawn(move || block_on(responder.respond(reply)))
    };
    let gate = fixture.server.callback_response_gate();
    gate.wait_for_dispatch();
    let cancel = block_on(turn.cancellation().request());
    gate.release();
    cancel.expect("turn cancellation requests");
    let reply_error = in_flight
        .join()
        .expect("callback worker joins")
        .expect_err("an in-flight reply observes turn cancellation");
    assert_eq!(
        reply_error.diagnostic().code(),
        "swallowtail.opencode.request_cancelled"
    );
    let outcome = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome exists"),
    );
    assert_eq!(outcome.status(), &TerminalStatus::Cancelled);
    let late = block_on(responder.respond(CallbackResponse::new(
        pending.callback_id().clone(),
        turn_id,
        CallbackResult::Success(
            CallbackPayload::new(br#"{"reply":"once"}"#, 256).expect("reply is bounded"),
        ),
    )))
    .expect_err("late callback is rejected");
    assert_eq!(
        late.diagnostic().code(),
        "swallowtail.opencode.callback_closed"
    );
    assert_eq!(block_on(turn.close()), CleanupOutcome::Clean);
    assert_eq!(
        block_on(fixture.close_session(session)),
        CleanupOutcome::Clean
    );
    assert_eq!(fixture.attachment_releases.load(Ordering::SeqCst), 1);
    assert_eq!(
        fixture
            .server
            .requests()
            .iter()
            .filter(|request| request.contains("/permission/per_fixture/reply?"))
            .count(),
        1,
        "late reply must not dispatch again"
    );
    fixture.server.shutdown();
}

#[test]
fn terminal_completion_and_failure_cancel_and_join_stalled_in_flight_callbacks() {
    for (host_id, stream_fixture, expected_disconnect) in [
        (
            "opencode.input-callback.stalled-complete",
            StreamFixture::GatedCallbackCompletion,
            false,
        ),
        (
            "opencode.input-callback.stalled-disconnect",
            StreamFixture::GatedCallbackDisconnect,
            true,
        ),
    ] {
        assert_stalled_in_flight_callback_joins_before_cleanup(
            host_id,
            stream_fixture,
            expected_disconnect,
        );
    }
}

fn assert_stalled_in_flight_callback_joins_before_cleanup(
    host_id: &str,
    stream_fixture: StreamFixture,
    expected_disconnect: bool,
) {
    let mut fixture = PreparedFixture::new_with_fixture(host_id, "1.18.10", stream_fixture);
    let prepared = fixture.prepared();
    let profile = prepared
        .prepare_session(
            OpenCodeSessionProfileInput::new(
                RequestId::new(format!("{host_id}-session")).unwrap(),
                fixture.model(),
                fixture.resource.clone(),
            )
            .with_image_attachments()
            .with_provider_callbacks(),
        )
        .expect("session prepares");
    let services = fixture.services_with_host_clock();
    let mut session = block_on(profile.open_session(services.clone())).expect("session opens");
    let turn_id = RuntimeTurnId::new(format!("{host_id}-turn")).unwrap();
    let mut turn = block_on(
        session.start_turn(
            TurnRequest::new(
                turn_id.clone(),
                OperationContent::new("wait on stalled callback reply").unwrap(),
            )
            .with_attachments([fixture.attachment()]),
            services,
        ),
    )
    .expect("turn starts");
    let mut callbacks = turn.take_callbacks().expect("callback exchange exists");
    let mut requests = callbacks.take_requests().expect("callback stream exists");
    let pending = next_callback(&mut requests);
    let responder = callbacks.responder();
    let completed_before_reply = fixture.completed_blocking_jobs();
    let reply = CallbackResponse::new(
        pending.callback_id().clone(),
        turn_id,
        CallbackResult::Success(
            CallbackPayload::new(br#"{"reply":"once"}"#, 256).expect("reply is bounded"),
        ),
    );
    let in_flight = std::thread::spawn(move || block_on(responder.respond(reply)));

    // Wait for the gated reply to arrive, then let the SSE stream complete or
    // disconnect without releasing the gate so terminal cleanup must cancel
    // and join the stalled callback worker before returning.
    let gate = fixture.server.callback_response_gate();
    gate.wait_for_dispatch();
    let outcome = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome exists"),
    );
    if expected_disconnect {
        let TerminalStatus::RuntimeFailed(diagnostic) = outcome.status() else {
            panic!("expected runtime failure, got {:?}", outcome.status());
        };
        assert_eq!(diagnostic.code(), "swallowtail.opencode.sse_disconnected");
    } else {
        assert_eq!(outcome.status(), &TerminalStatus::Completed);
    }
    assert_eq!(outcome.cleanup(), &CleanupOutcome::Clean);
    let reply_error = in_flight
        .join()
        .expect("stalled callback worker joins")
        .expect_err("terminal cleanup cancels stalled in-flight callback");
    assert_eq!(
        reply_error.diagnostic().code(),
        "swallowtail.opencode.request_cancelled"
    );
    assert!(
        fixture.completed_blocking_jobs() > completed_before_reply,
        "callback blocking worker must finish before terminal cleanup returns"
    );
    assert_eq!(fixture.attachment_releases.load(Ordering::SeqCst), 0);
    assert_eq!(block_on(turn.close()), CleanupOutcome::Clean);
    assert_eq!(
        block_on(fixture.close_session(session)),
        CleanupOutcome::Clean
    );
    assert_eq!(fixture.attachment_releases.load(Ordering::SeqCst), 1);
    fixture.server.shutdown();
}

#[test]
fn dropped_in_flight_callback_future_cancels_and_joins_before_cleanup() {
    use std::task::{Context, Waker};

    let mut fixture = PreparedFixture::new_with_fixture(
        "opencode.input-callback.dropped-future",
        "1.18.10",
        StreamFixture::GatedCallbackCompletion,
    );
    let prepared = fixture.prepared();
    let profile = prepared
        .prepare_session(
            OpenCodeSessionProfileInput::new(
                RequestId::new("opencode-input-callback-dropped-future").unwrap(),
                fixture.model(),
                fixture.resource.clone(),
            )
            .with_image_attachments()
            .with_provider_callbacks(),
        )
        .expect("session prepares");
    let services = fixture.services_with_host_clock();
    let mut session = block_on(profile.open_session(services.clone())).expect("session opens");
    let turn_id = RuntimeTurnId::new("opencode-input-callback-dropped-future-turn").unwrap();
    let mut turn = block_on(
        session.start_turn(
            TurnRequest::new(
                turn_id.clone(),
                OperationContent::new("drop in-flight callback future").unwrap(),
            )
            .with_attachments([fixture.attachment()]),
            services,
        ),
    )
    .expect("turn starts");
    let mut callbacks = turn.take_callbacks().expect("callback exchange exists");
    let mut requests = callbacks.take_requests().expect("callback stream exists");
    let pending = next_callback(&mut requests);
    let responder = callbacks.responder();
    let mut reply_future = responder.respond(CallbackResponse::new(
        pending.callback_id().clone(),
        turn_id,
        CallbackResult::Success(
            CallbackPayload::new(br#"{"reply":"once"}"#, 256).expect("reply is bounded"),
        ),
    ));
    let mut context = Context::from_waker(Waker::noop());
    assert!(
        reply_future.as_mut().poll(&mut context).is_pending(),
        "callback HTTP worker starts on first poll"
    );

    // Wait until the blocking worker reaches the gated server, then drop the
    // future without releasing the gate; terminal cleanup must still cancel
    // and drain the worker cleanly rather than returning while it is active.
    let gate = fixture.server.callback_response_gate();
    gate.wait_for_dispatch();
    drop(reply_future);

    let outcome = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome exists"),
    );
    assert_eq!(outcome.status(), &TerminalStatus::Completed);
    assert_eq!(outcome.cleanup(), &CleanupOutcome::Clean);
    assert_eq!(fixture.attachment_releases.load(Ordering::SeqCst), 0);
    assert_eq!(block_on(turn.close()), CleanupOutcome::Clean);
    assert_eq!(
        block_on(fixture.close_session(session)),
        CleanupOutcome::Clean
    );
    assert_eq!(fixture.attachment_releases.load(Ordering::SeqCst), 1);
    fixture.server.shutdown();
}

#[test]
fn unsupported_attachment_shape_rejects_during_preparation() {
    let fixture = PreparedFixture::new("opencode.input.invalid", "1.18.10");
    let prepared = fixture.prepared();
    let attachment = fixture.attachment();
    let context = AttachmentDescriptor::new(
        attachment.reference().clone(),
        "image/png",
        AttachmentRole::Context,
    )
    .unwrap()
    .with_known_length(8);
    let requests_before = fixture.server.requests().len();
    let error = prepared
        .prepare_run(
            OpenCodeRunProfileInput::new(
                RequestId::new("opencode-input-invalid").unwrap(),
                fixture.model(),
                OperationContent::new("invalid attachment shape").unwrap(),
                fixture.resource.clone(),
            )
            .with_attachments([context]),
        )
        .expect_err("non-input attachment rejects");
    assert_eq!(
        error.diagnostic().safe().code(),
        "swallowtail.opencode.preparation.attachments_unsupported"
    );
    assert_eq!(fixture.server.requests().len(), requests_before);
}

#[test]
fn cancelled_session_rejects_before_attachment_materialization() {
    let fixture = PreparedFixture::new("opencode.input.cancelled-session", "1.18.10");
    let prepared = fixture.prepared();
    let profile = prepared
        .prepare_session(
            OpenCodeSessionProfileInput::new(
                RequestId::new("opencode-input-cancelled-session").unwrap(),
                fixture.model(),
                fixture.resource.clone(),
            )
            .with_image_attachments(),
        )
        .expect("session prepares");
    let services = fixture.services();
    let mut session = block_on(profile.open_session(services.clone())).expect("session opens");
    block_on(session.cancellation().request()).expect("session cancellation requests");
    let error = match block_on(
        session.start_turn(
            TurnRequest::new(
                RuntimeTurnId::new("opencode-input-cancelled-turn").unwrap(),
                OperationContent::new("must not materialize").unwrap(),
            )
            .with_attachments([fixture.attachment()]),
            services,
        ),
    ) {
        Ok(_) => panic!("cancelled session must reject the turn"),
        Err(error) => error,
    };
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.opencode.session_cancelled"
    );
    assert_eq!(fixture.attachment_releases.load(Ordering::SeqCst), 0);
    assert_eq!(
        block_on(fixture.close_session(session)),
        CleanupOutcome::Clean
    );
    assert!(
        !fixture
            .server
            .requests()
            .iter()
            .any(|request| request.contains("/prompt_async?"))
    );
}

fn next_callback(requests: &mut swallowtail_runtime::BoxCallbackStream) -> CallbackRequest {
    block_on(requests.next())
        .expect("callback arrives")
        .expect("callback is valid")
}

fn assert_extension(request: &CallbackRequest, namespace: &str, payload_field: &str) {
    let CallbackRequestKind::Extension(extension) = request.kind() else {
        panic!("provider request is an extension");
    };
    assert_eq!(extension.namespace().as_str(), namespace);
    let payload: serde_json::Value =
        serde_json::from_slice(extension.payload()).expect("callback payload is JSON");
    assert!(payload.get(payload_field).is_some());
    let rendered = format!("{request:?}");
    assert!(!rendered.contains("src/approved.rs"));
    assert!(!rendered.contains("Choose a bounded mode."));
}
