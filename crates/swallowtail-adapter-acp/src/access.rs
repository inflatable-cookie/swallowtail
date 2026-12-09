use crate::AcpHarness;
use swallowtail_core::{
    AccessProfile, AccessProfileId, AccessRequirement, CredentialMechanism, CredentialRef,
    CredentialState, EndpointAudience, EndpointAuthorization, EntitlementMetering,
    EntitlementState, PreflightPlan, RuntimeReadiness, SupportAuthority,
};

pub(crate) struct AccessPolicy {
    pub audience: &'static str,
    pub profile_label: &'static str,
    pub policy_id: &'static str,
    pub fixed_profile_id: Option<&'static str>,
    pub mechanism: CredentialMechanism,
    pub metering: EntitlementMetering,
    pub authority: SupportAuthority,
    pub requires_credential_reference: bool,
    pub session_requirements: fn(AccessProfileId, SupportAuthority) -> AccessRequirement,
}

impl AccessPolicy {
    pub(crate) const fn local(
        audience: &'static str,
        profile_label: &'static str,
        policy_id: &'static str,
    ) -> Self {
        Self {
            audience,
            profile_label,
            policy_id,
            fixed_profile_id: None,
            mechanism: CredentialMechanism::LocalUnauthenticated,
            metering: EntitlementMetering::Unknown,
            authority: SupportAuthority::ProviderSupported,
            requires_credential_reference: false,
            session_requirements: |id, authority| {
                ready_access(id, CredentialState::NotRequired, authority)
            },
        }
    }

    pub(crate) const fn api_key(
        audience: &'static str,
        profile_label: &'static str,
        policy_id: &'static str,
    ) -> Self {
        Self {
            audience,
            profile_label,
            policy_id,
            fixed_profile_id: None,
            mechanism: CredentialMechanism::ApiKey,
            metering: EntitlementMetering::PayAsYouGo,
            authority: SupportAuthority::ProviderSupported,
            requires_credential_reference: true,
            session_requirements: |id, authority| {
                ready_access(id, CredentialState::Ready, authority)
            },
        }
    }

    pub(crate) const fn local_with_metering(
        audience: &'static str,
        profile_label: &'static str,
        policy_id: &'static str,
        metering: EntitlementMetering,
    ) -> Self {
        Self {
            audience,
            profile_label,
            policy_id,
            fixed_profile_id: None,
            mechanism: CredentialMechanism::LocalUnauthenticated,
            metering,
            authority: SupportAuthority::ProviderSupported,
            requires_credential_reference: false,
            session_requirements: |id, authority| {
                ready_access(id, CredentialState::NotRequired, authority)
            },
        }
    }

    pub(crate) const fn maintainer_subscription(
        audience: &'static str,
        profile_label: &'static str,
        policy_id: &'static str,
    ) -> Self {
        Self {
            audience,
            profile_label,
            policy_id,
            fixed_profile_id: None,
            mechanism: CredentialMechanism::LocalUnauthenticated,
            metering: EntitlementMetering::SubscriptionAllowance,
            authority: SupportAuthority::IntegrationMaintainerSupported,
            requires_credential_reference: false,
            session_requirements: |id, authority| {
                ready_access(id, CredentialState::NotRequired, authority)
            },
        }
    }

    pub(crate) const fn with_authority(mut self, authority: SupportAuthority) -> Self {
        self.authority = authority;
        self
    }
    #[expect(
        clippy::expect_used,
        reason = "constructor input is a static literal that always satisfies its checks"
    )]
    fn profile(&self, id: AccessProfileId) -> AccessProfile {
        let id = match self.fixed_profile_id {
            Some(id) => AccessProfileId::new(id).expect("static access profile id is valid"),
            None => id,
        };
        AccessProfile::new(
            id,
            self.mechanism.clone(),
            self.metering.clone(),
            EndpointAudience::new(self.audience).expect("static audience is valid"),
            self.authority,
        )
    }

    fn matches_identity(
        &self,
        id: &AccessProfileId,
        mechanism: &CredentialMechanism,
        reference: Option<&CredentialRef>,
        audience: &EndpointAudience,
    ) -> bool {
        self.fixed_profile_id
            .is_none_or(|expected| expected == id.as_str())
            && mechanism == &self.mechanism
            && reference.is_some() == self.requires_credential_reference
            && audience.as_str() == self.audience
    }

    pub(crate) fn admits_profile(&self, profile: &AccessProfile) -> bool {
        self.matches_identity(
            profile.id(),
            profile.credential_mechanism(),
            profile.credential_reference(),
            profile.endpoint_audience(),
        ) && profile.entitlement_metering() == &self.metering
            && profile.support_authority() == self.authority
    }

    pub(crate) fn requirement(&self, profile_id: &AccessProfileId) -> AccessRequirement {
        (self.session_requirements)(profile_id.clone(), self.authority)
    }

    pub(crate) fn admits_plan(&self, plan: &PreflightPlan) -> bool {
        if !self.matches_identity(
            plan.access_profile_id(),
            plan.credential_mechanism(),
            plan.credential_reference(),
            plan.endpoint_audience(),
        ) {
            return false;
        }
        let required = self.requirement(plan.access_profile_id());
        let status = plan.access_status();
        status.profile_id() == required.profile_id()
            && status.support_authority() == self.authority
            && required.accepts_support_authority(status.support_authority())
            && required.accepts_credential(status.credential())
            && required.accepts_entitlement(status.entitlement())
            && required.accepts_endpoint_authorization(status.endpoint_authorization())
            && required.accepts_runtime_readiness(status.runtime_readiness())
    }
}

pub(crate) fn ready_access(
    id: AccessProfileId,
    credential: CredentialState,
    authority: SupportAuthority,
) -> AccessRequirement {
    AccessRequirement::new(id)
        .with_credential_states([credential])
        .with_entitlement_states([EntitlementState::Available])
        .with_endpoint_authorizations([EndpointAuthorization::Allowed])
        .with_runtime_readiness([RuntimeReadiness::Ready])
        .with_support_authorities([authority])
}

impl AcpHarness {
    /// Returns the endpoint audience admitted by the descriptor.
    #[must_use]
    pub const fn access_audience(&self) -> &'static str {
        self.access.audience
    }

    /// Builds the descriptor's profile using its fixed identity or the supplied id.
    ///
    /// If the descriptor requires credentials, bind the opaque host reference to
    /// the returned profile before preparation.
    #[must_use]
    pub fn access_profile(&self, id: AccessProfileId) -> AccessProfile {
        self.access.profile(id)
    }
}
