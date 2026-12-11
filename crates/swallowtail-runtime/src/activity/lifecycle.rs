use super::{
    ActivityAssistantPhase, ActivityCorrelation, ActivityDisclosure, ActivityId, ActivityKind,
    ActivityLifecyclePhase, ActivityObservation, ActivityOperationId, ActivityStatus,
};
use std::collections::{HashMap, HashSet};
use swallowtail_core::ProviderActivityRef;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ActivityTransitionFailure {
    IdentityConflict,
    PhaseRegression,
    StatusRegression,
    DuplicateCompletion,
    AfterCompletion,
    /// The in-flight or total operation activity budget is exhausted.
    TrackerFull,
}

/// Maximum simultaneous in-flight activities and distinct IDs per operation.
pub(crate) const MAX_TRACKED_ACTIVITIES: usize = 1024;
pub(crate) const MAX_OPERATION_ACTIVITIES: usize = 16_384;

#[derive(Debug, Default)]
pub(crate) struct ActivityLifecycleTracker {
    activities: HashMap<ActivityId, ObservedActivityState>,
    completed: HashSet<ActivityId>,
}

impl ActivityLifecycleTracker {
    pub(crate) fn observe(
        &mut self,
        observation: &ActivityObservation,
    ) -> Result<(), ActivityTransitionFailure> {
        if self.completed.contains(observation.activity_id()) {
            return Err(
                if observation.phase() == ActivityLifecyclePhase::Completed {
                    ActivityTransitionFailure::DuplicateCompletion
                } else {
                    ActivityTransitionFailure::AfterCompletion
                },
            );
        }
        let Some(state) = self.activities.get_mut(observation.activity_id()) else {
            if self.activities.len() + self.completed.len() >= MAX_OPERATION_ACTIVITIES {
                return Err(ActivityTransitionFailure::TrackerFull);
            }
            if observation.phase() == ActivityLifecyclePhase::Completed {
                self.completed.insert(observation.activity_id().clone());
            } else {
                if self.activities.len() >= MAX_TRACKED_ACTIVITIES {
                    return Err(ActivityTransitionFailure::TrackerFull);
                }
                self.activities.insert(
                    observation.activity_id().clone(),
                    ObservedActivityState::from_observation(observation),
                );
            }
            return Ok(());
        };
        if !state.matches_fixed_identity(observation) {
            return Err(ActivityTransitionFailure::IdentityConflict);
        }
        // Correlation is learned over time: a provider may emit an item's
        // start before the request that links it to a callback (Codex 0.147
        // sends item/started before item/tool/call). Adopting the correlation
        // once is not an identity change; changing an established one is.
        match (&state.correlation, observation.correlation()) {
            (Some(held), Some(next)) if held != next => {
                return Err(ActivityTransitionFailure::IdentityConflict);
            }
            (None, Some(next)) => state.correlation = Some(next.clone()),
            _ => {}
        }
        if observation.phase() == ActivityLifecyclePhase::Started {
            return Err(ActivityTransitionFailure::PhaseRegression);
        }
        if status_regresses(state.status, observation.status()) {
            return Err(ActivityTransitionFailure::StatusRegression);
        }

        state.status = observation.status();
        if observation.phase() == ActivityLifecyclePhase::Completed {
            self.activities.remove(observation.activity_id());
            self.completed.insert(observation.activity_id().clone());
        }
        Ok(())
    }

    /// Returns the established identity dimensions for an activity, when any.
    pub(crate) fn established(
        &self,
        activity_id: &ActivityId,
    ) -> Option<(ActivityKind, ActivityDisclosure)> {
        self.activities
            .get(activity_id)
            .map(|state| (state.kind.clone(), state.disclosure))
    }
}

#[derive(Debug)]
struct ObservedActivityState {
    operation_id: ActivityOperationId,
    provider_activity_ref: Option<ProviderActivityRef>,
    kind: ActivityKind,
    status: ActivityStatus,
    assistant_phase: Option<ActivityAssistantPhase>,
    disclosure: ActivityDisclosure,
    correlation: Option<ActivityCorrelation>,
}

impl ObservedActivityState {
    fn from_observation(observation: &ActivityObservation) -> Self {
        Self {
            operation_id: observation.operation_id().clone(),
            provider_activity_ref: observation.provider_activity_ref().cloned(),
            kind: observation.kind().clone(),
            status: observation.status(),
            assistant_phase: observation.assistant_phase(),
            disclosure: observation.disclosure(),
            correlation: observation.correlation().cloned(),
        }
    }

    fn matches_fixed_identity(&self, observation: &ActivityObservation) -> bool {
        self.operation_id == *observation.operation_id()
            && self.provider_activity_ref.as_ref() == observation.provider_activity_ref()
            && self.kind == *observation.kind()
            && self.assistant_phase == observation.assistant_phase()
            && self.disclosure == observation.disclosure()
    }
}

fn status_regresses(previous: ActivityStatus, next: ActivityStatus) -> bool {
    matches!(
        (previous, next),
        (ActivityStatus::InProgress, ActivityStatus::Pending)
    )
}
