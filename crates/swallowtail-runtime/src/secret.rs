use crate::{CredentialRef, ScopeId};
use std::fmt;
use std::sync::Arc;
use swallowtail_core::EndpointAudience;
use zeroize::{Zeroize, Zeroizing};

enum SecretStorage {
    Owned(Vec<u8>),
    Shared(Arc<Zeroizing<Vec<u8>>>),
}

/// Operation-scoped secret bytes bound to one credential reference and audience.
///
/// Formatting is redacted. Owned bytes are cleared on drop; shared bytes are
/// cleared when their last owner drops. An optional release callback runs once.
pub struct SecretLease {
    scope: ScopeId,
    reference: CredentialRef,
    bytes: SecretStorage,
    audience: EndpointAudience,
    release: Option<Box<dyn FnOnce() + Send + 'static>>,
}

impl SecretLease {
    #[must_use]
    /// Creates a lease without a host release callback.
    pub const fn new(
        scope: ScopeId,
        reference: CredentialRef,
        bytes: Vec<u8>,
        audience: EndpointAudience,
    ) -> Self {
        Self {
            scope,
            reference,
            bytes: SecretStorage::Owned(bytes),
            audience,
            release: None,
        }
    }

    /// Creates a lease sharing zeroized storage with other authorized leases.
    #[must_use]
    pub fn from_shared(
        scope: ScopeId,
        reference: CredentialRef,
        bytes: Arc<Zeroizing<Vec<u8>>>,
        audience: EndpointAudience,
    ) -> Self {
        Self {
            scope,
            reference,
            bytes: SecretStorage::Shared(bytes),
            audience,
            release: None,
        }
    }

    #[must_use]
    /// Registers the callback invoked when the lease is dropped.
    pub fn with_release(mut self, release: impl FnOnce() + Send + 'static) -> Self {
        self.release = Some(Box::new(release));
        self
    }

    /// Exposes secret bytes only inside the authorized operation scope.
    #[must_use]
    pub fn expose_secret(&self) -> &[u8] {
        match &self.bytes {
            SecretStorage::Owned(bytes) => bytes,
            SecretStorage::Shared(bytes) => bytes,
        }
    }

    #[must_use]
    /// Returns the operation scope that owns the lease.
    pub const fn scope(&self) -> &ScopeId {
        &self.scope
    }

    #[must_use]
    /// Returns the opaque credential reference resolved by the host.
    pub const fn reference(&self) -> &CredentialRef {
        &self.reference
    }

    #[must_use]
    /// Returns the exact endpoint audience for which the secret is authorized.
    pub const fn audience(&self) -> &EndpointAudience {
        &self.audience
    }
}

impl Drop for SecretLease {
    fn drop(&mut self) {
        if let SecretStorage::Owned(bytes) = &mut self.bytes {
            bytes.zeroize();
        }
        if let Some(release) = self.release.take() {
            release();
        }
    }
}

impl fmt::Debug for SecretLease {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SecretLease")
            .field("scope", &self.scope)
            .field("reference", &self.reference)
            .field("bytes", &"<redacted>")
            .field("audience", &self.audience)
            .finish()
    }
}

impl fmt::Display for SecretLease {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("<redacted secret lease>")
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Operation-scoped delegated authentication with no exposed secret bytes.
pub struct DelegatedCredential {
    scope: ScopeId,
    reference: CredentialRef,
    audience: EndpointAudience,
}

impl DelegatedCredential {
    #[must_use]
    /// Creates delegated authentication for one scope, reference, and audience.
    pub const fn new(scope: ScopeId, reference: CredentialRef, audience: EndpointAudience) -> Self {
        Self {
            scope,
            reference,
            audience,
        }
    }

    #[must_use]
    /// Returns the operation scope that owns the delegated authority.
    pub const fn scope(&self) -> &ScopeId {
        &self.scope
    }

    #[must_use]
    /// Returns the opaque delegated credential reference.
    pub const fn reference(&self) -> &CredentialRef {
        &self.reference
    }

    #[must_use]
    /// Returns the exact endpoint audience for the delegated authority.
    pub const fn audience(&self) -> &EndpointAudience {
        &self.audience
    }
}

/// Host-issued credential authority for one operation and endpoint audience.
pub enum CredentialLease {
    /// Swallowtail may expose scoped secret bytes to the authorized driver.
    Secret(SecretLease),
    /// A harness, SDK, environment, or helper retains authentication control.
    Delegated(DelegatedCredential),
}

impl CredentialLease {
    #[must_use]
    /// Returns the operation scope that owns this credential authority.
    pub const fn scope(&self) -> &ScopeId {
        match self {
            Self::Secret(lease) => lease.scope(),
            Self::Delegated(credential) => credential.scope(),
        }
    }

    #[must_use]
    /// Returns the opaque credential reference.
    pub const fn reference(&self) -> &CredentialRef {
        match self {
            Self::Secret(lease) => lease.reference(),
            Self::Delegated(credential) => credential.reference(),
        }
    }

    #[must_use]
    /// Returns the exact authorized endpoint audience.
    pub const fn audience(&self) -> &EndpointAudience {
        match self {
            Self::Secret(lease) => lease.audience(),
            Self::Delegated(credential) => credential.audience(),
        }
    }
}

impl fmt::Debug for CredentialLease {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Secret(lease) => formatter.debug_tuple("Secret").field(lease).finish(),
            Self::Delegated(credential) => formatter
                .debug_tuple("Delegated")
                .field(credential)
                .finish(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SecretLease;
    use crate::{CredentialRef, ScopeId};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use swallowtail_core::EndpointAudience;
    use zeroize::Zeroizing;

    #[test]
    fn secret_lease_redacts_and_releases() {
        let releases = Arc::new(AtomicUsize::new(0));
        let release_counter = Arc::clone(&releases);
        let audience = EndpointAudience::new("fixture-api").expect("audience is valid");
        let lease = SecretLease::new(
            ScopeId::new("scope-1").expect("scope is valid"),
            CredentialRef::new("credential-1").expect("credential is valid"),
            b"raw-secret".to_vec(),
            audience,
        )
        .with_release(move || {
            release_counter.fetch_add(1, Ordering::SeqCst);
        });

        assert!(!format!("{lease:?}").contains("raw-secret"));
        assert!(!lease.to_string().contains("raw-secret"));
        drop(lease);
        assert_eq!(releases.load(Ordering::SeqCst), 1);
    }
    #[test]
    fn shared_secret_survives_individual_leases_without_copying() {
        let bytes = Arc::new(Zeroizing::new(b"shared-secret".to_vec()));
        let make_lease = || {
            SecretLease::from_shared(
                ScopeId::new("scope").unwrap(),
                CredentialRef::new("credential").unwrap(),
                Arc::clone(&bytes),
                EndpointAudience::new("audience").unwrap(),
            )
        };
        let first = make_lease();
        let second = make_lease();
        assert_eq!(
            first.expose_secret().as_ptr(),
            second.expose_secret().as_ptr()
        );
        drop(first);
        assert_eq!(second.expose_secret(), b"shared-secret");
        assert_eq!(Arc::strong_count(&bytes), 2);
    }
}
