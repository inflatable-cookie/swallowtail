#[test]
fn prepared_sessions_admit_native_cache_warm_records_idle_active_and_closing_on_1_5_0_and_1_8_0() {
    use serde_json::json;
    use support::CleanupEvent;
    use swallowtail_runtime::{ActivityKind, ProviderObservation, RuntimeEventKind, TokenUsage};

    let close_warm = json!({
        "type": "entry_appended",
        "entry": {
            "type": "usage",
            "id": "warm-close-1",
            "parentId": "msg-2",
            "timestamp": "2026-12-03T12:00:10.000Z",
            "kind": "cache_warm",
            "provider": "fixture-provider",
            "model": "fixture-model",
            "usage": {
                "input": 333,
                "output": 1,
                "cacheRead": 2222,
                "cacheWrite": 0,
                "totalTokens": 2556,
                "cost": {
                    "input": 0.000999,
                    "output": 0.000015,
                    "cacheRead": 0.0006666,
                    "cacheWrite": 0.0,
                    "total": 0.0016806
                }
            }
        }
    });

    let extract_usage = |events: &[Result<
        swallowtail_runtime::RuntimeEvent,
        swallowtail_runtime::RuntimeFailure,
    >]|
     -> Option<TokenUsage> {
        events.iter().find_map(|event| match event.as_ref().expect("event ok").kind() {
            RuntimeEventKind::ProviderObservation(ProviderObservation::Usage(usage)) => {
                Some(*usage)
            }
            _ => None,
        })
    };

    for (version, expected_revision) in [
        ("1.5.0", "pi.rpc.strict-lf-v1.1.0-aborted-settled"),
        ("1.5.1", "pi.rpc.strict-lf-v1.1.0-aborted-settled"),
        ("1.8.0", "pi.rpc.strict-lf-v1.6.0-aborted-tool-pairs"),
    ] {
        let host_id =
            ExecutionHostId::new(format!("fixture.pi.warm.{version}")).expect("valid host");
        let discovery = FixtureHost::version_probe(version);
        let prepared = block_on(prepare_pi_rpc(
            preparation_input(host_id.clone()),
            probe(),
            discovery.services(host_id.clone()),
        ))
        .expect("Pi prepares");
        let InstalledExecutableCompatibility::Qualified(assessment) =
            prepared.observation().compatibility()
        else {
            panic!("{version} must be qualified");
        };
        assert_eq!(assessment.behavior_revision().as_str(), expected_revision);

        let profile = prepared
            .prepare_session(PiSessionProfileInput::new(
                RequestId::new(format!("pi-warm-session-{version}")).expect("valid request"),
                model("pi.warm.route"),
                WorkingResourceRef::new("pi.warm.workspace").expect("valid resource"),
                SessionOptions::default(),
            ))
            .expect("session profile prepares");

        let operation =
            FixtureHost::new(Scenario::CacheWarmTwoTurns).with_close_stdout_json(close_warm.clone());
        let services = operation.services(host_id);
        let mut session = block_on(profile.open_session(services.clone())).expect("session opens");

        // Turn 1 completes with its own usage.
        let mut turn_1 = block_on(session.start_turn(
            TurnRequest::new(
                RuntimeTurnId::new(format!("turn-1-{version}")).expect("valid turn"),
                OperationContent::new("prompt one").expect("valid content"),
            )
            .with_deadline(Deadline::at(MonotonicInstant::from_ticks(100_000))),
            services.clone(),
        ))
        .expect("turn 1 starts");
        let events_1 = block_on(
            turn_1
                .take_events()
                .expect("turn 1 events")
                .collect::<Vec<_>>(),
        );
        assert!(events_1.iter().all(Result::is_ok));
        let outcome_1 = block_on(turn_1.take_terminal_outcome().expect("turn 1 terminal"));
        assert_eq!(outcome_1.status(), &TerminalStatus::Completed);
        assert_eq!(
            outcome_1.output().map(OperationContent::as_str),
            Some("turn one answer")
        );
        let usage_1 = extract_usage(&events_1).expect("turn 1 usage present");
        assert_eq!(usage_1.input_tokens(), Some(100));
        assert_eq!(usage_1.output_tokens(), Some(20));
        assert_eq!(usage_1.cache_read_input_tokens(), Some(10));
        assert_eq!(usage_1.cache_write_input_tokens(), Some(5));
        assert_eq!(block_on(turn_1.close()), CleanupOutcome::NotApplicable);

        // Recognized cache_warm entry arrives in the idle gap between turns and is
        // deterministically observed as dispatched by the pump before turn 2 starts.
        operation.push_stdout_json_and_wait_idle_dispatch(json!({
            "type": "entry_appended",
            "entry": {
                "type": "usage",
                "id": "warm-idle-1",
                "parentId": "msg-1",
                "timestamp": "2026-12-03T12:00:02.000Z",
                "kind": "cache_warm",
                "provider": "fixture-provider",
                "model": "fixture-model",
                "usage": {
                    "input": 999,
                    "output": 1,
                    "cacheRead": 8888,
                    "cacheWrite": 0,
                    "totalTokens": 9888,
                    "cost": {
                        "input": 0.002997,
                        "output": 0.000015,
                        "cacheRead": 0.0026664,
                        "cacheWrite": 0.0,
                        "total": 0.0056784
                    }
                }
            }
        }));

        // Turn 2 runs while another recognized cache_warm record arrives mid-turn.
        let mut turn_2 = block_on(session.start_turn(
            TurnRequest::new(
                RuntimeTurnId::new(format!("turn-2-{version}")).expect("valid turn"),
                OperationContent::new("prompt two").expect("valid content"),
            )
            .with_deadline(Deadline::at(MonotonicInstant::from_ticks(100_000))),
            services.clone(),
        ))
        .expect("turn 2 starts after idle warm record");
        let events_2 = block_on(
            turn_2
                .take_events()
                .expect("turn 2 events")
                .collect::<Vec<_>>(),
        );
        assert!(events_2.iter().all(Result::is_ok));
        assert!(
            !events_2.iter().any(|event| {
                event.as_ref().is_ok_and(|event| {
                    matches!(
                        event.kind(),
                        RuntimeEventKind::Activity(obs)
                            if matches!(obs.kind(), ActivityKind::Unknown(_))
                    )
                })
            }),
            "recognized cache_warm record must not enter turn activity"
        );
        let outcome_2 = block_on(turn_2.take_terminal_outcome().expect("turn 2 terminal"));
        assert_eq!(outcome_2.status(), &TerminalStatus::Completed);
        assert_eq!(
            outcome_2.output().map(OperationContent::as_str),
            Some("turn two answer")
        );
        let usage_2 = extract_usage(&events_2).expect("turn 2 usage present");
        assert_eq!(usage_2.input_tokens(), Some(50));
        assert_eq!(usage_2.output_tokens(), Some(10));
        assert_eq!(usage_2.cache_read_input_tokens(), Some(40));
        assert_eq!(usage_2.cache_write_input_tokens(), Some(0));
        assert_eq!(block_on(turn_2.close()), CleanupOutcome::NotApplicable);

        // Close emits a recognized cache_warm record before EOF and joins before releasing leases.
        assert_eq!(
            block_on(close_session(session, services)),
            CleanupOutcome::Clean
        );
        assert_eq!(
            operation.cleanup_events(),
            [
                CleanupEvent::ProcessWait,
                CleanupEvent::ResourceRelease,
                CleanupEvent::CredentialRelease,
            ]
        );
    }
}

#[test]
fn prepared_idle_cache_warm_handling_still_fails_malformed_and_out_of_turn_events() {
    use serde_json::json;

    for (label, idle_record) in [
        (
            "malformed-cache-warm",
            json!({
                "type": "entry_appended",
                "entry": {
                    "type": "usage",
                    "id": "warm-bad",
                    "parentId": null,
                    "timestamp": "2026-12-03T12:00:02.000Z",
                    "kind": "cache_warm",
                    "provider": "fixture-provider",
                    "model": "fixture-model",
                    "usage": {
                        "input": -1,
                        "output": 1,
                        "cacheRead": 0,
                        "cacheWrite": 0,
                        "totalTokens": 0,
                        "cost": {"input": 0.0, "output": 0.0, "cacheRead": 0.0, "cacheWrite": 0.0, "total": 0.0}
                    }
                }
            }),
        ),
        (
            "cache-warm-missing-parent-id",
            json!({
                "type": "entry_appended",
                "entry": {
                    "type": "usage",
                    "id": "warm-no-parent",
                    "timestamp": "2026-12-03T12:00:02.000Z",
                    "kind": "cache_warm",
                    "provider": "fixture-provider",
                    "model": "fixture-model",
                    "usage": {
                        "input": 1,
                        "output": 1,
                        "cacheRead": 0,
                        "cacheWrite": 0,
                        "totalTokens": 2,
                        "cost": {"input": 0.0, "output": 0.0, "cacheRead": 0.0, "cacheWrite": 0.0, "total": 0.0}
                    }
                }
            }),
        ),
        (
            "cache-warm-malformed-cost",
            json!({
                "type": "entry_appended",
                "entry": {
                    "type": "usage",
                    "id": "warm-bad-cost",
                    "parentId": null,
                    "timestamp": "2026-12-03T12:00:02.000Z",
                    "kind": "cache_warm",
                    "provider": "fixture-provider",
                    "model": "fixture-model",
                    "usage": {
                        "input": 1,
                        "output": 1,
                        "cacheRead": 0,
                        "cacheWrite": 0,
                        "totalTokens": 2,
                        "cost": {"input": 0.0, "output": 0.0, "cacheRead": 0.0, "cacheWrite": 0.0, "total": -0.1}
                    }
                }
            }),
        ),
        (
            "turn-scoped-message-start",
            json!({"type": "message_start", "message": {"role": "assistant"}}),
        ),
        (
            "non-cache-warm-entry-appended",
            json!({
                "type": "entry_appended",
                "entry": {
                    "type": "message",
                    "id": "m-idle",
                    "parentId": null,
                    "timestamp": "2026-12-03T12:00:02.000Z"
                }
            }),
        ),
    ] {
        let host_id =
            ExecutionHostId::new(format!("fixture.pi.idle-reject.{label}")).expect("valid host");
        let discovery = FixtureHost::version_probe("1.8.0");
        let prepared = block_on(prepare_pi_rpc(
            preparation_input(host_id.clone()),
            probe(),
            discovery.services(host_id.clone()),
        ))
        .expect("Pi prepares");
        let profile = prepared
            .prepare_session(PiSessionProfileInput::new(
                RequestId::new(format!("pi-idle-reject-{label}")).expect("valid request"),
                model("pi.idle.reject.route"),
                WorkingResourceRef::new("pi.idle.reject.workspace").expect("valid resource"),
                SessionOptions::default(),
            ))
            .expect("session profile prepares");

        let operation = FixtureHost::new(Scenario::CurrentComplete);
        let services = operation.services(host_id);
        let mut session = block_on(profile.open_session(services.clone())).expect("session opens");

        // Inject the invalid/out-of-turn record while idle and wait until the pump force-stops.
        operation.push_stdout_json(idle_record);
        for _ in 0..200 {
            if operation.force_stops() > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            operation.force_stops() > 0,
            "{label} must fail the idle connection instead of being hidden"
        );
        let start_error = block_on(session.start_turn(
            TurnRequest::new(
                RuntimeTurnId::new(format!("turn-after-{label}")).expect("valid turn"),
                OperationContent::new("prompt after failure").expect("valid content"),
            )
            .with_deadline(Deadline::at(MonotonicInstant::from_ticks(100_000))),
            services.clone(),
        ))
        .err()
        .expect("subsequent turn must reject after idle protocol/out-of-turn failure");
        assert_eq!(
            start_error.diagnostic().code(),
            "swallowtail.pi.rpc.connection_closed"
        );
        let _ = block_on(close_session(session, services));
    }
}

#[test]
fn prepared_1_8_0_session_proves_tool_success_body_error_pre_exec_rejection_and_aborted_batch() {
    use support::CleanupEvent;
    use swallowtail_core::ProviderActivityRef;
    use swallowtail_runtime::{
        ActivityKind, ActivityLifecyclePhase, ActivityStatus, RuntimeEventKind,
    };

    let host_id = ExecutionHostId::new("fixture.pi.tools.1-8-0").expect("valid host");
    let discovery = FixtureHost::version_probe("1.8.0");
    let prepared = block_on(prepare_pi_rpc(
        preparation_input(host_id.clone()),
        probe(),
        discovery.services(host_id.clone()),
    ))
    .expect("Pi 1.8.0 prepares");
    let InstalledExecutableCompatibility::Qualified(assessment) =
        prepared.observation().compatibility()
    else {
        panic!("1.8.0 must be qualified");
    };
    assert_eq!(
        assessment.behavior_revision().as_str(),
        "pi.rpc.strict-lf-v1.6.0-aborted-tool-pairs"
    );

    let profile = prepared
        .prepare_session(PiSessionProfileInput::new(
            RequestId::new("pi-1-8-0-tools-session").expect("valid request"),
            model("pi.tools.route"),
            WorkingResourceRef::new("pi.tools.workspace").expect("valid resource"),
            SessionOptions::default(),
        ))
        .expect("session profile prepares");
    assert_eq!(
        profile.plan().harness_configuration_posture(),
        Some(HarnessConfigurationPosture::ProviderSuppressed)
    );

    let operation_1 = FixtureHost::new(Scenario::ToolSuccessAndBodyError);
    let services_1 = operation_1.services(host_id.clone());
    let mut session = block_on(profile.open_session(services_1.clone())).expect("session opens");
    assert!(
        operation_1
            .process_arguments()
            .windows(2)
            .any(|pair| pair == ["--tools", "read,grep,find,ls"]),
        "read-only tool allowlist stays bound"
    );

    let pref = |id: &str| Some(ProviderActivityRef::new(id).expect("valid provider ref"));
    let collect_tool_observations =
        |events: &[Result<swallowtail_runtime::RuntimeEvent, swallowtail_runtime::RuntimeFailure>]| {
            events
                .iter()
                .filter_map(|event| match event.as_ref().expect("event ok").kind() {
                    RuntimeEventKind::Activity(obs)
                        if obs.kind() == &ActivityKind::ProviderOwnedTool =>
                    {
                        Some((
                            obs.provider_activity_ref().cloned(),
                            obs.label().map(|l| l.as_str().to_owned()).unwrap_or_default(),
                            obs.phase(),
                            obs.status(),
                        ))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };

    // 1. Successful tool execution.
    let mut turn_1 = block_on(session.start_turn(
        TurnRequest::new(
            RuntimeTurnId::new("tool-turn-1").expect("valid turn"),
            OperationContent::new("read file").expect("valid content"),
        )
        .with_deadline(Deadline::at(MonotonicInstant::from_ticks(100_000))),
        services_1.clone(),
    ))
    .expect("turn 1 starts");
    let events_1 = block_on(turn_1.take_events().expect("events").collect::<Vec<_>>());
    let outcome_1 = block_on(turn_1.take_terminal_outcome().expect("terminal"));
    assert_eq!(outcome_1.status(), &TerminalStatus::Completed);
    assert_eq!(
        collect_tool_observations(&events_1),
        vec![
            (
                pref("call_ok"),
                "read".to_owned(),
                ActivityLifecyclePhase::Started,
                ActivityStatus::InProgress,
            ),
            (
                pref("call_ok"),
                "read".to_owned(),
                ActivityLifecyclePhase::Completed,
                ActivityStatus::Completed,
            ),
        ]
    );
    assert_eq!(block_on(turn_1.close()), CleanupOutcome::NotApplicable);

    // 2. Error after body entry (durationMs present, isError true).
    let mut turn_2 = block_on(session.start_turn(
        TurnRequest::new(
            RuntimeTurnId::new("tool-turn-2").expect("valid turn"),
            OperationContent::new("read missing").expect("valid content"),
        )
        .with_deadline(Deadline::at(MonotonicInstant::from_ticks(100_000))),
        services_1.clone(),
    ))
    .expect("turn 2 starts");
    let events_2 = block_on(turn_2.take_events().expect("events").collect::<Vec<_>>());
    let outcome_2 = block_on(turn_2.take_terminal_outcome().expect("terminal"));
    assert_eq!(outcome_2.status(), &TerminalStatus::Completed);
    assert_eq!(
        collect_tool_observations(&events_2),
        vec![
            (
                pref("call_body_err"),
                "read".to_owned(),
                ActivityLifecyclePhase::Started,
                ActivityStatus::InProgress,
            ),
            (
                pref("call_body_err"),
                "read".to_owned(),
                ActivityLifecyclePhase::Completed,
                ActivityStatus::Failed,
            ),
        ]
    );
    assert_eq!(block_on(turn_2.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services_1)),
        CleanupOutcome::Clean
    );
    assert_eq!(
        operation_1.cleanup_events(),
        [
            CleanupEvent::ProcessWait,
            CleanupEvent::ResourceRelease,
            CleanupEvent::CredentialRelease,
        ]
    );

    // Second prepared session (respecting the restrictive two-prompt session policy):
    // 3. Rejection before execution (no durationMs, isError true).
    let profile_2 = prepared
        .prepare_session(PiSessionProfileInput::new(
            RequestId::new("pi-1-8-0-tools-session-2").expect("valid request"),
            model("pi.tools.route"),
            WorkingResourceRef::new("pi.tools.workspace").expect("valid resource"),
            SessionOptions::default(),
        ))
        .expect("second session profile prepares");
    let operation_2 = FixtureHost::new(Scenario::ToolPreExecRejectionAndAbortedBatch);
    let services_2 = operation_2.services(host_id);
    let mut session_2 =
        block_on(profile_2.open_session(services_2.clone())).expect("session 2 opens");
    assert!(
        operation_2
            .process_arguments()
            .windows(2)
            .any(|pair| pair == ["--tools", "read,grep,find,ls"]),
        "read-only tool allowlist stays bound"
    );
    let mut turn_3 = block_on(session_2.start_turn(
        TurnRequest::new(
            RuntimeTurnId::new("tool-turn-3").expect("valid turn"),
            OperationContent::new("unknown tool").expect("valid content"),
        )
        .with_deadline(Deadline::at(MonotonicInstant::from_ticks(100_000))),
        services_2.clone(),
    ))
    .expect("turn 3 starts");
    let events_3 = block_on(turn_3.take_events().expect("events").collect::<Vec<_>>());
    let outcome_3 = block_on(turn_3.take_terminal_outcome().expect("terminal"));
    assert_eq!(outcome_3.status(), &TerminalStatus::Completed);
    assert_eq!(
        collect_tool_observations(&events_3),
        vec![
            (
                pref("call_pre_err"),
                "unknown_tool".to_owned(),
                ActivityLifecyclePhase::Started,
                ActivityStatus::InProgress,
            ),
            (
                pref("call_pre_err"),
                "unknown_tool".to_owned(),
                ActivityLifecyclePhase::Completed,
                ActivityStatus::Failed,
            ),
        ]
    );
    assert_eq!(block_on(turn_3.close()), CleanupOutcome::NotApplicable);

    // 4. Interrupted two-tool batch (1.6.0+): fake holds after call_1 start; caller requests
    // cancellation through the prepared turn; fake replies to abort with call_1 body-entered
    // abort (durationMs: 4), call_2 abort-skipped (no durationMs), and agent_settled { aborted: true }.
    let mut turn_4 = block_on(session_2.start_turn(
        TurnRequest::new(
            RuntimeTurnId::new("tool-turn-4").expect("valid turn"),
            OperationContent::new("interrupted batch").expect("valid content"),
        )
        .with_deadline(Deadline::at(MonotonicInstant::from_ticks(100_000))),
        services_2.clone(),
    ))
    .expect("turn 4 starts");
    let mut stream_4 = turn_4.take_events().expect("events");
    let mut events_4 = Vec::new();
    while let Some(event) = block_on(stream_4.next()) {
        let started_call_1 = event.as_ref().is_ok_and(|ev| {
            matches!(
                ev.kind(),
                RuntimeEventKind::Activity(obs)
                    if obs.kind() == &ActivityKind::ProviderOwnedTool
                        && obs.provider_activity_ref() == pref("call_1").as_ref()
                        && obs.phase() == ActivityLifecyclePhase::Started
            )
        });
        events_4.push(event);
        if started_call_1 {
            break;
        }
    }
    block_on(turn_4.cancellation().request()).expect("caller cancellation succeeds");
    events_4.extend(block_on(stream_4.collect::<Vec<_>>()));
    let outcome_4 = block_on(turn_4.take_terminal_outcome().expect("terminal"));
    assert_eq!(outcome_4.status(), &TerminalStatus::Cancelled);
    assert!(
        operation_2
            .inputs()
            .iter()
            .any(|input| input["type"] == "abort"),
        "caller cancellation must dispatch an abort RPC command"
    );
    assert_eq!(
        collect_tool_observations(&events_4),
        vec![
            (
                pref("call_1"),
                "read".to_owned(),
                ActivityLifecyclePhase::Started,
                ActivityStatus::InProgress,
            ),
            (
                pref("call_1"),
                "read".to_owned(),
                ActivityLifecyclePhase::Completed,
                ActivityStatus::Failed,
            ),
            (
                pref("call_2"),
                "grep".to_owned(),
                ActivityLifecyclePhase::Started,
                ActivityStatus::InProgress,
            ),
            (
                pref("call_2"),
                "grep".to_owned(),
                ActivityLifecyclePhase::Completed,
                ActivityStatus::Failed,
            ),
        ]
    );
    assert_eq!(block_on(turn_4.close()), CleanupOutcome::NotApplicable);

    assert_eq!(
        block_on(close_session(session_2, services_2)),
        CleanupOutcome::Clean
    );
    assert_eq!(
        operation_2.cleanup_events(),
        [
            CleanupEvent::ProcessWait,
            CleanupEvent::ResourceRelease,
            CleanupEvent::CredentialRelease,
        ]
    );
}
