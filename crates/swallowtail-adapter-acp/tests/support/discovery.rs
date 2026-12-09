use std::sync::Arc;
use swallowtail_core::ExecutionHostId;
use swallowtail_runtime::HostServices;
use swallowtail_testkit::{FakeClock, FakeTaskService, ScriptedProcess, ScriptedProcessService};

#[derive(Clone)]
pub(crate) struct DiscoveryHost {
    processes: Arc<ScriptedProcessService>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ObservedProcess {
    pub arguments: Vec<String>,
}

impl DiscoveryHost {
    pub(crate) fn new(version: &str) -> Self {
        let process = ScriptedProcess::new().with_stdout(format!("{version}\n").into_bytes());
        Self {
            processes: Arc::new(ScriptedProcessService::with_process(process)),
        }
    }

    pub(crate) fn services(&self, host: ExecutionHostId) -> HostServices {
        HostServices::new(host)
            .with_task(Arc::new(FakeTaskService::threaded()))
            .with_time(Arc::new(FakeClock::default()))
            .with_process(self.processes.clone())
    }

    pub(crate) fn observed_process(&self) -> Option<ObservedProcess> {
        self.processes
            .started_requests()
            .into_iter()
            .last()
            .map(|request| ObservedProcess {
                arguments: request.arguments().map(str::to_owned).collect(),
            })
    }
}
