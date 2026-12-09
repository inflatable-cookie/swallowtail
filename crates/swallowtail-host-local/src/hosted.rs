use crate::host::LocalProcessHostBuilder;
use std::sync::Arc;
use swallowtail_core::EndpointAudience;
use swallowtail_runtime::{CredentialRef, EndpointRef};
use zeroize::Zeroizing;

pub(crate) struct LocalEndpointApproval {
    pub(crate) audience: EndpointAudience,
    pub(crate) value: String,
}

impl LocalEndpointApproval {
    pub(crate) fn new(audience: EndpointAudience, value: String) -> Self {
        Self { audience, value }
    }
}

pub(crate) enum LocalCredentialApproval {
    Secret {
        audience: EndpointAudience,
        bytes: Arc<Zeroizing<Vec<u8>>>,
    },
    Delegated {
        audience: EndpointAudience,
    },
}

impl LocalCredentialApproval {
    pub(crate) const fn audience(&self) -> &EndpointAudience {
        match self {
            Self::Secret { audience, .. } | Self::Delegated { audience } => audience,
        }
    }
}

impl LocalProcessHostBuilder {
    /// Approves one exact endpoint value and audience behind an opaque reference.
    #[must_use]
    pub fn approve_endpoint(
        mut self,
        reference: EndpointRef,
        audience: EndpointAudience,
        value: impl Into<String>,
    ) -> Self {
        self.approvals.endpoints.insert(
            reference,
            LocalEndpointApproval::new(audience, value.into()),
        );
        self
    }

    /// Approves secret credential bytes for one exact endpoint audience.
    #[must_use]
    pub fn approve_secret_credential(
        mut self,
        reference: CredentialRef,
        audience: EndpointAudience,
        bytes: impl Into<Vec<u8>>,
    ) -> Self {
        self.approvals.credentials.insert(
            reference,
            LocalCredentialApproval::Secret {
                audience,
                bytes: Arc::new(Zeroizing::new(bytes.into())),
            },
        );
        self
    }

    /// Approves host-delegated authentication for one exact endpoint audience.
    #[must_use]
    pub fn approve_delegated_credential(
        mut self,
        reference: CredentialRef,
        audience: EndpointAudience,
    ) -> Self {
        self.approvals
            .credentials
            .insert(reference, LocalCredentialApproval::Delegated { audience });
        self
    }
}
