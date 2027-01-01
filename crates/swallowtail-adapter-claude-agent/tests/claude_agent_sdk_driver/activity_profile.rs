use crate::host_id;
use crate::sdk_support::{SdkFixtureHost, SdkScenario, preparation};
use swallowtail_adapter_claude_agent::sdk::{
    CLAUDE_AGENT_SDK_WIRE, ClaudeAgentSdkPackageNativePair, prepare_claude_agent_sdk_session,
};
use swallowtail_core::{
    ActivityContentStream, ActivityCorrelationKind, ActivityDisclosure, ActivityKindClass,
    ActivityLifecycleFidelity, ActivityUnknownEventPosture, Capability, CapabilityConstraint,
    ObservableActivityAvailability, OperationShape,
};
use swallowtail_runtime::{PreparationStage, SessionOptions};

#[test]
fn ordinary_prepared_profiles_follow_the_exact_maintained_pair() {
    let host = host_id("claude-agent-sdk.fixture.activity-profile");
    let mut prior_package_behavior = None;
    for sdk in ["0.3.293", "0.3.319", "0.3.356"] {
        let pair = ClaudeAgentSdkPackageNativePair::from_package_version(sdk).unwrap();
        let prepared = prepare_claude_agent_sdk_session(
            preparation(host.clone()).with_package_native_pair(pair),
            SessionOptions::default(),
        )
        .unwrap();
        let evidence = prepared.evidence();
        let activity = evidence.observable_activity();
        assert!(evidence.matches_plan(prepared.plan()));
        assert_eq!(
            evidence.binding().transport_family().as_str(),
            CLAUDE_AGENT_SDK_WIRE
        );
        assert_eq!(
            evidence.binding().operation_shape(),
            OperationShape::InteractiveSession
        );
        assert_eq!(
            activity.availability(),
            ObservableActivityAvailability::Available
        );
        assert_eq!(
            activity.unknown_event_posture(),
            ActivityUnknownEventPosture::FailClosed
        );
        assert!(
            prepared
                .plan()
                .supports_capability_requirement(&activity.capability_requirement().unwrap())
        );
        assert_eq!(
            activity.kinds().map(|kind| kind.kind()).collect::<Vec<_>>(),
            [
                ActivityKindClass::AssistantMessage,
                ActivityKindClass::ProviderOwnedTool
            ],
        );
        for kind in activity.kinds() {
            assert_eq!(
                kind.lifecycle(),
                ActivityLifecycleFidelity::CompleteLifecycle
            );
            assert_eq!(kind.content_streams().len(), 0);
            assert_eq!(kind.correlations().len(), 0);
            assert!(!kind.task_list_snapshots());
        }
        assert_eq!(
            activity.disclosure(ActivityKindClass::AssistantMessage),
            ActivityDisclosure::IdentityAndLifecycleOnly
        );
        assert_eq!(
            activity.disclosure(ActivityKindClass::ProviderOwnedTool),
            ActivityDisclosure::ProviderDisplayContent
        );
        assert_eq!(activity.interface_basis().len(), 5);
        for (basis, compatibility) in activity
            .interface_basis()
            .zip(evidence.interface_compatibility())
        {
            assert_eq!(basis.axis(), compatibility.binding().axis());
            assert_eq!(
                Some(basis.behavior_revision()),
                compatibility.assessment().behavior_revision()
            );
            if compatibility.binding().axis().as_str() == "claude-agent.sdk.package" {
                assert_eq!(
                    compatibility.binding().version().as_str(),
                    pair.package_version()
                );
                let revision = basis.behavior_revision().clone();
                if let Some(previous) = prior_package_behavior.replace(revision.clone()) {
                    assert_eq!(previous == revision, sdk == "0.3.356");
                }
            }
            if compatibility.binding().axis().as_str() == "claude-agent.sdk.native" {
                assert_eq!(
                    compatibility.binding().version().as_str(),
                    pair.native_version()
                );
            }
        }
        assert!(
            prepared
                .plan()
                .requirements()
                .capabilities()
                .any(|requirement| requirement.capability() == Capability::StreamingEvents)
        );
    }
    assert!(ClaudeAgentSdkPackageNativePair::from_package_version("0.3.999").is_none());
}

#[test]
fn unsatisfied_activity_constraints_fail_preflight_without_host_effects() {
    use ActivityKindClass::{AssistantMessage, ConsumerOwnedTool, ProviderOwnedTool};
    use CapabilityConstraint::{
        ObservableActivityContentStream, ObservableActivityCorrelation, ObservableActivityKind,
        ObservableActivityUnknownEventPosture,
    };
    let host = host_id("claude-agent-sdk.fixture.activity-constraints");
    let fixture = SdkFixtureHost::new(SdkScenario::Complete);
    let _services = fixture.services(host.clone());

    for constraint in [
        ObservableActivityKind(ConsumerOwnedTool),
        ObservableActivityKind(ActivityKindClass::ReasoningSummary),
        ObservableActivityContentStream(AssistantMessage, ActivityContentStream::FinalAnswerText),
        ObservableActivityCorrelation(ProviderOwnedTool, ActivityCorrelationKind::Callback),
        ObservableActivityUnknownEventPosture(ActivityUnknownEventPosture::PreserveNamespaced),
    ] {
        let Err(error) = prepare_claude_agent_sdk_session(
            preparation(host.clone()).with_observable_activity_constraints([constraint]),
            SessionOptions::default(),
        ) else {
            panic!("unsupported activity must fail during preparation");
        };
        assert_eq!(error.stage(), PreparationStage::Preflight);
        assert_eq!(
            error.diagnostic().safe().code(),
            "swallowtail.prepared_operation.activity_constraint_mismatch"
        );
    }
    assert_eq!(fixture.credential_acquisitions(), 0);
    assert_eq!(fixture.resource_resolutions(), 0);
    assert!(fixture.inputs().is_empty());
}
