use futures_channel::oneshot;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use swallowtail_core::{SafeDiagnostic, sync::MutexExt as _};
use swallowtail_runtime::RuntimeFailure;

#[derive(Default)]
pub(super) struct TaskReapers {
    handles: Mutex<Vec<JoinHandle<()>>>,
    settling: Mutex<()>,
}

impl TaskReapers {
    pub(super) fn reserve(&self) -> Result<TaskReaper, RuntimeFailure> {
        let (sender, receiver) = mpsc::channel::<ReapWork>();
        let handle = thread::Builder::new()
            .name("swallowtail-fixture-task-reaper".to_owned())
            .spawn(move || {
                if let Ok(work) = receiver.recv() {
                    work.reap();
                }
            })
            .map_err(|_| {
                task_failure(
                    "swallowtail.testkit.task_reaper_unavailable",
                    "FakeTaskService could not reserve a reaper",
                )
            })?;
        self.track(handle);
        Ok(TaskReaper(Arc::new(Mutex::new(Some(sender)))))
    }

    fn track(&self, handle: JoinHandle<()>) {
        let mut handles = self.handles.lock_unpoisoned();
        let mut index = 0;
        while index < handles.len() {
            if handles[index].is_finished() {
                let _ = handles.swap_remove(index).join();
            } else {
                index += 1;
            }
        }
        handles.push(handle);
    }

    pub(super) fn join_all(&self) {
        let _settling = self.settling.lock_unpoisoned();
        let handles = std::mem::take(&mut *self.handles.lock_unpoisoned());
        for handle in handles {
            let _ = handle.join();
        }
    }
}

impl Drop for TaskReapers {
    fn drop(&mut self) {
        self.join_all();
    }
}

#[derive(Clone)]
pub(super) struct TaskReaper(Arc<Mutex<Option<mpsc::Sender<ReapWork>>>>);

impl TaskReaper {
    pub(super) fn accept(&self, work: ReapWork) -> Result<(), ReapWork> {
        let sender = self.0.lock_unpoisoned().take();
        match sender {
            Some(sender) => sender.send(work).map_err(|error| error.0),
            None => Err(work),
        }
    }

    pub(super) fn release(&self) {
        self.0.lock_unpoisoned().take();
    }
}

pub(super) struct ReapWork {
    pub(super) worker: JoinHandle<()>,
    completion: Option<oneshot::Sender<Result<(), RuntimeFailure>>>,
}

impl ReapWork {
    pub(super) fn relinquished(worker: JoinHandle<()>) -> Self {
        Self {
            worker,
            completion: None,
        }
    }

    pub(super) fn observe(
        worker: JoinHandle<()>,
        reserved: Option<&TaskReaper>,
        owner: &TaskReapers,
    ) -> oneshot::Receiver<Result<(), RuntimeFailure>> {
        let (sender, receiver) = oneshot::channel();
        let work = Self {
            worker,
            completion: Some(sender),
        };
        let unclaimed = match reserved {
            Some(reaper) => reaper.accept(work).err(),
            None => Some(work),
        };
        if let Some(work) = unclaimed {
            let reaper = thread::spawn(move || work.reap());
            if reserved.is_some() {
                // A completed worker may already have released its reserved lane.
                owner.track(reaper);
            }
        }
        receiver
    }

    fn reap(self) {
        let result = self.worker.join().map_err(|_| {
            task_failure(
                "swallowtail.testkit.task_panicked",
                "FakeTaskService task panicked",
            )
        });
        if let Some(completion) = self.completion {
            let _ = completion.send(result);
        }
    }
}

pub(super) fn task_failure(code: &'static str, message: &'static str) -> RuntimeFailure {
    RuntimeFailure::new(SafeDiagnostic::new(code, message))
}
