use super::validation::reject_env_shebang_without_interpreter;
use crate::child::{LocalProcessHandle, LocalProcessParts};
use crate::host::LocalProcessHost;
use crate::output::failure;
use crate::process_exit::GroupOwner;
use std::io;
use std::process::{Command, Stdio};
use swallowtail_runtime::{
    CleanupOutcome, EXECUTABLE_NOT_FOUND_CODE, ExecutableRef, ProcessRequest, RuntimeFailure,
    ScopeId,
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
        #[cfg(not(target_os = "macos"))]
        if self.approvals.macos_parent_aware_owner.is_some() {
            return Err(failure(
                "swallowtail.local_process.tree_owner_unsupported",
                "The selected process tree owner requires macOS",
            ));
        }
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
        #[cfg(target_os = "macos")]
        let mut group_owner = Some(set_up_macos_process_group(
            &mut command,
            self.approvals.macos_parent_aware_owner.as_ref(),
        )?);
        #[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
        let mut group_owner = Some(set_up_process_group(&mut command)?);
        #[cfg(target_os = "linux")]
        command.process_group(0);
        #[cfg(any(not(unix), target_os = "linux"))]
        let mut group_owner = None;
        #[cfg(unix)]
        if let Some(store) = &mut store
            && let Err(error) = store.mark_starting()
        {
            return Err(match discard_process_group_owner(group_owner.take()) {
                Some(cleanup) => error.with_cleanup(cleanup),
                None => error,
            });
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                let owner_cleanup = discard_process_group_owner(group_owner.take());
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
                    return Err(
                        diagnostic.with_cleanup(CleanupOutcome::Failed(error.diagnostic().clone()))
                    );
                }
                return Err(match owner_cleanup {
                    Some(cleanup) => diagnostic.with_cleanup(cleanup),
                    None => diagnostic,
                });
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
                |error| CleanupOutcome::Failed(error.diagnostic().clone()),
                |()| CleanupOutcome::Clean,
            )));
        }
        #[cfg(target_os = "macos")]
        if group_owner
            .as_ref()
            .is_some_and(GroupOwner::unexpected_exit)
        {
            let cleanup = crate::process_exit::cleanup_owned_process(&mut child, &mut group_owner)
                .and_then(|()| {
                    store
                        .take()
                        .map_or(Ok(()), |store| store.release_after_wait(&mut child))
                });
            return Err(
                crate::process_exit::owner_lost().with_cleanup(cleanup.map_or_else(
                    |error| CleanupOutcome::Failed(error.diagnostic().clone()),
                    |()| CleanupOutcome::Clean,
                )),
            );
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

#[cfg(target_os = "macos")]
fn set_up_macos_process_group(
    command: &mut Command,
    approval: Option<&crate::LocalTrustedRuntime>,
) -> Result<GroupOwner, RuntimeFailure> {
    let owner = if let Some(approval) = approval {
        // Darwin std uses synchronous posix_spawn for this command shape.
        // Absolute programs and the Darwin 19 (macOS 10.15) addchdir action
        // keep it on that path when a working resource is selected.
        let has_spawn_chdir = nix::sys::utsname::uname().ok().is_some_and(|version| {
            version
                .release()
                .to_str()
                .and_then(|release| release.split('.').next())
                .and_then(|major| major.parse::<u32>().ok())
                .is_some_and(|major| major >= 19)
        });
        if !has_spawn_chdir || !std::path::Path::new(command.get_program()).is_absolute() {
            return Err(failure(
                "swallowtail.local_process.tree_owner_unsupported_launch",
                "The selected owner requires macOS 10.15 or later and an absolute payload program",
            ));
        }
        GroupOwner::spawn_parent_aware(approval)?
    } else {
        GroupOwner::spawn().map_err(|_| {
            failure(
                "swallowtail.local_process.tree_owner_spawn_failed",
                "Local process tree owner could not be started",
            )
        })?
    };
    command.process_group(owner.group_id());
    Ok(owner)
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn set_up_process_group(command: &mut Command) -> Result<GroupOwner, RuntimeFailure> {
    let owner = {
        let mut helper = Command::new("/bin/sleep");
        helper
            .arg("86400")
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        helper.process_group(0);
        helper.spawn()
    };
    let owner = owner.map_err(|_| {
        failure(
            "swallowtail.local_process.tree_owner_spawn_failed",
            "Local process tree owner could not be started",
        )
    })?;
    let group_id = match i32::try_from(owner.id()) {
        Ok(group_id) => group_id,
        Err(_) => {
            let _ = discard_process_group_owner(Some(owner));
            return Err(failure(
                "swallowtail.local_process.tree_ownership_unavailable",
                "Local process tree identity is outside the supported range",
            ));
        }
    };
    command.process_group(group_id);
    Ok(owner)
}

fn discard_process_group_owner(owner: Option<GroupOwner>) -> Option<CleanupOutcome> {
    let mut owner = owner?;
    #[cfg(target_os = "macos")]
    if owner.is_parent_aware() {
        return Some(owner.discard());
    }
    let _ = owner.kill();
    let _ = owner.wait();
    None
}
