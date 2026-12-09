#![allow(
    dead_code,
    reason = "shared test support: each test target compiles it and uses a subset"
)]

#[path = "consumer_route_projection/assembly.rs"]
mod assembly;
#[path = "consumer_route_projection/assembly_support.rs"]
mod assembly_support;
use crate::support::discovery as discovery_support;
#[path = "consumer_route_projection/posture.rs"]
mod posture;
use crate::support;

use discovery_support::DiscoveryHost;
use futures_executor::block_on;
use std::collections::BTreeSet;
use support::{FixtureHost, Scenario};
use swallowtail_adapter_acp::{
    AcpPreparationInput, AcpPreparationProbe, AcpSessionProfileInput, GOOSE, prepare_acp,
};
use swallowtail_core::{
    AccessProfileId, AccessStatus, ConfiguredInstanceId, CredentialState, EndpointAuthorization,
    EntitlementState, ExecutionHostId, InstanceRevision, InterfaceVersionAxis, OperationShape,
    RuntimeReadiness, SupportAuthority,
};
use swallowtail_runtime::{
    ConsumerRouteActorPosture, ConsumerRouteAvailability, ConsumerRouteFeatureId,
    ConsumerRouteLifecycle, ConsumerRouteProjectionContribution, ConsumerRouteProjectionSourceId,
    ConsumerRouteRowIdentity, ConsumerRouteStateSupport, ConsumerRouteSupportPosture, Deadline,
    DiscoveryCancellation, EnvironmentRef, ExecutableRef, InstalledExecutableTarget,
    MonotonicInstant, PreparationFailure, PreparedAccessEvidence, RequestId, ScopeId,
    WorkingResourceRef,
};

#[test]
fn exact_six_rows_and_three_negative_ledger_entries_are_proved() {
    let session = prepared_session();
    let contribution = session
        .consumer_route_projection_contribution(source("goose.projection.session"))
        .expect("session contributes");
    assert_eq!(
        contribution.applicability().operation_shape(),
        OperationShape::InteractiveSession
    );
    let ids = identities(&contribution);
    assert_eq!(ids.len(), 6);
    assert_eq!(
        ids,
        BTreeSet::from([
            "feature.activity-observation",
            "feature.cancellation-or-interruption",
            "feature.interactive-session",
            "feature.prepared-facade",
            "feature.streaming-events",
            "feature.working-resource",
        ])
    );
    for withheld in [
        "feature.model-catalogue",
        "feature.persistent-session-posture",
        "audit.no-public-route-specific-selectable-control",
    ] {
        assert!(!ids.contains(withheld));
    }
    for row in rows(&contribution) {
        assert_eq!(row.applicability(), contribution.applicability());
        assert_eq!(row.support(), ConsumerRouteSupportPosture::Supported);
        assert_eq!(row.availability(), ConsumerRouteAvailability::Available);
        assert!(matches!(
            row.identity(),
            ConsumerRouteRowIdentity::Feature(_)
        ));
        if row.identity()
            == &ConsumerRouteRowIdentity::Feature(ConsumerRouteFeatureId::ActivityObservation)
        {
            assert_eq!(
                row.lifecycle(),
                ConsumerRouteLifecycle::PostOpenObservationOnly
            );
            assert_eq!(
                row.actor_posture(),
                ConsumerRouteActorPosture::ObservationOnly
            );
            assert_eq!(
                row.state_support(),
                ConsumerRouteStateSupport::descriptor_only()
            );
        }
    }
    const LEDGER: [(&str, &str, bool); 9] = [
        ("model-catalogue", "feature.model-catalogue", false),
        ("interactive-session", "feature.interactive-session", true),
        ("route-observation", "feature.streaming-events", true),
        (
            "route-capability",
            "feature.cancellation-or-interruption",
            true,
        ),
        ("route-capability", "feature.working-resource", true),
        (
            "session-lifecycle",
            "feature.persistent-session-posture",
            false,
        ),
        ("route-capability", "feature.prepared-facade", true),
        ("route-observation", "feature.activity-observation", true),
        (
            "route-selection",
            "audit.no-public-route-specific-selectable-control",
            false,
        ),
    ];
    assert_eq!(LEDGER.iter().filter(|row| row.2).count(), 6);
    assert_eq!(LEDGER.iter().filter(|row| !row.2).count(), 3);
    assert_eq!(
        LEDGER
            .iter()
            .map(|(shape, semantic, _)| {
                (
                    "goose.acp".to_owned(),
                    (*shape).to_owned(),
                    (*semantic).to_owned(),
                )
            })
            .collect::<BTreeSet<_>>(),
        census_tuples()
    );
    let emitted = LEDGER
        .iter()
        .filter(|row| row.2)
        .map(|(shape, semantic, _)| {
            (
                "goose.acp".to_owned(),
                (*shape).to_owned(),
                (*semantic).to_owned(),
            )
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(posture::observed_tuples(&contribution), emitted);
}

fn prepared_session() -> swallowtail_adapter_acp::AcpPreparedSession {
    prepared_session_at("goose.projection.instance", "1", ready_status())
        .expect("Goose session prepares")
}

fn prepared_session_at(
    instance_id: &str,
    revision: &str,
    status: AccessStatus,
) -> Result<swallowtail_adapter_acp::AcpPreparedSession, PreparationFailure> {
    let host_id = ExecutionHostId::new("fixture.projection.local").expect("host");
    let discovery = DiscoveryHost::new(GOOSE.latest_qualified_release().expect("goose qualified"));
    let operation = FixtureHost::new(&GOOSE, Scenario::Success);
    let services = discovery.services(host_id.clone()).with_working_resource(
        operation
            .services(host_id.clone())
            .working_resource()
            .expect("resource service")
            .clone(),
    );
    let integration = block_on(prepare_acp(
        &GOOSE,
        AcpPreparationInput::new(
            ConfiguredInstanceId::new(instance_id).expect("instance"),
            InstanceRevision::new(revision).expect("revision"),
            host_id,
            InstalledExecutableTarget::new(
                ExecutableRef::new(format!("/fixture/bin/{}", GOOSE.executable_name()))
                    .expect("executable"),
                InterfaceVersionAxis::new(GOOSE.release_axis()).expect("axis"),
            ),
            EnvironmentRef::new("goose.projection.isolated").expect("environment"),
            GOOSE.access_profile(
                AccessProfileId::new("goose.projection.local-config").expect("profile"),
            ),
            PreparedAccessEvidence::caller_asserted(status),
        ),
        AcpPreparationProbe::new(
            RequestId::new("goose.projection.probe").expect("request"),
            ScopeId::new("goose.projection.probe").expect("scope"),
            Deadline::at(MonotonicInstant::from_ticks(1_000)),
            DiscoveryCancellation::new(),
        ),
        services,
    ))?;
    integration.prepare_session(AcpSessionProfileInput::new(
        RequestId::new("goose.projection.session").expect("request"),
        WorkingResourceRef::new("goose.projection.workspace").expect("resource"),
    ))
}

fn evidence() -> PreparedAccessEvidence {
    PreparedAccessEvidence::caller_asserted(ready_status())
}

fn ready_status() -> AccessStatus {
    AccessStatus::new(
        AccessProfileId::new("goose.projection.local-config").expect("profile"),
        CredentialState::NotRequired,
        EntitlementState::Available,
        EndpointAuthorization::Allowed,
        RuntimeReadiness::Ready,
        SupportAuthority::ProviderSupported,
    )
}

fn identities(contribution: &ConsumerRouteProjectionContribution) -> BTreeSet<&'static str> {
    rows(contribution).map(identity_name).collect()
}

fn identity_name(row: &swallowtail_runtime::ConsumerRouteProjectionRow) -> &'static str {
    match row.identity() {
        ConsumerRouteRowIdentity::Feature(feature) => match feature {
            ConsumerRouteFeatureId::InteractiveSession => "feature.interactive-session",
            ConsumerRouteFeatureId::StreamingEvents => "feature.streaming-events",
            ConsumerRouteFeatureId::CancellationOrInterruption => {
                "feature.cancellation-or-interruption"
            }
            ConsumerRouteFeatureId::WorkingResource => "feature.working-resource",
            ConsumerRouteFeatureId::ActivityObservation => "feature.activity-observation",
            ConsumerRouteFeatureId::PreparedFacade => "feature.prepared-facade",
            other => panic!("unexpected feature {other:?}"),
        },
        other => panic!("no selectable control is admitted: {other:?}"),
    }
}

fn rows(
    contribution: &ConsumerRouteProjectionContribution,
) -> impl Iterator<Item = &swallowtail_runtime::ConsumerRouteProjectionRow> {
    contribution
        .selection_rows()
        .chain(contribution.session_start_rows())
        .chain(contribution.active_session_rows())
}

fn source(value: &str) -> ConsumerRouteProjectionSourceId {
    ConsumerRouteProjectionSourceId::new(value).expect("source")
}

fn census_tuples() -> BTreeSet<(String, String, String)> {
    include_str!("fixtures/consumer-route-projection-census.csv")
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut fields = line.split(',');
            let route = fields.next()?;
            let shape = fields.next()?;
            let semantic = fields.next()?;
            (route == "goose.acp")
                .then(|| (route.to_owned(), shape.to_owned(), semantic.to_owned()))
        })
        .collect()
}
