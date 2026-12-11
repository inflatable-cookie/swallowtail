#[test]
fn event_channel_retains_completion_identity_under_capacity_pressure() {
    use crate::{RuntimeEvent, runtime_event_channel};
    use super::lifecycle::{MAX_OPERATION_ACTIVITIES, MAX_TRACKED_ACTIVITIES};

    let event = |sequence: u64, index: usize, phase: ActivityLifecyclePhase| {
        let status = if phase == ActivityLifecyclePhase::Completed {
            ActivityStatus::Completed
        } else {
            ActivityStatus::InProgress
        };
        let observation = ActivityObservation::new(
            ActivityId::new(format!("activity-{index}")).unwrap(),
            run_id(), ActivityKind::AssistantMessage, phase, status,
            Some(ActivityAssistantPhase::Final), ActivityDisclosure::ProviderDisplayContent,
        ).unwrap();
        RuntimeEvent::new(sequence, RuntimeEventKind::Activity(observation))
    };

    for phase in [ActivityLifecyclePhase::Completed, ActivityLifecyclePhase::Updated] {
        let (sender, _stream) = runtime_event_channel(MAX_TRACKED_ACTIVITIES + 3).unwrap();
        sender.send(RuntimeEvent::new(1, RuntimeEventKind::Started)).unwrap();
        for index in 0..=MAX_TRACKED_ACTIVITIES {
            sender.send(event(index as u64 + 2, index, ActivityLifecyclePhase::Completed)).unwrap();
        }
        let failure = sender.send(event(MAX_TRACKED_ACTIVITIES as u64 + 3, 0, phase)).unwrap_err();
        let expected = if phase == ActivityLifecyclePhase::Completed {
            "Activity emitted more than one completion"
        } else {
            "Activity emitted an observation after completion"
        };
        assert!(failure.to_string().contains(expected), "{failure}");
    }

    let (sender, _stream) = runtime_event_channel(MAX_OPERATION_ACTIVITIES + 2).unwrap();
    sender.send(RuntimeEvent::new(1, RuntimeEventKind::Started)).unwrap();
    for index in 0..MAX_OPERATION_ACTIVITIES {
        sender.send(event(index as u64 + 2, index, ActivityLifecyclePhase::Completed)).unwrap();
    }
    let failure = sender.send(event(MAX_OPERATION_ACTIVITIES as u64 + 2, MAX_OPERATION_ACTIVITIES, ActivityLifecyclePhase::Completed)).unwrap_err();
    assert!(failure.to_string().contains("Activity tracking budget exhausted"), "{failure}");
}

#[test]
fn event_channel_bounds_in_flight_activities_and_frees_completed_slots() {
    use super::lifecycle::MAX_TRACKED_ACTIVITIES;
    use crate::{RuntimeEvent, runtime_event_channel};

    let event = |sequence: u64, index: usize, phase: ActivityLifecyclePhase| {
        let status = if phase == ActivityLifecyclePhase::Completed {
            ActivityStatus::Completed
        } else {
            ActivityStatus::InProgress
        };
        let observation = ActivityObservation::new(
            ActivityId::new(format!("activity-{index}")).unwrap(),
            run_id(),
            ActivityKind::AssistantMessage,
            phase,
            status,
            Some(ActivityAssistantPhase::Final),
            ActivityDisclosure::ProviderDisplayContent,
        )
        .unwrap();
        RuntimeEvent::new(sequence, RuntimeEventKind::Activity(observation))
    };

    for complete_first in [false, true] {
        let (sender, _stream) = runtime_event_channel(MAX_TRACKED_ACTIVITIES + 5).unwrap();
        sender.send(RuntimeEvent::new(1, RuntimeEventKind::Started)).unwrap();
        for index in 0..MAX_TRACKED_ACTIVITIES {
            sender.send(event(index as u64 + 2, index, ActivityLifecyclePhase::Updated)).unwrap();
        }
        let next = MAX_TRACKED_ACTIVITIES as u64 + 2;
        if complete_first {
            sender.send(event(next, 0, ActivityLifecyclePhase::Completed)).unwrap();
            sender.send(event(next + 1, MAX_TRACKED_ACTIVITIES, ActivityLifecyclePhase::Updated))
                .expect("completion frees an in-flight slot");
            let failure = sender.send(event(next + 2, 0, ActivityLifecyclePhase::Updated)).unwrap_err();
            assert!(failure.to_string().contains("Activity emitted an observation after completion"), "{failure}");
        } else {
            let failure = sender.send(event(next, MAX_TRACKED_ACTIVITIES, ActivityLifecyclePhase::Updated)).unwrap_err();
            assert!(failure.to_string().contains("Activity tracking budget exhausted"), "{failure}");
        }
    }
}
