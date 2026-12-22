#[allow(
    unused_imports,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
use crate::support;

#[path = "dual_driver.rs"]
mod dual_driver;
#[path = "exec_deadline.rs"]
mod exec_deadline;
#[path = "exec_run.rs"]
mod exec_run;
#[path = "exec_validation.rs"]
mod exec_validation;
#[path = "exec_verbosity.rs"]
mod exec_verbosity;
#[path = "installed_discovery.rs"]
mod installed_discovery;
#[path = "prepared.rs"]
mod prepared;
#[path = "prepared_profiles.rs"]
pub(crate) mod prepared_profiles;
#[path = "structured_run_parity.rs"]
mod structured_run_parity;
#[path = "version_range.rs"]
mod version_range;
