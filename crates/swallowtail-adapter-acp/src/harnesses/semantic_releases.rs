use swallowtail_core::{
    InterfaceBehaviorRevision, InterfaceCompatibilityClaim, InterfaceCompatibilityClaimId,
    InterfaceNewerVersionPosture, InterfaceSupportStatus, InterfaceVersion, InterfaceVersionAxis,
    InterfaceVersionBinding, InterfaceVersionScheme, InterfaceVersionSegment,
};

pub(super) struct SemanticReleases {
    pub executable: &'static str,
    pub axis: &'static str,
    pub claim_id: &'static str,
    pub behavior: &'static str,
    pub qualified: &'static [&'static str],
    pub newer: InterfaceNewerVersionPosture,
}

impl SemanticReleases {
    #[expect(
        clippy::expect_used,
        reason = "constructor input is a static literal that always satisfies its checks"
    )]
    pub(super) fn claim(&self) -> InterfaceCompatibilityClaim {
        self.checked_claim().expect("static release claim is valid")
    }

    #[expect(
        clippy::expect_used,
        reason = "every descriptor lists at least one qualified release"
    )]
    pub(super) const fn latest_qualified(&self) -> &'static str {
        self.qualified
            .last()
            .expect("a descriptor has qualified evidence")
    }

    fn checked_claim(&self) -> Option<InterfaceCompatibilityClaim> {
        let axis = InterfaceVersionAxis::new(self.axis).ok()?;
        let id = InterfaceCompatibilityClaimId::new(self.claim_id).ok()?;
        let behavior = InterfaceBehaviorRevision::new(self.behavior).ok()?;
        let segments = self
            .qualified
            .iter()
            .map(|release| {
                InterfaceVersion::new(*release).map(|version| {
                    InterfaceVersionSegment::exact(
                        version,
                        behavior.clone(),
                        InterfaceSupportStatus::Maintained,
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        InterfaceCompatibilityClaim::new(
            id,
            axis,
            InterfaceVersionScheme::Semantic,
            self.newer,
            segments,
            [],
        )
        .ok()
    }

    pub(super) fn parse_stdout(&self, output: &[u8]) -> Option<InterfaceVersionBinding> {
        let output = std::str::from_utf8(output).ok()?;
        let exact = output.strip_suffix('\n').unwrap_or(output);
        let exact = exact
            .strip_prefix(self.executable)
            .and_then(|rest| rest.strip_prefix(' '))
            .unwrap_or(exact);
        self.bind(exact)
    }

    pub(super) fn bind(&self, value: &str) -> Option<InterfaceVersionBinding> {
        if value.is_empty() || value.len() > 32 || value.trim() != value {
            return None;
        }
        let parsed = semver::Version::parse(value).ok()?;
        if !parsed.pre.is_empty() || !parsed.build.is_empty() {
            return None;
        }
        let admits = match self.newer {
            InterfaceNewerVersionPosture::AllowUnverified => {
                parsed >= semver::Version::parse(self.qualified.first()?).ok()?
            }
            InterfaceNewerVersionPosture::QualifiedOnly => self.qualified.contains(&value),
        };
        let axis = InterfaceVersionAxis::new(self.axis).ok()?;
        let version = InterfaceVersion::new(value).ok()?;
        admits.then_some(InterfaceVersionBinding::new(axis, version))
    }
}

pub(super) struct SemanticSegment {
    pub baseline: &'static str,
    pub latest: &'static str,
    pub behavior: &'static str,
}

pub(super) struct SemanticWindow {
    pub executable: &'static str,
    pub axis: &'static str,
    pub claim_id: &'static str,
    pub segments: &'static [SemanticSegment],
    pub exclusions: &'static [&'static str],
    pub newer: InterfaceNewerVersionPosture,
    pub accept_executable_prefix: bool,
    pub stable_only: bool,
    pub max_bytes: usize,
}

impl SemanticWindow {
    #[expect(
        clippy::expect_used,
        reason = "constructor input is a static literal that always satisfies its checks"
    )]
    pub(super) fn claim(&self) -> InterfaceCompatibilityClaim {
        self.checked_claim().expect("static window claim is valid")
    }

    #[expect(
        clippy::expect_used,
        reason = "every descriptor lists at least one qualified release"
    )]
    pub(super) const fn latest_qualified(&self) -> &'static str {
        self.segments
            .last()
            .expect("a descriptor has qualified evidence")
            .latest
    }

    fn checked_claim(&self) -> Option<InterfaceCompatibilityClaim> {
        let axis = InterfaceVersionAxis::new(self.axis).ok()?;
        let id = InterfaceCompatibilityClaimId::new(self.claim_id).ok()?;
        let segments = self
            .segments
            .iter()
            .map(|segment| {
                Some(InterfaceVersionSegment::new(
                    InterfaceVersion::new(segment.baseline).ok()?,
                    InterfaceVersion::new(segment.latest).ok()?,
                    InterfaceBehaviorRevision::new(segment.behavior).ok()?,
                    InterfaceSupportStatus::Maintained,
                ))
            })
            .collect::<Option<Vec<_>>>()?;
        let exclusions = self
            .exclusions
            .iter()
            .map(|excluded| InterfaceVersion::new(*excluded))
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        InterfaceCompatibilityClaim::new(
            id,
            axis,
            InterfaceVersionScheme::Semantic,
            self.newer,
            segments,
            exclusions,
        )
        .ok()
    }

    pub(super) fn parse_stdout(&self, output: &[u8]) -> Option<InterfaceVersionBinding> {
        let output = std::str::from_utf8(output).ok()?;
        let exact = output.strip_suffix('\n').unwrap_or(output);
        let exact = if self.accept_executable_prefix {
            exact
                .strip_prefix(self.executable)
                .and_then(|rest| rest.strip_prefix(' '))
                .unwrap_or(exact)
        } else {
            exact
        };
        if exact.bytes().any(|byte| byte.is_ascii_whitespace()) {
            return None;
        }
        self.bind(exact)
    }

    pub(super) fn bind(&self, value: &str) -> Option<InterfaceVersionBinding> {
        if value.is_empty()
            || value.len() > self.max_bytes
            || value.trim() != value
            || value.chars().any(char::is_control)
        {
            return None;
        }
        let parsed = semver::Version::parse(value).ok()?;
        if self.stable_only && (!parsed.pre.is_empty() || !parsed.build.is_empty()) {
            return None;
        }
        let axis = InterfaceVersionAxis::new(self.axis).ok()?;
        let version = InterfaceVersion::new(value).ok()?;
        Some(InterfaceVersionBinding::new(axis, version))
    }
}
