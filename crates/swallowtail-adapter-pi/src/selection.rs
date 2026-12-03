use swallowtail_core::{
    InterfaceBehaviorRevision, InterfaceCompatibilityClaim, InterfaceCompatibilityClaimId,
    InterfaceNewerVersionPosture, InterfaceSupportStatus, InterfaceVersion, InterfaceVersionAxis,
    InterfaceVersionBinding, InterfaceVersionScheme, InterfaceVersionSegment, PreflightPlan,
};
use swallowtail_runtime::RuntimeFailure;

use crate::failure::failure;

/// Semantic-version axis reported by the installed Pi package.
pub const PI_PACKAGE_AXIS: &str = "pi.package";
/// Oldest Pi package version qualified for the RPC route.
pub const PI_PACKAGE_BASELINE_VERSION: &str = "0.80.10";
/// Newest Pi package version behaviorally qualified for the RPC route.
pub const PI_PACKAGE_LATEST_QUALIFIED_VERSION: &str = "1.8.0";

const BASELINE_BEHAVIOR: &str = "pi.rpc.strict-lf-v0.80.10";
const THINKING_USAGE_BEHAVIOR: &str = "pi.rpc.strict-lf-v0.81.0-thinking-usage";
const SUMMARY_RETRY_BEHAVIOR: &str = "pi.rpc.strict-lf-v0.81.1-summary-retry";
const BASH_CORRELATION_BEHAVIOR: &str = "pi.rpc.strict-lf-v0.82.0-bash-correlation";
const BASH_EXTENSION_BEHAVIOR: &str = "pi.rpc.strict-lf-v0.83.0-bash-extension-hook";
const MESSAGE_UPDATE_DELTA_BEHAVIOR: &str = "pi.rpc.strict-lf-v0.84.0-message-update-delta";
const COMMAND_DISPOSITION_BEHAVIOR: &str = "pi.rpc.strict-lf-v0.99.0-command-disposition";
const ABORTED_SETTLED_BEHAVIOR: &str = "pi.rpc.strict-lf-v1.1.0-aborted-settled";
const ABORTED_TOOL_PAIRS_BEHAVIOR: &str = "pi.rpc.strict-lf-v1.6.0-aborted-tool-pairs";

#[derive(Clone, Copy)]
pub(crate) struct PiRpcVersionFeatures {
    pub(crate) command_dispositions: bool,
    pub(crate) aborted_settled: bool,
}
/// Parses one exact Pi package semantic-version binding.
#[must_use]
pub fn pi_package_binding(value: &str) -> Option<InterfaceVersionBinding> {
    swallowtail_runtime::parse_semantic_version_binding(&axis(), value)
}

/// Returns the qualified Pi RPC package compatibility window.
#[must_use]
pub fn pi_rpc_claim() -> InterfaceCompatibilityClaim {
    InterfaceCompatibilityClaim::new(
        InterfaceCompatibilityClaimId::new("pi.rpc.package-window-2")
            .expect("static Pi claim id is valid"),
        axis(),
        InterfaceVersionScheme::Semantic,
        InterfaceNewerVersionPosture::AllowUnverified,
        [
            segment(
                "0.80.10",
                "0.80.10",
                BASELINE_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "0.81.0",
                "0.81.0",
                THINKING_USAGE_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "0.81.1",
                "0.81.1",
                SUMMARY_RETRY_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "0.82.0",
                "0.82.1",
                BASH_CORRELATION_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "0.83.0",
                "0.83.0",
                BASH_EXTENSION_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "0.84.0",
                "0.84.4",
                MESSAGE_UPDATE_DELTA_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "0.85.0",
                "0.85.1",
                MESSAGE_UPDATE_DELTA_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "0.86.0",
                "0.86.1",
                MESSAGE_UPDATE_DELTA_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "0.87.0",
                "0.87.1",
                MESSAGE_UPDATE_DELTA_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "0.99.0",
                "0.99.2",
                COMMAND_DISPOSITION_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "1.0.0",
                "1.0.4",
                COMMAND_DISPOSITION_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "1.1.0",
                "1.1.0",
                ABORTED_SETTLED_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "1.2.0",
                "1.2.0",
                ABORTED_SETTLED_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "1.3.0",
                "1.3.0",
                ABORTED_SETTLED_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "1.4.0",
                "1.4.0",
                ABORTED_SETTLED_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "1.5.0",
                "1.5.2",
                ABORTED_SETTLED_BEHAVIOR,
                InterfaceSupportStatus::Deprecated,
            ),
            segment(
                "1.6.0",
                "1.6.1",
                ABORTED_TOOL_PAIRS_BEHAVIOR,
                InterfaceSupportStatus::Maintained,
            ),
            segment(
                "1.7.0",
                "1.7.0",
                ABORTED_TOOL_PAIRS_BEHAVIOR,
                InterfaceSupportStatus::Maintained,
            ),
            segment(
                "1.8.0",
                "1.8.0",
                ABORTED_TOOL_PAIRS_BEHAVIOR,
                InterfaceSupportStatus::Maintained,
            ),
        ],
        [],
    )
    .expect("static Pi compatibility claim is valid")
}

pub(crate) fn validate_pi_plan_version(
    plan: &PreflightPlan,
) -> Result<PiRpcVersionFeatures, RuntimeFailure> {
    let claim = pi_rpc_claim();
    let mut bindings = plan
        .interface_versions()
        .filter(|binding| binding.axis() == claim.axis());
    let binding = bindings.next().ok_or_else(|| {
        failure(
            "swallowtail.pi.rpc.version_missing",
            "Pi RPC plan is missing its exact executable version",
        )
    })?;
    if bindings.next().is_some() {
        return Err(failure(
            "swallowtail.pi.rpc.version_ambiguous",
            "Pi RPC plan contains more than one executable version",
        ));
    }
    let assessment = claim.assess(binding.version());
    if assessment != plan.assess_interface_version(binding)
        || !assessment.is_permitted()
        || assessment.behavior_revision().is_none_or(|revision| {
            !matches!(
                revision.as_str(),
                BASELINE_BEHAVIOR
                    | THINKING_USAGE_BEHAVIOR
                    | SUMMARY_RETRY_BEHAVIOR
                    | BASH_CORRELATION_BEHAVIOR
                    | BASH_EXTENSION_BEHAVIOR
                    | MESSAGE_UPDATE_DELTA_BEHAVIOR
                    | COMMAND_DISPOSITION_BEHAVIOR
                    | ABORTED_SETTLED_BEHAVIOR
                    | ABORTED_TOOL_PAIRS_BEHAVIOR
            )
        })
    {
        return Err(failure(
            "swallowtail.pi.rpc.version_incompatible",
            "Pi RPC executable version is incompatible with this driver",
        ));
    }
    let version = semver::Version::parse(binding.version().as_str()).map_err(|_| {
        failure(
            "swallowtail.pi.rpc.version_incompatible",
            "Pi RPC executable version is incompatible with this driver",
        )
    })?;
    Ok(PiRpcVersionFeatures {
        command_dispositions: version >= semver::Version::new(0, 99, 0),
        aborted_settled: version >= semver::Version::new(1, 1, 0),
    })
}

fn axis() -> InterfaceVersionAxis {
    InterfaceVersionAxis::new(PI_PACKAGE_AXIS).expect("static Pi axis is valid")
}

fn segment(
    start: &str,
    end: &str,
    behavior: &str,
    status: InterfaceSupportStatus,
) -> InterfaceVersionSegment {
    InterfaceVersionSegment::new(
        version(start).expect("static Pi version is valid"),
        version(end).expect("static Pi version is valid"),
        InterfaceBehaviorRevision::new(behavior).expect("static Pi behavior revision is valid"),
        status,
    )
}

fn version(value: &str) -> Option<InterfaceVersion> {
    InterfaceVersion::new(value).ok()
}

#[cfg(test)]
mod tests {
    use super::{pi_package_binding, pi_rpc_claim};
    use swallowtail_core::{InterfaceCompatibilityAssessment, InterfaceVersion};

    #[test]
    fn claim_qualifies_exact_milestones_and_keeps_later_stable_unverified() {
        let claim = pi_rpc_claim();
        for candidate in [
            "0.80.10", "0.81.0", "0.81.1", "0.82.0", "0.82.1", "0.83.0", "0.84.0", "0.84.1",
            "0.84.2", "0.84.3", "0.84.4", "0.85.0", "0.85.1", "0.86.0", "0.86.1", "0.87.0",
            "0.87.1", "0.99.0", "0.99.1", "0.99.2", "1.0.0", "1.0.1", "1.0.2", "1.0.3", "1.0.4",
            "1.1.0", "1.2.0", "1.3.0", "1.4.0", "1.5.0", "1.5.1", "1.5.2", "1.6.0", "1.6.1",
            "1.7.0", "1.8.0",
        ] {
            assert!(claim.supports(&version(candidate)), "missing {candidate}");
        }
        for (candidate, behavior) in [
            ("0.80.10", "pi.rpc.strict-lf-v0.80.10"),
            ("0.81.0", "pi.rpc.strict-lf-v0.81.0-thinking-usage"),
            ("0.81.1", "pi.rpc.strict-lf-v0.81.1-summary-retry"),
            ("0.82.0", "pi.rpc.strict-lf-v0.82.0-bash-correlation"),
            ("0.82.1", "pi.rpc.strict-lf-v0.82.0-bash-correlation"),
            ("0.83.0", "pi.rpc.strict-lf-v0.83.0-bash-extension-hook"),
            ("0.84.0", "pi.rpc.strict-lf-v0.84.0-message-update-delta"),
            ("0.84.2", "pi.rpc.strict-lf-v0.84.0-message-update-delta"),
            ("0.84.3", "pi.rpc.strict-lf-v0.84.0-message-update-delta"),
            ("0.84.4", "pi.rpc.strict-lf-v0.84.0-message-update-delta"),
            ("0.85.0", "pi.rpc.strict-lf-v0.84.0-message-update-delta"),
            ("0.85.1", "pi.rpc.strict-lf-v0.84.0-message-update-delta"),
            ("0.86.0", "pi.rpc.strict-lf-v0.84.0-message-update-delta"),
            ("0.86.1", "pi.rpc.strict-lf-v0.84.0-message-update-delta"),
            ("0.87.0", "pi.rpc.strict-lf-v0.84.0-message-update-delta"),
            ("0.87.1", "pi.rpc.strict-lf-v0.84.0-message-update-delta"),
            ("0.99.0", "pi.rpc.strict-lf-v0.99.0-command-disposition"),
            ("0.99.2", "pi.rpc.strict-lf-v0.99.0-command-disposition"),
            ("1.0.0", "pi.rpc.strict-lf-v0.99.0-command-disposition"),
            ("1.0.4", "pi.rpc.strict-lf-v0.99.0-command-disposition"),
            ("1.1.0", "pi.rpc.strict-lf-v1.1.0-aborted-settled"),
            ("1.2.0", "pi.rpc.strict-lf-v1.1.0-aborted-settled"),
            ("1.3.0", "pi.rpc.strict-lf-v1.1.0-aborted-settled"),
            ("1.4.0", "pi.rpc.strict-lf-v1.1.0-aborted-settled"),
            ("1.5.0", "pi.rpc.strict-lf-v1.1.0-aborted-settled"),
            ("1.5.1", "pi.rpc.strict-lf-v1.1.0-aborted-settled"),
            ("1.5.2", "pi.rpc.strict-lf-v1.1.0-aborted-settled"),
            ("1.6.0", "pi.rpc.strict-lf-v1.6.0-aborted-tool-pairs"),
            ("1.6.1", "pi.rpc.strict-lf-v1.6.0-aborted-tool-pairs"),
            ("1.7.0", "pi.rpc.strict-lf-v1.6.0-aborted-tool-pairs"),
            ("1.8.0", "pi.rpc.strict-lf-v1.6.0-aborted-tool-pairs"),
        ] {
            assert_eq!(
                claim
                    .assess(&version(candidate))
                    .behavior_revision()
                    .unwrap()
                    .as_str(),
                behavior
            );
        }
        for unsupported in [
            "0.80.11", "0.81.2", "0.82.2", "0.83.1", "0.84.5", "0.85.2", "0.86.2", "0.87.2",
            "0.98.9", "0.99.3", "1.0.5", "1.1.1", "1.2.1", "1.3.1", "1.4.1", "1.5.3", "1.6.2",
            "1.7.1",
        ] {
            assert!(!claim.permits(&version(unsupported)));
        }
        let InterfaceCompatibilityAssessment::UnverifiedNewer(newer) =
            claim.assess(&version("1.8.1"))
        else {
            panic!("later stable Pi remains unverified");
        };
        assert_eq!(
            newer.behavior_revision().as_str(),
            "pi.rpc.strict-lf-v1.6.0-aborted-tool-pairs"
        );
        assert!(!claim.permits(&version("1.8.1-rc.1")));
    }

    #[test]
    fn binding_accepts_only_one_bare_semver() {
        assert!(pi_package_binding("0.80.10").is_some());
        assert!(pi_package_binding("0.83.0").is_some());
        assert!(pi_package_binding("0.84.2").is_some());
        assert!(pi_package_binding("0.84.3").is_some());
        assert!(pi_package_binding("0.84.4").is_some());
        assert!(pi_package_binding("0.85.0").is_some());
        assert!(pi_package_binding("0.85.1").is_some());
        assert!(pi_package_binding("0.86.0").is_some());
        assert!(pi_package_binding("0.86.1").is_some());
        assert!(pi_package_binding("1.1.0").is_some());
        assert!(pi_package_binding("1.4.0").is_some());
        assert!(pi_package_binding("1.8.0").is_some());
        for value in ["", " 0.80.10", "pi 0.80.10", "latest"] {
            assert!(pi_package_binding(value).is_none());
        }
    }

    fn version(value: &str) -> InterfaceVersion {
        InterfaceVersion::new(value).expect("fixture version is valid")
    }
}
