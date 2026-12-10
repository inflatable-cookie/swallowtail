mod disk;
#[cfg(test)]
mod tests;

use self::disk::{Custody, DirectoryIdentity, Generation, LockedSlot, State, Token, unavailable};
use crate::{LocalProcessHost, LocalProcessHostBuilder};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Child;
use swallowtail_core::ConfiguredInstanceId;
use swallowtail_runtime::{
    BoxFuture, DurableStoreDeletionService, DurableStoreError as Error, DurableStoreIdentity,
    DurableStoreService, ExecutableRef, ProcessHandle, ProcessRequest, RuntimeFailure, ScopeId,
};

pub(crate) struct StoreApproval {
    root: PathBuf,
    directory: DirectoryIdentity,
    executable: ExecutableRef,
}

impl StoreApproval {
    fn lock(&self, instance: &ConfiguredInstanceId, initialize: bool) -> Result<LockedSlot, Error> {
        if DirectoryIdentity::inspect(&self.root).map_err(unavailable)? != self.directory {
            return Err(Error::StorageUnavailable);
        }
        LockedSlot::lock(&self.root, instance, initialize)
    }
}

impl LocalProcessHostBuilder {
    /// Approves one instance's durable home and the exact executable that may use it.
    ///
    /// The root must already be a private host-owned directory on a local Unix
    /// filesystem and must remain under host custody, including across restarts.
    /// The same root can hold separate slots for multiple approved instances.
    /// The executable must also have an ordinary launch approval.
    pub fn approve_durable_store(
        mut self,
        instance: ConfiguredInstanceId,
        root: impl AsRef<Path>,
        executable: ExecutableRef,
    ) -> io::Result<Self> {
        let root = root.as_ref().canonicalize()?;
        let directory = DirectoryIdentity::inspect(&root)?;
        if self.approvals.durable_stores.contains_key(&instance) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Duplicate durable store approval",
            ));
        }
        self.approvals.durable_stores.insert(
            instance,
            StoreApproval {
                root,
                directory,
                executable,
            },
        );
        Ok(self)
    }
}

impl LocalProcessHost {
    /// Grants the host control plane deletion authority for approved stores.
    ///
    /// Callers must separately authorize each requested instance and generation
    /// before using this port. The execution service registry carries only launch authority.
    pub fn durable_store_deletion(&self) -> impl DurableStoreDeletionService + use<> {
        StoreDeletion(self.clone())
    }

    fn store_approval(&self, instance: &ConfiguredInstanceId) -> Result<&StoreApproval, Error> {
        self.approvals
            .durable_stores
            .get(instance)
            .ok_or(Error::InstanceNotApproved)
    }
}

impl DurableStoreService for LocalProcessHost {
    fn open(
        &self,
        instance: ConfiguredInstanceId,
    ) -> BoxFuture<'static, Result<DurableStoreIdentity, Error>> {
        let host = self.clone();
        Box::pin(async move {
            let mut slot = host.store_approval(&instance)?.lock(&instance, true)?;
            let generation = match slot.state() {
                State::Vacant => {
                    let token = Token::random()?;
                    slot.set_state(State::Provisioning(token))?;
                    slot.provision(token)?
                }
                State::Provisioning(token) => slot.provision(token)?,
                State::Ready(generation, custody) => {
                    custody.verify_idle()?;
                    slot.verify_path(generation)?;
                    if !matches!(custody, Custody::Idle) {
                        slot.set_state(State::Ready(generation, Custody::Idle))?;
                    }
                    generation
                }
                State::Deleting(_) => return Err(Error::DeletionInProgress),
            };
            slot.identity(instance, generation)
        })
    }

    fn launch(
        &self,
        scope: ScopeId,
        store: DurableStoreIdentity,
        request: ProcessRequest,
    ) -> BoxFuture<'static, Result<Box<dyn ProcessHandle>, Error>> {
        let host = self.clone();
        Box::pin(async move {
            let approval = host.store_approval(store.instance())?;
            let slot = approval.lock(store.instance(), false)?;
            let (generation, custody) = match slot.state() {
                State::Ready(generation, custody) => (generation, custody),
                State::Deleting(_) => return Err(Error::DeletionInProgress),
                State::Vacant | State::Provisioning(_) => return Err(Error::StaleGeneration),
            };
            require_exact(&slot, &store, generation)?;
            custody.verify_idle()?;
            let path = slot.verify_path(generation)?;
            let custody = StoreCustody {
                slot,
                generation,
                path,
            };
            host.start_durable_process(&scope, request, &approval.executable, custody)
                .map(|handle| Box::new(handle) as Box<dyn ProcessHandle>)
                .map_err(Error::Process)
        })
    }
}

struct StoreDeletion(LocalProcessHost);

impl DurableStoreDeletionService for StoreDeletion {
    fn delete(&self, store: DurableStoreIdentity) -> BoxFuture<'static, Result<(), Error>> {
        let host = self.0.clone();
        Box::pin(async move {
            let mut slot = host
                .store_approval(store.instance())?
                .lock(store.instance(), false)?;
            match slot.state() {
                State::Ready(generation, custody) => {
                    require_exact(&slot, &store, generation)?;
                    custody.verify_idle()?;
                    slot.verify_path(generation)?;
                    // Make a partial deletion unavailable to new launches.
                    slot.set_state(State::Deleting(generation))?;
                    slot.delete_directory(generation)?;
                }
                State::Deleting(generation) => {
                    require_exact(&slot, &store, generation)?;
                    slot.delete_directory(generation)?;
                }
                State::Vacant | State::Provisioning(_) => return Err(Error::StaleGeneration),
            }
            slot.set_state(State::Vacant)
        })
    }
}

fn require_exact(
    slot: &LockedSlot,
    store: &DurableStoreIdentity,
    generation: Generation,
) -> Result<(), Error> {
    if &slot.identity(store.instance().clone(), generation)? == store {
        Ok(())
    } else {
        Err(Error::StaleGeneration)
    }
}

/// The supervisor owns this lock. Drop leaves the recorded evidence intact.
pub(crate) struct StoreCustody {
    slot: LockedSlot,
    generation: Generation,
    path: PathBuf,
}

impl StoreCustody {
    pub(crate) fn home(&self) -> &Path {
        &self.path
    }

    pub(crate) fn mark_starting(&mut self) -> Result<(), RuntimeFailure> {
        self.mark(Custody::Starting)
    }

    pub(crate) fn mark_running(&mut self, child: &Child) -> Result<(), RuntimeFailure> {
        let pid = i32::try_from(child.id()).map_err(|_| Error::CustodyUnverified)?;
        self.mark(Custody::Running(pid))
    }

    pub(crate) fn release(mut self) -> Result<(), RuntimeFailure> {
        self.mark(Custody::Idle)
    }

    pub(crate) fn release_after_wait(self, child: &mut Child) -> Result<(), RuntimeFailure> {
        // The OS Child caches a successful wait. An unobserved exit leaves the
        // persistent record in place for the next caller to verify.
        if matches!(child.try_wait(), Ok(Some(_))) {
            self.release()?;
        }
        Ok(())
    }

    fn mark(&mut self, custody: Custody) -> Result<(), RuntimeFailure> {
        self.slot
            .set_state(State::Ready(self.generation, custody))?;
        Ok(())
    }
}
