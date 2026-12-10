use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

pub(crate) const MAXIMUM_BOOTSTRAP_ENVIRONMENT_BINDINGS: usize = 32;
pub(crate) const MAXIMUM_BOOTSTRAP_ENVIRONMENT_BYTES: usize = 16 * 1024;

/// One host-approved native or interpreted process launch.
///
/// The launch stays behind an opaque `ExecutableRef`. Its program, immutable
/// prefix arguments, and bootstrap environment are never portable runtime
/// records.
#[derive(Clone)]
pub struct LocalExecutableLaunch {
    program: PathBuf,
    script: Option<PathBuf>,
    prefix_arguments: Vec<OsString>,
    bootstrap_environment: Vec<(OsString, OsString)>,
    reject_node_startup_environment: bool,
}

impl LocalExecutableLaunch {
    /// Creates the zero-prefix, empty-bootstrap native launch shape.
    #[must_use]
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            script: None,
            prefix_arguments: Vec::new(),
            bootstrap_environment: Vec::new(),
            reject_node_startup_environment: false,
        }
    }

    /// Approves an interpreted script: exact interpreter plus the script path
    /// as the immutable first argument.
    ///
    /// Use this for npm/`env` shebang launchers. Approving the script alone
    /// fails once ambient `PATH` is cleared.
    #[must_use]
    pub fn interpreted_script(interpreter: impl Into<PathBuf>, script: impl Into<PathBuf>) -> Self {
        let script = script.into();
        let mut launch =
            Self::new(interpreter).with_prefix_arguments([OsString::from(script.as_os_str())]);
        launch.script = Some(script);
        launch
    }

    /// Fixes arguments that the host places before driver-owned arguments.
    #[must_use]
    pub fn with_prefix_arguments(mut self, arguments: impl IntoIterator<Item = OsString>) -> Self {
        self.prefix_arguments = arguments.into_iter().collect();
        self.script = None;
        self
    }

    /// Fixes launcher-only environment applied after ambient environment is
    /// cleared and before explicit request environment.
    #[must_use]
    pub fn with_bootstrap_environment(
        mut self,
        values: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Self {
        self.bootstrap_environment = values.into_iter().collect();
        self
    }

    /// Rejects Node and dynamic-loader environment controls before spawning.
    ///
    /// This filter is only one admission check. It does not attest the
    /// interpreter, its arguments, the guard or the bytes Node will load.
    #[must_use]
    pub fn with_node_startup_environment_filter(mut self) -> Self {
        self.reject_node_startup_environment = true;
        self
    }

    pub(crate) fn rejects_node_startup_environment(&self) -> bool {
        self.reject_node_startup_environment
    }

    pub(crate) fn program(&self) -> &Path {
        &self.program
    }

    pub(crate) fn script(&self) -> Option<&Path> {
        self.script.as_deref()
    }

    pub(crate) fn prefix_arguments(&self) -> &[OsString] {
        &self.prefix_arguments
    }

    pub(crate) fn bootstrap_environment(&self) -> &[(OsString, OsString)] {
        &self.bootstrap_environment
    }
}

impl fmt::Debug for LocalExecutableLaunch {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LocalExecutableLaunch")
            .field("program", &"<redacted>")
            .field("prefix_argument_count", &self.prefix_arguments.len())
            .field(
                "bootstrap_environment_count",
                &self.bootstrap_environment.len(),
            )
            .finish()
    }
}
