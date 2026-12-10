use crate::{
    BoxFuture, DurableStoreGeneration, DurableStoreId, ProcessHandle, ProcessRequest,
    RuntimeFailure, ScopeId,
};
use swallowtail_core::{ConfiguredInstanceId, SafeDiagnostic};

/// The exact generation of a host-owned store for one configured instance.
///
/// The store ID is stable across restarts and generation changes. Identity
/// names the target and carries no deletion authority.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct DurableStoreIdentity {
    instance: ConfiguredInstanceId,
    id: DurableStoreId,
    generation: DurableStoreGeneration,
}

impl DurableStoreIdentity {
    /// Assembles an identity issued by a host or retained from an earlier run.
    #[must_use]
    pub const fn new(
        instance: ConfiguredInstanceId,
        id: DurableStoreId,
        generation: DurableStoreGeneration,
    ) -> Self {
        Self {
            instance,
            id,
            generation,
        }
    }

    /// Returns the configured instance to which the store belongs.
    #[must_use]
    pub const fn instance(&self) -> &ConfiguredInstanceId {
        &self.instance
    }

    /// Returns the stable, opaque store ID.
    #[must_use]
    pub const fn id(&self) -> &DurableStoreId {
        &self.id
    }

    /// Returns the opaque generation of this store's contents.
    #[must_use]
    pub const fn generation(&self) -> &DurableStoreGeneration {
        &self.generation
    }
}

/// Safe evidence about a refused durable-store operation.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum DurableStoreError {
    /// The selected host has no store approval for this configured instance.
    InstanceNotApproved,
    /// The supplied identity does not match the store's current generation.
    StaleGeneration,
    /// Another holder or a potentially live predecessor prevents exclusive custody.
    InUse,
    /// The host lacks enough evidence to establish that a predecessor exited.
    CustodyUnverified,
    /// A deletion was started and requires an authorized retry.
    DeletionInProgress,
    /// Store metadata or storage could not be verified or updated.
    StorageUnavailable,
    /// The approved process could not be started or supervised.
    Process(RuntimeFailure),
}

impl From<DurableStoreError> for RuntimeFailure {
    fn from(error: DurableStoreError) -> Self {
        let (code, message) = match error {
            DurableStoreError::InstanceNotApproved => (
                "swallowtail.durable_store.instance_not_approved",
                "Durable storage is not approved for the configured instance",
            ),
            DurableStoreError::StaleGeneration => (
                "swallowtail.durable_store.stale_generation",
                "Durable store generation does not match the host record",
            ),
            DurableStoreError::InUse => (
                "swallowtail.durable_store.in_use",
                "Exclusive durable store custody is unavailable",
            ),
            DurableStoreError::CustodyUnverified => (
                "swallowtail.durable_store.custody_unverified",
                "Durable store predecessor exit could not be verified",
            ),
            DurableStoreError::DeletionInProgress => (
                "swallowtail.durable_store.deletion_in_progress",
                "Durable store deletion requires an authorized retry",
            ),
            DurableStoreError::StorageUnavailable => (
                "swallowtail.durable_store.storage_unavailable",
                "Durable store storage could not be verified or updated",
            ),
            DurableStoreError::Process(error) => return error,
        };
        Self::new(SafeDiagnostic::new(code, message))
    }
}

/// Host authority to provision and run against a durable store (Contract 010).
pub trait DurableStoreService: Send + Sync {
    /// Opens the instance's idle store, provisioning a generation if necessary.
    ///
    /// The identity is not a reservation. Start and deletion still recheck it.
    fn open(
        &self,
        instance: ConfiguredInstanceId,
    ) -> BoxFuture<'static, Result<DurableStoreIdentity, DurableStoreError>>;

    /// Acquires exclusive custody of the exact generation and starts one process.
    ///
    /// The host binds the selected store into the approved launch and retains
    /// custody until it observes root exit. Stop acknowledgment or dropping a
    /// handle or observation future cannot release custody early. Release
    /// after exit preserves the generation and its contents.
    fn launch(
        &self,
        scope: ScopeId,
        store: DurableStoreIdentity,
        request: ProcessRequest,
    ) -> BoxFuture<'static, Result<Box<dyn ProcessHandle>, DurableStoreError>>;
}

/// Separately distributed host authority to delete exact durable generations.
///
/// Execution hosts keep this control port out of the execution service set.
pub trait DurableStoreDeletionService: Send + Sync {
    /// Deletes only the named generation under exclusive idle custody.
    ///
    /// An interrupted deletion may be retried with the same identity. Stale
    /// identities cannot delete a replacement generation.
    fn delete(
        &self,
        store: DurableStoreIdentity,
    ) -> BoxFuture<'static, Result<(), DurableStoreError>>;
}
