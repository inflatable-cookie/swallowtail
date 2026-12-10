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

use crate::driver::Interrupt;
use crate::http_v2::interrupted;
use launch::OwnedServer;
use std::num::NonZeroU32;
use std::sync::Arc;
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
