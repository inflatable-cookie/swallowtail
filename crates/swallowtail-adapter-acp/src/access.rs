use crate::AcpHarness;
use swallowtail_core::{
    AccessProfile, AccessProfileId, CredentialMechanism, EndpointAudience, EntitlementMetering,
    PreflightPlan, SupportAuthority,
};

pub(crate) struct AmbientAccess {
    pub audience: &'static str,
    pub profile_label: &'static str,
    pub policy_id: &'static str,
}

impl AmbientAccess {
    fn matches(
        &self,
        mechanism: &CredentialMechanism,
        has_credential_reference: bool,
        audience: &EndpointAudience,
    ) -> bool {
        mechanism == &CredentialMechanism::LocalUnauthenticated
            && !has_credential_reference
            && audience.as_str() == self.audience
    }

    pub fn admits_profile(&self, profile: &AccessProfile) -> bool {
        self.matches(
            profile.credential_mechanism(),
            profile.credential_reference().is_some(),
            profile.endpoint_audience(),
        ) && profile.entitlement_metering() == &EntitlementMetering::Unknown
            && profile.support_authority() == SupportAuthority::ProviderSupported
    }

    pub fn admits_plan(&self, plan: &PreflightPlan) -> bool {
        self.matches(
            plan.credential_mechanism(),
            plan.credential_reference().is_some(),
            plan.endpoint_audience(),
        )
    }
}

impl AcpHarness {
    /// Returns the provider-owned local-state audience.
    #[must_use]
    pub const fn access_audience(&self) -> &'static str {
        self.access.audience
    }

    /// Builds the harness's local-state profile. Credentials stay host-owned.
    #[must_use]
    pub fn access_profile(&self, id: AccessProfileId) -> AccessProfile {
        AccessProfile::new(
            id,
            CredentialMechanism::LocalUnauthenticated,
            EntitlementMetering::Unknown,
            EndpointAudience::new(self.access.audience).expect("static audience is valid"),
            SupportAuthority::ProviderSupported,
        )
    }
}
