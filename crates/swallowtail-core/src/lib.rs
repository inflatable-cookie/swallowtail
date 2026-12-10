//! Provider-neutral records shared by Swallowtail adapters and consumers.
//!
//! This crate contains no execution traits, transport, process management, or
//! consumer product concepts.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod access;
mod capability;
mod connection_lifecycle;
mod diagnostic;
mod event;
mod failure;
mod harness_configuration;
mod harness_mode;
mod harness_rpc;
mod identity;
mod installed_executable;
mod instance;
mod interface_version;
mod model;
mod model_catalog;
mod observable_activity;
mod preflight;
mod provider_reference;
mod provider_session_catalogue;
mod provider_session_management;
mod registration;
mod remote_acp;
mod requirement;
mod runtime_identity;
mod session_access;
mod session_provider_state;
pub mod sync;
mod text_identity;
mod watcher;

pub use access::{
    AccessProfile, AccessStatus, CredentialMechanism, CredentialState, EndpointAuthorization,
    EntitlementMetering, EntitlementState, RuntimeReadiness, SupportAuthority,
};
pub use capability::{Capability, CapabilityManifest, UnsupportedCapability};
pub use connection_lifecycle::{
    AddableRouteAvailability, AddableRouteDescriptor, AddableRouteId,
    AddableRouteMissingRequirement, AdmittedInstanceRecord, AuthenticatedSubjectObservation,
    ConfigFieldDescriptor, ConfigFieldId, ConfigFieldKind, CredentialFieldDescriptor,
    CredentialFieldId, CredentialFieldVisibility, FieldLabel, InstanceEnablement, InstanceLabel,
    InstanceUpdateObservation, InvalidInstanceUpdateObservation, OverlayMarker, RouteTopology,
    SubjectDisclosure,
};
pub use diagnostic::{Diagnostic, SafeDiagnostic, ValueRequired};
pub use event::{
    EventEnvelope, EventKind, ExtensionNamespace, ExtensionPolicy, ExtensionRejected,
    ProviderExtension,
};
pub use failure::{FailureClassification, FailureKind, FailureOrigin, FailureRecovery};
pub use harness_configuration::HarnessConfigurationPosture;
pub use harness_mode::HarnessMode;
pub use harness_rpc::{
    HarnessBackgroundAction, HarnessConfigurationSource, HarnessMessageClass, HarnessRpcPolicy,
    HarnessSchedulingBounds,
};
pub use identity::{AdapterId, AdapterIdentity, AdapterVersion};
pub use installed_executable::{
    InstalledExecutableCompatibility, InstalledExecutableObservation,
    InvalidInstalledExecutableObservation,
};
pub use instance::{ConfiguredInstance, ConfiguredInstanceBuilder, ModelRoute};
pub use interface_version::{
    InterfaceBehaviorRevision, InterfaceCompatibilityAssessment, InterfaceCompatibilityClaim,
    InterfaceCompatibilityClaimId, InterfaceCompatibilityMatch, InterfaceNewerVersionPosture,
    InterfaceSupportStatus, InterfaceUnverifiedNewer, InterfaceVersion, InterfaceVersionAxis,
    InterfaceVersionBinding, InterfaceVersionScheme, InterfaceVersionSegment,
    InvalidInterfaceCompatibilityClaim, SemanticVersionPolicy,
};
pub use model::{
    ModelCatalogEntry, ModelId, ModelMetadata, ModelTokenLimits, ProviderId, ReasoningMetadata,
    ReasoningMode,
};
pub use model_catalog::ModelCatalogObservations;
pub use observable_activity::{
    ActivityContentStream, ActivityCorrelationKind, ActivityDisclosure, ActivityInterfaceBasis,
    ActivityKindClass, ActivityKindProfile, ActivityLifecycleFidelity, ActivityUnknownEventPosture,
    InvalidObservableActivityProfile, ObservableActivityAvailability, ObservableActivityProfile,
    SubagentControlActionKind, SubagentObservationFidelity,
};
pub use preflight::{
    PreflightContext, PreflightDimension, PreflightFailure, PreflightPlan, StalePreflightPlan,
    preflight,
};
pub use provider_reference::{
    InvalidProviderActivityRef, ProviderActivityRef, ProviderRequestRef,
    ProviderRequestRepresentation, SessionRef, TurnRef,
};
pub use provider_session_catalogue::{
    InvalidProviderSessionCatalogueRecord, InvalidProviderSessionCatalogueRecordKind,
    ProviderSessionActivityState, ProviderSessionCatalogueBounds, ProviderSessionDiscoveryScope,
    ProviderSessionDisplayContent, ProviderSessionImportAvailability,
    ProviderSessionImportUnavailableReason,
};
pub use provider_session_management::{
    ProviderSessionActivityEvidence, ProviderSessionAffectedScope, ProviderSessionBindingOrigin,
    ProviderSessionCancellationPosture, ProviderSessionDeletionStrength,
    ProviderSessionEffectTruth, ProviderSessionInitialStateRequirement,
    ProviderSessionInterfaceCompatibility, ProviderSessionLifecycleState,
    ProviderSessionManagementAction, ProviderSessionManagementEffect,
};
pub use registration::{
    DiscoveryAction, DiscoveryOutcome, DiscoveryStatus, DriverDescriptor, InstallGuidance,
    SignInAction,
};
pub use remote_acp::{
    InvalidRemoteAcpRequirements, REMOTE_ACP_WIRE_VERSION, RemoteAcpAffinityPolicy,
    RemoteAcpConnectionBounds, RemoteAcpCoreSdkVersion, RemoteAcpRequirements,
    RemoteAcpRfdRevision, RemoteAcpRfdStatus, RemoteAcpTransport, RemoteAcpTransportSdkVersion,
    RemoteAcpVersionEvidence,
};
pub use requirement::{
    AccessRequirement, CancellationScope, CapabilityConstraint, CapabilityProfile,
    CapabilityRequirement, NamedCapabilityConstraint, OperationDetachmentScope,
    OperationRequirements, StructuredOutputEnforcement,
};
pub use runtime_identity::{
    AccessProfileId, ConfigFieldRef, ConfiguredInstanceId, CredentialRef, DriverRole,
    EndpointAudience, ExecutionHostId, ExecutionLayer, HostServiceKind, IdiomSourceRef,
    InstanceOwnership, InstancePolicyId, InstanceRevision, InstanceTargetRef, IntegrationFamilyId,
    ModelRouteId, ModelRouteRevision, OperationShape, ProtocolFacadeId, TransportFamilyId,
};
pub use session_access::{
    ExternalNetworkPolicy, ExternalSearchPolicy, FilesystemBoundary, HarnessIsolation,
    IncompatibleSessionAccessPolicy, ProviderApprovalPolicy, ProviderRequestHandling,
    ProviderRequestPolicy, ResourceAccess, ResourceRepresentation, SessionAccessPolicy,
};
pub use session_provider_state::SessionProviderStatePolicy;
pub use watcher::{
    DEFAULT_MAX_WATCHERS_PER_TURN, InvalidWatcherRecord, MAX_WATCHER_ID_BYTES,
    MAX_WATCHER_OPERATION_DATA_BYTES, MAX_WATCHER_OWNING_TURN_BYTES, MAX_WATCHER_SUMMARY_BYTES,
    WatcherCleanupCause, WatcherId, WatcherLifecyclePhase, WatcherOperationData, WatcherOwningTurn,
    WatcherRequester, WatcherRevision, WatcherSummary, WatcherTerminalCause,
};
