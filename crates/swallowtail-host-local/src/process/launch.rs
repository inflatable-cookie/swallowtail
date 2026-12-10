use super::validation::reject_env_shebang_without_interpreter;
use crate::child::{LocalProcessHandle, LocalProcessParts};
use crate::host::LocalProcessHost;
use crate::output::failure;
use std::io;
use std::process::{Child, Command, Stdio};
use swallowtail_runtime::{
    EXECUTABLE_NOT_FOUND_CODE, ExecutableRef, ProcessRequest, RuntimeFailure, ScopeId,
};

#[cfg(unix)]
use crate::durable_store::StoreCustody;
#[cfg(unix)]
use std::os::unix::process::CommandExt;

impl LocalProcessHost {
    pub(super) fn start_ordinary_process(
        &self,
        scope: &ScopeId,
        request: ProcessRequest,
    ) -> Result<LocalProcessHandle, RuntimeFailure> {
        let (executable, binding) = super::binding::resolve(request.executable())?;
        self.require_ordinary_launch(&executable)?;
        self.start_process(
            scope,
            &request,
            &executable,
            binding,
            #[cfg(unix)]
            None,
        )
    }

    #[cfg(unix)]
    pub(crate) fn start_durable_process(
        &self,
        scope: &ScopeId,
        request: ProcessRequest,
        approved_executable: &ExecutableRef,
        store: StoreCustody,
    ) -> Result<LocalProcessHandle, RuntimeFailure> {
        let (executable, binding) = super::binding::resolve(request.executable())?;
        if &executable != approved_executable {
            return Err(failure(
                "swallowtail.durable_store.executable_not_approved",
                "Executable is not approved for this durable store",
            ));
        }
        self.require_ordinary_launch(&executable)?;
        self.start_process(scope, &request, &executable, binding, Some(store))
    }

    pub(super) fn start_approved_process(
        &self,
        scope: &ScopeId,
        request: ProcessRequest,
    ) -> Result<LocalProcessHandle, RuntimeFailure> {
        self.start_process(
            scope,
            &request,
            request.executable(),
            None,
            #[cfg(unix)]
            None,
        )
    }

    fn start_process(
        &self,
        scope: &ScopeId,
        request: &ProcessRequest,
        executable: &ExecutableRef,
        binding: Option<&str>,
        #[cfg(unix)] mut store: Option<StoreCustody>,
    ) -> Result<LocalProcessHandle, RuntimeFailure> {
        self.validate_arguments(request)?;
        let launch = self.approved_launch(executable)?;
        self.validate_launch(launch, request)?;
        reject_env_shebang_without_interpreter(launch)?;
        let mut command = Command::new(launch.program());
        command
            .args(launch.prefix_arguments())
            .args(request.arguments())
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command.envs(launch.bootstrap_environment().iter().cloned());
        self.apply_environment(&mut command, request)?;
        #[cfg(unix)]
        if let Some(store) = &store {
            command.env("HOME", store.home());
        }
        self.apply_working_resource(&mut command, scope, request)?;
        if let Some(binding) = binding {
            super::binding::verify(launch, binding)?;
        }
        #[cfg(all(unix, not(target_os = "linux")))]
        let (mut group_owner, group_owner_id) = {
            let owner = spawn_process_group_owner()?;
            let owner_id = owner.id();
            (Some(owner), owner_id)
        };
        #[cfg(target_os = "linux")]
        let mut group_owner = None;
        #[cfg(target_os = "linux")]
        command.process_group(0);
        #[cfg(not(unix))]
        let mut group_owner = None;
        #[cfg(all(unix, not(target_os = "linux")))]
        {
            let group_id = i32::try_from(group_owner_id).map_err(|_| {
                failure(
                    "swallowtail.local_process.tree_ownership_unavailable",
                    "Local process tree identity is outside the supported range",
                )
            });
            let group_id = match group_id {
                Ok(group_id) => group_id,
                Err(error) => {
                    discard_process_group_owner(group_owner.take());
                    return Err(error);
                }
            };
            command.process_group(group_id);
        }
        #[cfg(unix)]
        if let Some(store) = &mut store
            && let Err(error) = store.mark_starting()
        {
            discard_process_group_owner(group_owner.take());
            return Err(error);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                discard_process_group_owner(group_owner.take());
                let diagnostic = if error.kind() == io::ErrorKind::NotFound {
                    failure(EXECUTABLE_NOT_FOUND_CODE, "Local executable was not found")
                } else {
                    failure(
                        "swallowtail.local_process.spawn_failed",
                        "Local process could not be started",
                    )
                };
                #[cfg(unix)]
                if let Some(store) = store
                    && let Err(error) = store.release()
                {
                    return Err(diagnostic.with_cleanup(
                        swallowtail_runtime::CleanupOutcome::Failed(error.diagnostic().clone()),
                    ));
                }
                return Err(diagnostic);
            }
        };
        #[cfg(unix)]
        if let Some(custody) = &mut store
            && let Err(error) = custody.mark_running(&child)
        {
            let cleanup = crate::process_exit::cleanup_owned_process(&mut child, &mut group_owner)
                .and_then(|()| {
                    store
                        .take()
                        .map_or(Ok(()), |store| store.release_after_wait(&mut child))
                });
            return Err(error.with_cleanup(cleanup.map_or_else(
                |error| swallowtail_runtime::CleanupOutcome::Failed(error.diagnostic().clone()),
                |()| swallowtail_runtime::CleanupOutcome::Clean,
            )));
        }
        // A startup error after the PID was recorded leaves the next caller
        // able to verify the predecessor using that record.
        let stdin = match child.stdin.take() {
            Some(stdin) => stdin,
            None => {
                let _ = crate::process_exit::cleanup_owned_process(&mut child, &mut group_owner);
                return Err(failure(
                    "swallowtail.local_process.stdin_unavailable",
                    "Local process input is unavailable",
                ));
            }
        };
        let stdout = match child.stdout.take() {
            Some(stdout) => stdout,
            None => {
                let _ = crate::process_exit::cleanup_owned_process(&mut child, &mut group_owner);
                return Err(failure(
                    "swallowtail.local_process.stdout_unavailable",
                    "Local process output is unavailable",
                ));
            }
        };
        let stderr = match child.stderr.take() {
            Some(stderr) => stderr,
            None => {
                let _ = crate::process_exit::cleanup_owned_process(&mut child, &mut group_owner);
                return Err(failure(
                    "swallowtail.local_process.stderr_unavailable",
                    "Local process error output is unavailable",
                ));
            }
        };
        LocalProcessHandle::supervise(
            LocalProcessParts {
                child,
                group_owner,
                #[cfg(unix)]
                store,
                stdin,
                stdout,
                stderr,
            },
            self.limits,
        )
    }

    fn apply_environment(
        &self,
        command: &mut Command,
        request: &ProcessRequest,
    ) -> Result<(), RuntimeFailure> {
        for reference in request.environment() {
            let values = self.approvals.environments.get(reference).ok_or_else(|| {
                failure(
                    "swallowtail.local_process.environment_not_approved",
                    "Local environment reference is not approved",
                )
            })?;
            command.envs(values.iter().cloned());
        }
        Ok(())
    }

    fn apply_working_resource(
        &self,
        command: &mut Command,
        scope: &ScopeId,
        request: &ProcessRequest,
    ) -> Result<(), RuntimeFailure> {
        if let Some(reference) = request.working_resource() {
            let approved = self.approvals.working_resources.get(reference).cloned();
            let path = approved
                .or_else(|| self.materialization.working_resource_path(scope, reference))
                .ok_or_else(|| {
                    failure(
                        "swallowtail.local_process.working_resource_not_approved",
                        "Local working-resource reference is not approved",
                    )
                })?;
            command.current_dir(path);
        }
        Ok(())
    }
}

#[cfg(all(unix, not(target_os = "linux")))]
fn spawn_process_group_owner() -> Result<Child, RuntimeFailure> {
    let mut command = Command::new("/bin/sleep");
    command
        .arg("86400")
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command.process_group(0);
    command.spawn().map_err(|_| {
        failure(
            "swallowtail.local_process.tree_owner_spawn_failed",
            "Local process tree owner could not be started",
        )
    })
}

fn discard_process_group_owner(owner: Option<Child>) {
    if let Some(mut owner) = owner {
        let _ = owner.kill();
        let _ = owner.wait();
    }
}
