use super::*;
use swallowtail_core::ExecutionHostId;
use swallowtail_runtime::{
    EnvironmentRef, ExecutableRef, REGISTERED_TOOL_PROXY_WIRE_TAG, RegisteredToolAttachment,
    RegisteredToolBounds, RegisteredToolDeclaration, RegisteredToolEffectPosture,
    RegisteredToolExecutionKind, RegisteredToolId, RegisteredToolLocalName,
    RegisteredToolNamespace, RegisteredToolProxyRecipe, RegisteredToolRetryPosture,
    RegisteredToolSelection, RegisteredToolSnapshot, RegisteredToolTransport,
    RegisteredToolTransportSupport,
};
use swallowtail_testkit::{fixture_protocol_version, fixture_schema, fixture_snapshot_input};

const RECONCILE: &str = "mcp__swallowtail-registered-tools__desktop_reconcile";
/// Declared in the same snapshot, but not selected.
const READ_NOTE: &str = "mcp__swallowtail-registered-tools__desktop_read-note";

fn tool_id(local_name: &str) -> RegisteredToolId {
    RegisteredToolId::new(
        RegisteredToolNamespace::new("desktop").unwrap(),
        RegisteredToolLocalName::new(local_name).unwrap(),
    )
}

/// One carrier per attachment this route's carrier admits, each selecting only
/// `desktop/reconcile` from a snapshot that also declares `desktop/read-note`.
fn carriers() -> [ClaudeAgentSdkRegisteredToolCarrier; 2] {
    let executable = ExecutableRef::new("fixture.courier").unwrap();
    let environment = EnvironmentRef::new("fixture.environment").unwrap();
    let mut input = fixture_snapshot_input(&ExecutionHostId::new("fixture.host").unwrap());
    input.declarations = ["reconcile", "read-note"]
        .map(|local_name| {
            RegisteredToolDeclaration::new(
                tool_id(local_name),
                RegisteredToolExecutionKind::Mcp,
                fixture_schema("1", "sha256:input", r#"{"type":"object"}"#),
                fixture_schema("1", "sha256:output", r#"{"type":"object"}"#),
                RegisteredToolEffectPosture::Mutating,
                RegisteredToolRetryPosture::ConsumerRetryable,
                RegisteredToolBounds::ceiling(),
            )
            .unwrap()
        })
        .into();
    input.transports.push(
        RegisteredToolTransportSupport::new(
            RegisteredToolTransport::PrivateLoopbackHttp,
            [fixture_protocol_version()],
        )
        .unwrap(),
    );
    input.executable_recipes = vec![executable.clone()];
    input.environment_recipes = vec![environment.clone()];
    let snapshot = Arc::new(RegisteredToolSnapshot::new(input).unwrap());
    let select = |transport| {
        RegisteredToolSelection::new(
            Arc::clone(&snapshot),
            [tool_id("reconcile")],
            transport,
            fixture_protocol_version(),
        )
        .unwrap()
    };
    let proxy = select(RegisteredToolTransport::PrivateLoopbackHttp)
        .with_attachment(RegisteredToolAttachment::MediatedStdioProxy)
        .with_proxy_recipe(
            RegisteredToolProxyRecipe::new(executable, environment, REGISTERED_TOOL_PROXY_WIRE_TAG)
                .unwrap(),
        );
    [select(RegisteredToolTransport::HostMediatedCallback), proxy]
        .map(|selection| ClaudeAgentSdkRegisteredToolCarrier::new(&selection).unwrap())
}

fn projection(carrier: Option<ClaudeAgentSdkRegisteredToolCarrier>) -> SdkActivityProjection {
    SdkActivityProjection::new(RuntimeTurnId::new("turn-1").unwrap(), carrier.map(Arc::new))
}

fn start(projection: &mut SdkActivityProjection, call_id: &str, name: &str) -> ActivityObservation {
    let mut observed = projection
        .project(&ClaudeAgentSdkEvent::ToolStarted {
            call_id: call_id.to_owned(),
            name: name.to_owned(),
        })
        .unwrap();
    assert_eq!(observed.len(), 1);
    observed.remove(0)
}

#[test]
fn only_an_exact_selected_name_is_consumer_owned_on_either_carrier_transport() {
    for carrier in carriers() {
        let mut projection = projection(Some(carrier));
        let names = [
            (RECONCILE, ActivityKind::ConsumerOwnedTool),
            (READ_NOTE, ActivityKind::ProviderOwnedTool),
            ("Read", ActivityKind::ProviderOwnedTool),
            ("mcp__fixture__search", ActivityKind::ProviderOwnedTool),
            (
                "mcp__fixture__desktop_reconcile",
                ActivityKind::ProviderOwnedTool,
            ),
            (
                "mcp__swallowtail-registered-tools__desktop_reconcile2",
                ActivityKind::ProviderOwnedTool,
            ),
            (
                "mcp__swallowtail-registered-tools__desktop_recon",
                ActivityKind::ProviderOwnedTool,
            ),
            (
                "mcp__swallowtail-registered-tools__Desktop_reconcile",
                ActivityKind::ProviderOwnedTool,
            ),
            (
                "mcp__swallowtail-registered-tools__desktop/reconcile",
                ActivityKind::ProviderOwnedTool,
            ),
            (
                " mcp__swallowtail-registered-tools__desktop_reconcile",
                ActivityKind::ProviderOwnedTool,
            ),
            (
                "mcp__swallowtail-registered-tools__",
                ActivityKind::ProviderOwnedTool,
            ),
            ("desktop_reconcile", ActivityKind::ProviderOwnedTool),
            ("desktop/reconcile", ActivityKind::ProviderOwnedTool),
        ];
        for (index, (name, kind)) in names.into_iter().enumerate() {
            let started = start(&mut projection, &format!("call-{index}"), name);
            assert_eq!(started.kind(), &kind, "{name}");
            assert_eq!(started.label().map(ActivityLabel::as_str), Some(name));
        }
    }
}

#[test]
fn without_a_selection_the_reserved_spelling_stays_provider_owned() {
    let started = start(&mut projection(None), "call-1", RECONCILE);
    assert_eq!(started.kind(), &ActivityKind::ProviderOwnedTool);
    assert_eq!(started.label().map(ActivityLabel::as_str), Some(RECONCILE));
}

#[test]
fn turn_settlement_keeps_identity_and_does_not_repeat_a_finished_call() {
    for status in [
        ActivityStatus::Completed,
        ActivityStatus::Failed,
        ActivityStatus::Cancelled,
    ] {
        let [_, carrier] = carriers();
        let mut projection = projection(Some(carrier));
        start(&mut projection, "finished", RECONCILE);
        let open = start(&mut projection, "open", RECONCILE);
        projection
            .project(&ClaudeAgentSdkEvent::ToolEnded {
                call_id: "finished".to_owned(),
                failed: false,
            })
            .unwrap();
        let settled = projection.complete(status).unwrap();
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].key(), open.key());
        assert_eq!(settled[0].kind(), &ActivityKind::ConsumerOwnedTool);
        assert_eq!(settled[0].label(), open.label());
        assert_eq!(
            settled[0].provider_activity_ref(),
            open.provider_activity_ref()
        );
        assert_eq!(settled[0].status(), status);
        assert!(projection.complete(status).unwrap().is_empty());
    }
}
