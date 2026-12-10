use crate::{ScriptedProcess, ScriptedProcessService};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use swallowtail_core::{ConfiguredInstanceId, sync::MutexExt as _};
use swallowtail_runtime::{
    BoxFuture, DurableStoreDeletionService, DurableStoreError as Error, DurableStoreGeneration,
    DurableStoreId, DurableStoreIdentity, DurableStoreService, ProcessHandle, ProcessRequest,
    ScopeId,
};

/// In-memory durable storage backed by scripted processes.
///
/// Reuse a clone across fake host compositions to model restarts. A running
/// script remains in custody until its exit is observable, even if the test
/// drops its returned process handle.
#[derive(Clone)]
pub struct FakeDurableStore {
    instances: Arc<Mutex<HashMap<ConfiguredInstanceId, Slot>>>,
    processes: Arc<ScriptedProcessService>,
}

struct Slot {
    id: DurableStoreId,
    generation: Option<DurableStoreGeneration>,
    custody: Custody,
}

enum Custody {
    Idle,
    Starting(Weak<()>),
    Running(ScriptedProcess),
}

impl Slot {
    fn require_idle(&self) -> Result<(), Error> {
        match &self.custody {
            Custody::Idle => Ok(()),
            Custody::Starting(owner) if owner.upgrade().is_none() => Ok(()),
            Custody::Running(process) if process.exit_observed() => Ok(()),
            _ => Err(Error::InUse),
        }
    }

    fn require_exact(&self, store: &DurableStoreIdentity) -> Result<(), Error> {
        if &self.id == store.id() && self.generation.as_ref() == Some(store.generation()) {
            Ok(())
        } else {
            Err(Error::StaleGeneration)
        }
    }
}

impl FakeDurableStore {
    /// Approves the supplied configured instances and uses the given process scripts.
    #[must_use]
    pub fn new(
        instances: impl IntoIterator<Item = ConfiguredInstanceId>,
        processes: Arc<ScriptedProcessService>,
    ) -> Self {
        let instances = instances
            .into_iter()
            .map(|instance| {
                (
                    instance,
                    Slot {
                        id: DurableStoreId::new(next_id()).expect("fake store ID is valid"),
                        generation: None,
                        custody: Custody::Idle,
                    },
                )
            })
            .collect();
        Self {
            instances: Arc::new(Mutex::new(instances)),
            processes,
        }
    }

    /// Grants a separate capability for deleting exact fake store generations.
    pub fn deletion(&self) -> impl DurableStoreDeletionService + use<> {
        FakeStoreDeletion(self.clone())
    }

    fn with_slot<T>(
        &self,
        instance: &ConfiguredInstanceId,
        use_slot: impl FnOnce(&mut Slot) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut slots = self.instances.lock_unpoisoned();
        use_slot(slots.get_mut(instance).ok_or(Error::InstanceNotApproved)?)
    }
}

impl DurableStoreService for FakeDurableStore {
    fn open(
        &self,
        instance: ConfiguredInstanceId,
    ) -> BoxFuture<'static, Result<DurableStoreIdentity, Error>> {
        let result = self.with_slot(&instance, |slot| {
            slot.require_idle()?;
            let generation = slot.generation.get_or_insert_with(|| {
                DurableStoreGeneration::new(next_id()).expect("fake store generation is valid")
            });
            Ok(DurableStoreIdentity::new(
                instance.clone(),
                slot.id.clone(),
                generation.clone(),
            ))
        });
        Box::pin(async move { result })
    }

    fn launch(
        &self,
        scope: ScopeId,
        store: DurableStoreIdentity,
        request: ProcessRequest,
    ) -> BoxFuture<'static, Result<Box<dyn ProcessHandle>, Error>> {
        let host = self.clone();
        Box::pin(async move {
            let reservation = Arc::new(());
            host.with_slot(store.instance(), |slot| {
                slot.require_exact(&store)?;
                slot.require_idle()?;
                slot.custody = Custody::Starting(Arc::downgrade(&reservation));
                Ok(())
            })?;
            let process = host
                .processes
                .start_scripted(scope, request)
                .await
                .map_err(Error::Process)?;
            host.with_slot(store.instance(), |slot| {
                slot.custody = Custody::Running(process.clone());
                Ok(())
            })?;
            drop(reservation);
            Ok(Box::new(process) as Box<dyn ProcessHandle>)
        })
    }
}

struct FakeStoreDeletion(FakeDurableStore);

impl DurableStoreDeletionService for FakeStoreDeletion {
    fn delete(&self, store: DurableStoreIdentity) -> BoxFuture<'static, Result<(), Error>> {
        let result = self.0.with_slot(store.instance(), |slot| {
            slot.require_exact(&store)?;
            slot.require_idle()?;
            slot.generation = None;
            slot.custody = Custody::Idle;
            Ok(())
        });
        Box::pin(async move { result })
    }
}

fn next_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!("fake-store-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}
