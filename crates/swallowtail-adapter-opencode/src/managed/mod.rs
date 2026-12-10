mod budget;
mod evidence;
mod gateway;
mod launch;

pub(crate) use budget::PromptBudget;
pub(crate) use evidence::RetryEvidence;
pub(crate) use launch::ControlEndpoint;
#[cfg(test)]
pub(crate) use launch::prove_gateway_egress;

mod prepared;

use crate::driver::{Interrupt, OnInterrupt, race_with_wait};
use crate::http_v2::interrupted;
use launch::OwnedServer;
use std::future::Future;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use swallowtail_runtime::{Deadline, DiscoveryCancellation, RuntimeFailure, TimeService};

pub use prepared::{OpenCodeOwnedPreparedSession, OpenCodeOwnedTarget, prepare_opencode_owned};

pub(crate) struct ManagedSession {
    server: OwnedServer,
    maximum: NonZeroU32,
    clock: Arc<dyn TimeService>,
}

impl ManagedSession {
    pub(crate) fn new_budget(&self, deadline: Option<Deadline>) -> Arc<PromptBudget> {
        Arc::new(PromptBudget::new(
            self.maximum,
            deadline,
            Arc::clone(&self.clock),
        ))
    }

    pub(crate) fn arm(&self, budget: Arc<PromptBudget>) {
        self.server.gateway.arm(budget);
    }

    pub(crate) async fn close(&mut self) -> Result<(), RuntimeFailure> {
        self.server.close().await
    }

    pub(crate) async fn close_after_failed_open(
        &mut self,
        error: RuntimeFailure,
    ) -> RuntimeFailure {
        self.server.close_after_failed_open(error).await
    }
}

/// The caller's controls over one owned startup.
struct StartupControls {
    cancellation: DiscoveryCancellation,
    deadline: Deadline,
    clock: Arc<dyn TimeService>,
}

impl StartupControls {
    fn check(&self) -> Result<(), RuntimeFailure> {
        check_startup(&self.cancellation, self.deadline, self.clock.as_ref())
    }

    /// Races one host request against the startup controls.
    ///
    /// A pending request is dropped, so the host settles its provisional work.
    /// A request that completes is returned even when a stop arrived with it;
    /// the caller takes custody of the result and then calls `check`, so a
    /// late lease is released instead of lost.
    async fn bound<T>(
        &self,
        work: impl Future<Output = Result<T, RuntimeFailure>>,
    ) -> Result<T, RuntimeFailure> {
        self.check()?;
        let abandoned = AtomicBool::new(false);
        let race = race_with_wait(
            work,
            Some(self.cancellation.wait_requested()),
            Some(self.clock.wait_until(self.deadline)),
            &abandoned,
            OnInterrupt::Abandon,
        )
        .await;
        match race.value {
            Some(result) => result,
            None => Err(interrupted(race.interrupt.unwrap_or(Interrupt::Deadline))),
        }
    }
}

fn check_startup(
    cancellation: &DiscoveryCancellation,
    deadline: Deadline,
    clock: &dyn TimeService,
) -> Result<(), RuntimeFailure> {
    if cancellation.is_requested() {
        return Err(interrupted(Interrupt::Cancelled));
    }
    if clock.now() >= deadline.instant() {
        return Err(interrupted(Interrupt::Deadline));
    }
    Ok(())
}
