use crate::output::failure;
use std::future::Future;
use std::pin::Pin;
use std::process::Child;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use swallowtail_core::sync::MutexExt as _;
use swallowtail_runtime::RuntimeFailure;

#[cfg(target_os = "macos")]
use nix::sys::signal::Signal;
#[cfg(all(unix, not(target_os = "macos")))]
use nix::sys::signal::{Signal, killpg};
#[cfg(all(unix, not(target_os = "macos")))]
use nix::unistd::Pid;
#[cfg(windows)]
use std::process::{Command, Stdio};

#[cfg(target_os = "macos")]
mod macos_owner;
mod supervision;

#[cfg(target_os = "macos")]
pub(crate) use macos_owner::GroupOwner;
#[cfg(not(target_os = "macos"))]
pub(crate) type GroupOwner = Child;

pub(crate) use supervision::{ChildCommand, ReaderSupervision, supervise_child};

#[cfg(target_os = "macos")]
pub(crate) fn owner_lost() -> RuntimeFailure {
    failure(
        "swallowtail.local_process.tree_owner_lost",
        "Local process tree owner exited before cleanup",
    )
}

#[derive(Default)]
struct ExitInner {
    result: Option<Result<swallowtail_runtime::ProcessExit, RuntimeFailure>>,
    waiters: Vec<Waker>,
}

#[derive(Default)]
pub(crate) struct ExitState {
    inner: Mutex<ExitInner>,
}

impl ExitState {
    pub(crate) fn complete(
        &self,
        result: Result<swallowtail_runtime::ProcessExit, RuntimeFailure>,
    ) {
        let waiters = {
            let mut inner = self.inner.lock_unpoisoned();
            if inner.result.is_some() {
                return;
            }
            inner.result = Some(result);
            std::mem::take(&mut inner.waiters)
        };
        for waiter in waiters {
            waiter.wake();
        }
    }

    pub(crate) fn future(self: &Arc<Self>) -> ExitFuture {
        ExitFuture {
            state: Arc::clone(self),
        }
    }

    pub(crate) fn is_complete(&self) -> bool {
        self.inner.lock_unpoisoned().result.is_some()
    }
}

pub(crate) struct ExitFuture {
    state: Arc<ExitState>,
}

impl Future for ExitFuture {
    type Output = Result<swallowtail_runtime::ProcessExit, RuntimeFailure>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut inner = self.state.inner.lock_unpoisoned();
        if let Some(result) = &inner.result {
            Poll::Ready(result.clone())
        } else {
            if !inner
                .waiters
                .iter()
                .any(|waiter| waiter.will_wake(context.waker()))
            {
                inner.waiters.push(context.waker().clone());
            }
            Poll::Pending
        }
    }
}

/// Terminates a process group while its identity is anchored by a child.
///
/// Linux holds the root unreaped until after signalling. Other Unix systems
/// retain a separate live group owner. On macOS, signalling a group containing
/// only a zombie returns EPERM, indistinguishable from a real permission error;
/// a live owner makes successful cleanup distinguishable from failure.
pub(crate) fn terminate_process_tree(
    group_owner: Option<&GroupOwner>,
    root_process_id: u32,
    force: bool,
) -> Result<(), RuntimeFailure> {
    #[cfg(unix)]
    {
        let _ = (group_owner, root_process_id, force);
        #[cfg(target_os = "linux")]
        let group_id = i32::try_from(root_process_id).map_err(|_| {
            failure(
                "swallowtail.local_process.tree_ownership_unavailable",
                "Local process tree identity is outside the supported range",
            )
        })?;
        #[cfg(all(unix, not(target_os = "linux")))]
        let owner = group_owner.ok_or_else(|| {
            failure(
                "swallowtail.local_process.tree_ownership_unavailable",
                "Local process tree ownership is unavailable",
            )
        })?;
        #[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
        let group_id = i32::try_from(owner.id()).map_err(|_| {
            failure(
                "swallowtail.local_process.tree_ownership_unavailable",
                "Local process tree identity is outside the supported range",
            )
        })?;
        let signal = if force {
            Signal::SIGKILL
        } else {
            Signal::SIGTERM
        };
        #[cfg(target_os = "macos")]
        let result = owner.signal_group(signal);
        #[cfg(not(target_os = "macos"))]
        let result = killpg(Pid::from_raw(group_id), signal);
        #[cfg(target_os = "linux")]
        if result == Err(nix::errno::Errno::ESRCH) {
            return Ok(());
        }
        result.map_err(|_| {
            failure(
                "swallowtail.local_process.tree_termination_failed",
                "Local process tree could not be terminated",
            )
        })
    }

    #[cfg(windows)]
    {
        let _ = group_owner;
        let mut command = Command::new(r"C:\Windows\System32\taskkill.exe");
        command
            .args(["/PID", &root_process_id.to_string(), "/T"])
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if force {
            command.arg("/F");
        }
        if command
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
        {
            Ok(())
        } else {
            Err(failure(
                "swallowtail.local_process.tree_termination_failed",
                "Local process tree could not be terminated",
            ))
        }
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = (group_owner, root_process_id, force);
        Err(failure(
            "swallowtail.local_process.tree_ownership_unavailable",
            "Local process tree ownership is unavailable",
        ))
    }
}

/// Cleans up a process before its supervisor has reaped the root.
pub(crate) fn cleanup_owned_process(
    child: &mut Child,
    group_owner: &mut Option<GroupOwner>,
) -> Result<(), RuntimeFailure> {
    let mut cleanup_error = None;
    if cfg!(target_os = "linux") || group_owner.is_some() {
        if let Err(error) = terminate_process_tree(group_owner.as_ref(), child.id(), true) {
            cleanup_error = Some(error);
            let _ = child.kill();
        }
    } else if child.kill().is_err() {
        cleanup_error = Some(failure(
            "swallowtail.local_process.force_stop_failed",
            "Local process could not be force-stopped",
        ));
    }
    #[cfg(target_os = "macos")]
    if group_owner
        .as_ref()
        .is_some_and(GroupOwner::is_parent_aware)
    {
        let _ = child.kill();
    }
    if child.wait().is_err() && cleanup_error.is_none() {
        cleanup_error = Some(failure(
            "swallowtail.local_process.wait_failed",
            "Local process exit could not be observed",
        ));
    }
    if let Some(mut owner) = group_owner.take() {
        if cleanup_error.is_some() {
            let _ = owner.kill();
        }
        if owner.wait().is_err() && cleanup_error.is_none() {
            cleanup_error = Some(failure(
                "swallowtail.local_process.tree_join_failed",
                "Local process tree owner could not be joined",
            ));
        }
    }
    cleanup_error.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    #[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
    use std::process::Command;

    #[cfg(not(target_os = "linux"))]
    use super::terminate_process_tree;

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn tree_termination_requires_a_live_group_owner() {
        let failure = terminate_process_tree(None, 1, true).expect_err("owner is required");
        assert_eq!(
            failure.diagnostic().code(),
            "swallowtail.local_process.tree_ownership_unavailable"
        );
    }

    #[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
    #[test]
    fn failed_tree_termination_is_reported_without_signalling_a_foreign_group() {
        let mut child = Command::new("/bin/sleep")
            .arg("5")
            .spawn()
            .expect("fixture process starts");
        let failure = terminate_process_tree(Some(&child), child.id(), true)
            .expect_err("a child outside its own process group cannot be tree-terminated");
        assert_eq!(
            failure.diagnostic().code(),
            "swallowtail.local_process.tree_termination_failed"
        );
        child.kill().expect("fixture process stops");
        child.wait().expect("fixture process joins");
    }
}
