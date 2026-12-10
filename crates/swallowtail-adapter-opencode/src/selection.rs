use swallowtail_core::{
    InterfaceBehaviorRevision, InterfaceCompatibilityAssessment, InterfaceCompatibilityClaim,
    InterfaceCompatibilityClaimId, InterfaceNewerVersionPosture, InterfaceSupportStatus,
    InterfaceVersion, InterfaceVersionAxis, InterfaceVersionBinding, InterfaceVersionScheme,
    InterfaceVersionSegment, PreflightPlan,
};
use swallowtail_runtime::RuntimeFailure;

pub(crate) const HTTP_DRIVER_ID: &str = "swallowtail.opencode.http";
pub(crate) const HTTP_FACADE_ID: &str = "opencode-http-sse-v2";
/// Semantic-version axis reported by an attached OpenCode server.
pub const OPENCODE_SERVER_AXIS: &str = "opencode.server";
/// Oldest OpenCode server release qualified by the HTTP facade.
pub const OPENCODE_BASELINE_VERSION: &str = "2.4.5";
/// Newest OpenCode server release qualified by the HTTP facade.
pub const OPENCODE_LATEST_QUALIFIED_VERSION: &str = "2.4.6";
const MAX_SERVER_VERSION_BYTES: usize = 64;

/// Parses one exact OpenCode server semantic-version binding.
#[must_use]
pub fn opencode_server_binding(value: &str) -> Option<InterfaceVersionBinding> {
    if value.is_empty()
        || value.len() > MAX_SERVER_VERSION_BYTES
        || value.trim() != value
        || value.chars().any(char::is_control)
        || semver::Version::parse(value).is_err()
    {
        return None;
    }
    Some(InterfaceVersionBinding::new(
        axis(),
        InterfaceVersion::new(value).ok()?,
    ))
}

/// Returns the exact qualified OpenCode HTTP/SSE compatibility points.
#[must_use]
pub fn opencode_http_claim() -> InterfaceCompatibilityClaim {
    http_claim("opencode.http.server-v2", "opencode.http-sse.v2")
}

pub(crate) fn opencode_owned_http_claim() -> InterfaceCompatibilityClaim {
    http_claim(
        "opencode.http.owned-server-v2",
        "opencode.http-sse.v2.host-gateway",
    )
}

pub(crate) fn opencode_durable_owned_http_claim() -> InterfaceCompatibilityClaim {
    http_claim(
        "opencode.http.durable-owned-server-v2",
        "opencode.http-sse.v2.durable-host-gateway",
    )
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn http_claim(claim_id: &str, behavior: &str) -> InterfaceCompatibilityClaim {
    InterfaceCompatibilityClaim::new(
        InterfaceCompatibilityClaimId::new(claim_id).expect("static claim id is valid"),
        axis(),
        InterfaceVersionScheme::Semantic,
        InterfaceNewerVersionPosture::QualifiedOnly,
        [
            InterfaceVersion::new(OPENCODE_BASELINE_VERSION).expect("static version is valid"),
            InterfaceVersion::new(OPENCODE_LATEST_QUALIFIED_VERSION)
                .expect("static version is valid"),
        ]
        .map(|version| {
            InterfaceVersionSegment::exact(
                version,
                InterfaceBehaviorRevision::new(behavior)
                    .expect("static behavior revision is valid"),
                InterfaceSupportStatus::Maintained,
            )
        }),
        [],
    )
    .expect("static OpenCode claim is valid")
}

pub(crate) fn classify_plan(
    plan: &PreflightPlan,
) -> Result<InterfaceCompatibilityAssessment, RuntimeFailure> {
    Ok(qualified_plan_binding(plan)?.1)
}

pub(crate) fn qualified_plan_binding(
    plan: &PreflightPlan,
) -> Result<(&InterfaceVersionBinding, InterfaceCompatibilityAssessment), RuntimeFailure> {
    let claim = opencode_http_claim();
    let mut plan_bindings = plan
        .interface_versions()
        .filter(|binding| binding.axis() == claim.axis());
    let binding = plan_bindings.next().ok_or_else(|| {
        crate::failure::failure(
            "swallowtail.opencode.version_missing",
            "OpenCode plan is missing its exact server version",
        )
    })?;
    if plan_bindings.next().is_some() {
        return Err(crate::failure::failure(
            "swallowtail.opencode.version_ambiguous",
            "OpenCode plan contains more than one server version",
        ));
    }

    let mut required_bindings = plan
        .requirements()
        .interface_versions()
        .filter(|required| required.axis() == claim.axis());
    let required = required_bindings.next().ok_or_else(|| {
        crate::failure::failure(
            "swallowtail.opencode.version_missing",
            "OpenCode requirements are missing their exact server version",
        )
    })?;
    if required_bindings.next().is_some() || required != binding {
        return Err(crate::failure::failure(
            "swallowtail.opencode.version_ambiguous",
            "OpenCode plan and requirements do not select one server version",
        ));
    }

    let assessment = claim.assess(binding.version());
    if !assessment.is_permitted() {
        return Err(crate::failure::failure(
            "swallowtail.opencode.version_incompatible",
            "OpenCode server version is incompatible with this driver",
        ));
    }
    Ok((binding, assessment))
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn axis() -> InterfaceVersionAxis {
    InterfaceVersionAxis::new(OPENCODE_SERVER_AXIS).expect("static version axis is valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_claims_admit_only_the_shipped_points() {
        for claim in [
            opencode_http_claim(),
            opencode_owned_http_claim(),
            opencode_durable_owned_http_claim(),
        ] {
            for version in ["2.4.5", "2.4.6"] {
                assert!(matches!(
                    claim.assess(&InterfaceVersion::new(version).unwrap()),
                    InterfaceCompatibilityAssessment::Qualified(_)
                ));
            }
            for version in [
                "1.19.5",
                "2.4.4",
                "2.4.5+other",
                "2.4.6-rc.1",
                "2.4.6+other",
                "2.4.7",
            ] {
                assert_eq!(
                    claim.assess(&InterfaceVersion::new(version).unwrap()),
                    InterfaceCompatibilityAssessment::Incompatible
                );
            }
        }
    }
}
