//! Pre-prompt auth evidence for one launched Claude Agent SDK session.

use swallowtail_core::{AccessProfileId, ConfiguredInstanceId, EntitlementMetering, PreflightPlan};

/// What the SDK account snapshot of one launch said about an API-key source.
///
/// No member is evidence of effective billing.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum ClaudeAgentSdkApiKeySource {
    /// The snapshot carried no key source.
    NotReported,
    /// The snapshot said no API key was in use. Bearer-token and third-party
    /// auth report the same, so this is not evidence of Claude plan auth.
    NoneReported,
    /// The snapshot named an API-key source. The provider's label is withheld
    /// and not interpreted.
    Named,
    /// The value was malformed, or the sidecar supplied no usable evidence.
    Inconclusive,
}

impl ClaudeAgentSdkApiKeySource {
    /// Reads the sidecar's closed tag. The unrecognized value is discarded.
    pub(crate) fn from_wire(tag: Option<&str>) -> Self {
        match tag {
            Some("not_reported") => Self::NotReported,
            Some("none") => Self::NoneReported,
            Some("named") => Self::Named,
            _ => Self::Inconclusive,
        }
    }
}

/// What one launch shows about its auth before any prompt is sent.
///
/// The record separates the profile the host selected, the auth evidence
/// observed on this launch, and effective billing. It is a snapshot taken at
/// open or resume and is never refreshed. It carries no raw provider label,
/// account identity, or credential reference, and it changes no admission:
/// whether to prompt is the host's decision.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClaudeAgentSdkAuthEvidence {
    instance_id: ConfiguredInstanceId,
    access_profile_id: AccessProfileId,
    api_key_source: ClaudeAgentSdkApiKeySource,
}

impl ClaudeAgentSdkAuthEvidence {
    pub(crate) fn new(plan: &PreflightPlan, api_key_source: ClaudeAgentSdkApiKeySource) -> Self {
        Self {
            instance_id: plan.instance_id().clone(),
            access_profile_id: plan.access_profile_id().clone(),
            api_key_source,
        }
    }

    /// Returns the configured instance this launch was prepared for.
    #[must_use]
    pub const fn instance_id(&self) -> &ConfiguredInstanceId {
        &self.instance_id
    }

    /// Returns the access profile the host selected. Selection does not show
    /// which auth the native process used.
    #[must_use]
    pub const fn access_profile_id(&self) -> &AccessProfileId {
        &self.access_profile_id
    }

    /// Returns the key source observed on this launch.
    #[must_use]
    pub const fn api_key_source(&self) -> ClaudeAgentSdkApiKeySource {
        self.api_key_source
    }

    /// Returns the effective billing source, which is always
    /// [`EntitlementMetering::Unknown`] on the maintained SDK pairs.
    ///
    /// The SDK offers no supported pre-prompt billing signal. Neither a
    /// first-party backend, a plan label, a missing key, nor a named key source
    /// establishes how a later request is billed.
    #[must_use]
    pub const fn effective_metering(&self) -> EntitlementMetering {
        EntitlementMetering::Unknown
    }
}
