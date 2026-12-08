use super::{PreflightDimension, PreflightFailure};
use crate::{
    Capability, DriverRole, OperationRequirements, OperationShape, SessionProviderStatePolicy,
};

pub(super) fn validate_session_provider_state(
    requirements: &OperationRequirements,
) -> Result<(), PreflightFailure> {
    match (
        requirements.operation_shape(),
        requirements.session_provider_state_policy(),
    ) {
        (
            OperationShape::InteractiveSession
            | OperationShape::ProviderSessionImport
            | OperationShape::ProviderSessionReconciliation
            | OperationShape::ProviderSessionHistory,
            Some(policy),
        ) => validate_policy(requirements, policy),
        (OperationShape::InteractiveSession, None)
            if requirements.driver_role() != DriverRole::ModelCatalog =>
        {
            Err(failure(
                "Interactive session provider-state policy is missing",
            ))
        }
        (OperationShape::ProviderSessionImport, None) => Err(failure(
            "Provider-session import provider-state policy is missing",
        )),
        (OperationShape::ProviderSessionReconciliation, None) => Err(failure(
            "Provider-session reconciliation provider-state policy is missing",
        )),
        (OperationShape::ProviderSessionHistory, None) => Err(failure(
            "Provider-session history provider-state policy is missing",
        )),
        (OperationShape::InteractiveSession, None) => Ok(()),
        (_, Some(_)) => Err(failure(
            "Session provider-state policy is bound to a non-interactive operation",
        )),
        (_, None) => Ok(()),
    }
}

fn validate_policy(
    requirements: &OperationRequirements,
    policy: SessionProviderStatePolicy,
) -> Result<(), PreflightFailure> {
    let durable = requirements
        .capabilities()
        .any(|requirement| requirement.capability() == Capability::ProviderDurableRetention);
    match (policy, durable) {
        (SessionProviderStatePolicy::Prohibited, true) => Err(failure(
            "Durable retention conflicts with prohibited session state",
        )),
        (SessionProviderStatePolicy::DurableProviderSessionPreserved, false) => Err(failure(
            "Durable provider session policy lacks retention capability",
        )),
        _ => Ok(()),
    }
}

fn failure(message: &'static str) -> PreflightFailure {
    PreflightFailure::new(PreflightDimension::SessionProviderState, message)
}
