//! Interface-version selection for the Claude Agent SDK sidecar route.
//!
//! Five axes bind the SDK wrapper, the native binary declared by its shipped
//! manifest, the approved Node runtime, the private sidecar wire, and the
//! source-tagged sidecar revision. The package/native axes retain their
//! baselines and claim IDs while extending across every published hop through
//! `0.3.356`. Publications missing an exact SDK pair are explicit claim
//! exclusions on both axes, so they assess
//! incompatible on the claims themselves. The independent Node axis is
//! maintained through `22.23.3` (Research 387). Wire and sidecar source stay
//! exact. Package/native versions are checked together; no Claude Code or ACP
//! qualification transfers here.

use super::{
    CLAUDE_AGENT_SDK_BASELINE_VERSION, CLAUDE_AGENT_SDK_BEHAVIOR,
    CLAUDE_AGENT_SDK_NATIVE_BASELINE_VERSION, CLAUDE_AGENT_SDK_NATIVE_VERSION,
    CLAUDE_AGENT_SDK_NODE_RUNTIME, CLAUDE_AGENT_SDK_SIDECAR_SOURCE_TAG, CLAUDE_AGENT_SDK_VERSION,
    CLAUDE_AGENT_SDK_WIRE,
};
use crate::sdk::failure::failure;
use swallowtail_core::{
    InterfaceBehaviorRevision, InterfaceCompatibilityClaim, InterfaceCompatibilityClaimId,
    InterfaceNewerVersionPosture, InterfaceSupportStatus, InterfaceVersion, InterfaceVersionAxis,
    InterfaceVersionBinding, InterfaceVersionScheme, PreflightPlan,
};
use swallowtail_runtime::RuntimeFailure;

/// Semantic-version axis for the exact SDK wrapper package.
pub const CLAUDE_AGENT_SDK_PACKAGE_AXIS: &str = "claude-agent.sdk.package";
/// Semantic-version axis for the exact native binary the wrapper delivers.
pub const CLAUDE_AGENT_SDK_NATIVE_AXIS: &str = "claude-agent.sdk.native";
/// Semantic-version axis for the exact approved Node runtime.
pub const CLAUDE_AGENT_SDK_NODE_AXIS: &str = "claude-agent.sdk.node";
/// Opaque axis for the private sidecar wire identity.
pub const CLAUDE_AGENT_SDK_WIRE_AXIS: &str = "claude-agent.sdk.wire";
/// Opaque axis for the source-tagged sidecar revision.
pub const CLAUDE_AGENT_SDK_SIDECAR_AXIS: &str = "claude-agent.sdk.sidecar";

/// One exact package/native pair qualified for the maintained SDK segment.
///
/// The package and native axes are independently bound in the preflight plan,
/// while this closed set ensures that only an artifact-backed coupled pair can
/// be selected for preparation. A pair is one row of the static
/// [maintained table](ClaudeAgentSdkPackageNativePair::maintained), so
/// extending the window is one table row rather than one variant plus two
/// parallel `match` blocks.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ClaudeAgentSdkPackageNativePair(u8);

/// One maintained row: the wrapper package and the native binary it embeds.
struct PairVersions {
    package: &'static str,
    native: &'static str,
}

/// Every artifact-backed coupled pair, ordered by publication.
///
/// Unpublished SDK points are absent even when the native patch exists
/// on another route.
const MAINTAINED_PAIRS: [PairVersions; 65] = [
    PairVersions {
        package: "0.3.284",
        native: "2.1.284",
    },
    PairVersions {
        package: "0.3.285",
        native: "2.1.285",
    },
    PairVersions {
        package: "0.3.286",
        native: "2.1.286",
    },
    PairVersions {
        package: "0.3.287",
        native: "2.1.287",
    },
    PairVersions {
        package: "0.3.288",
        native: "2.1.288",
    },
    PairVersions {
        package: "0.3.289",
        native: "2.1.289",
    },
    PairVersions {
        package: "0.3.290",
        native: "2.1.290",
    },
    PairVersions {
        package: "0.3.291",
        native: "2.1.291",
    },
    PairVersions {
        package: "0.3.292",
        native: "2.1.292",
    },
    PairVersions {
        package: "0.3.293",
        native: "2.1.293",
    },
    PairVersions {
        package: "0.3.294",
        native: "2.1.294",
    },
    PairVersions {
        package: "0.3.295",
        native: "2.1.295",
    },
    PairVersions {
        package: "0.3.296",
        native: "2.1.296",
    },
    PairVersions {
        package: "0.3.299",
        native: "2.1.299",
    },
    PairVersions {
        package: "0.3.300",
        native: "2.1.300",
    },
    PairVersions {
        package: "0.3.301",
        native: "2.1.301",
    },
    PairVersions {
        package: "0.3.302",
        native: "2.1.302",
    },
    PairVersions {
        package: "0.3.303",
        native: "2.1.303",
    },
    PairVersions {
        package: "0.3.304",
        native: "2.1.304",
    },
    PairVersions {
        package: "0.3.305",
        native: "2.1.305",
    },
    PairVersions {
        package: "0.3.306",
        native: "2.1.306",
    },
    PairVersions {
        package: "0.3.307",
        native: "2.1.307",
    },
    PairVersions {
        package: "0.3.308",
        native: "2.1.308",
    },
    PairVersions {
        package: "0.3.309",
        native: "2.1.309",
    },
    PairVersions {
        package: "0.3.310",
        native: "2.1.310",
    },
    PairVersions {
        package: "0.3.311",
        native: "2.1.311",
    },
    PairVersions {
        package: "0.3.312",
        native: "2.1.312",
    },
    PairVersions {
        package: "0.3.314",
        native: "2.1.314",
    },
    PairVersions {
        package: "0.3.315",
        native: "2.1.315",
    },
    PairVersions {
        package: "0.3.316",
        native: "2.1.316",
    },
    PairVersions {
        package: "0.3.317",
        native: "2.1.317",
    },
    PairVersions {
        package: "0.3.318",
        native: "2.1.318",
    },
    PairVersions {
        package: "0.3.319",
        native: "2.1.319",
    },
    PairVersions {
        package: "0.3.321",
        native: "2.1.321",
    },
    PairVersions {
        package: "0.3.322",
        native: "2.1.322",
    },
    PairVersions {
        package: "0.3.323",
        native: "2.1.323",
    },
    PairVersions {
        package: "0.3.324",
        native: "2.1.324",
    },
    PairVersions {
        package: "0.3.325",
        native: "2.1.325",
    },
    PairVersions {
        package: "0.3.326",
        native: "2.1.326",
    },
    PairVersions {
        package: "0.3.327",
        native: "2.1.327",
    },
    PairVersions {
        package: "0.3.328",
        native: "2.1.328",
    },
    PairVersions {
        package: "0.3.329",
        native: "2.1.329",
    },
    PairVersions {
        package: "0.3.330",
        native: "2.1.330",
    },
    PairVersions {
        package: "0.3.331",
        native: "2.1.331",
    },
    PairVersions {
        package: "0.3.332",
        native: "2.1.332",
    },
    PairVersions {
        package: "0.3.333",
        native: "2.1.333",
    },
    PairVersions {
        package: "0.3.334",
        native: "2.1.334",
    },
    PairVersions {
        package: "0.3.335",
        native: "2.1.335",
    },
    PairVersions {
        package: "0.3.336",
        native: "2.1.336",
    },
    PairVersions {
        package: "0.3.337",
        native: "2.1.337",
    },
    PairVersions {
        package: "0.3.339",
        native: "2.1.339",
    },
    PairVersions {
        package: "0.3.340",
        native: "2.1.340",
    },
    PairVersions {
        package: "0.3.341",
        native: "2.1.341",
    },
    PairVersions {
        package: "0.3.345",
        native: "2.1.345",
    },
    PairVersions {
        package: "0.3.346",
        native: "2.1.346",
    },
    PairVersions {
        package: "0.3.347",
        native: "2.1.347",
    },
    PairVersions {
        package: "0.3.348",
        native: "2.1.348",
    },
    PairVersions {
        package: "0.3.349",
        native: "2.1.349",
    },
    PairVersions {
        package: "0.3.350",
        native: "2.1.350",
    },
    PairVersions {
        package: "0.3.351",
        native: "2.1.351",
    },
    PairVersions {
        package: "0.3.352",
        native: "2.1.352",
    },
    PairVersions {
        package: "0.3.353",
        native: "2.1.353",
    },
    PairVersions {
        package: "0.3.354",
        native: "2.1.354",
    },
    PairVersions {
        package: "0.3.355",
        native: "2.1.355",
    },
    PairVersions {
        package: "0.3.356",
        native: "2.1.356",
    },
];

impl ClaudeAgentSdkPackageNativePair {
    /// The unchanged default selected by [`ClaudeAgentSdkSessionPreparation`](crate::sdk::ClaudeAgentSdkSessionPreparation).
    pub const DEFAULT: Self = Self(9);

    /// Released array of the 50 coupled pairs through SDK `0.3.337`.
    ///
    /// Use [`Self::maintained`] to enumerate the current window.
    pub const MAINTAINED: [Self; 50] = Self::pair_ids();

    /// Every maintained coupled pair, ordered by publication.
    #[must_use]
    pub const fn maintained() -> &'static [Self] {
        const PAIRS: [ClaudeAgentSdkPackageNativePair; MAINTAINED_PAIRS.len()] =
            ClaudeAgentSdkPackageNativePair::pair_ids();
        &PAIRS
    }

    const fn pair_ids<const COUNT: usize>() -> [Self; COUNT] {
        assert!(COUNT <= MAINTAINED_PAIRS.len() && COUNT <= 256);
        let mut pairs = [Self(0); COUNT];
        let mut index = 0;
        while index < COUNT {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "the assertion above bounds the index below 256"
            )]
            let ordinal = index as u8;
            pairs[index] = Self(ordinal);
            index += 1;
        }
        pairs
    }

    /// Returns the maintained pair that carries `package`, when one exists.
    #[must_use]
    pub fn from_package_version(package: &str) -> Option<Self> {
        Self::maintained()
            .iter()
            .copied()
            .find(|pair| pair.package_version() == package)
    }

    /// Returns the maintained pair that carries both exact versions, when one
    /// exists. An uncoupled or unknown pair is not maintained.
    #[must_use]
    pub fn from_versions(package: &str, native: &str) -> Option<Self> {
        Self::from_package_version(package).filter(|pair| pair.native_version() == native)
    }

    /// Returns the exact SDK wrapper package version.
    #[must_use]
    pub const fn package_version(self) -> &'static str {
        MAINTAINED_PAIRS[self.0 as usize].package
    }

    /// Returns the exact native version embedded by the SDK wrapper.
    #[must_use]
    pub const fn native_version(self) -> &'static str {
        MAINTAINED_PAIRS[self.0 as usize].native
    }
}

const CLAUDE_AGENT_SDK_NODE_BASELINE: &str = "22.23.2";

/// Unpublished stables inside the coupled package window (Research 472).
const SDK_PACKAGE_UNPUBLISHED_GAPS: &[&str] = &[
    "0.3.297", "0.3.298", "0.3.313", "0.3.320", "0.3.338", "0.3.342", "0.3.343", "0.3.344",
];
/// Unpublished stables inside the coupled native window (Research 472).
const SDK_NATIVE_UNPUBLISHED_GAPS: &[&str] = &[
    "2.1.297", "2.1.298", "2.1.313", "2.1.320", "2.1.338", "2.1.342", "2.1.343", "2.1.344",
];

/// Parses one static unpublished-gap version for claim construction. The
/// indirection keeps `InterfaceVersion::new` calls literal at their other
/// use sites.
fn sdk_gap_version(value: &str) -> Option<InterfaceVersion> {
    InterfaceVersion::new(value).ok()
}

/// Parses one exact SDK wrapper package semantic-version binding.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn claude_agent_sdk_package_binding(value: &str) -> Option<InterfaceVersionBinding> {
    swallowtail_runtime::parse_semantic_version_binding(
        &InterfaceVersionAxis::new(CLAUDE_AGENT_SDK_PACKAGE_AXIS)
            .expect("static SDK sidecar axis is valid"),
        value,
    )
}

/// Parses one exact native binary semantic-version binding.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn claude_agent_sdk_native_binding(value: &str) -> Option<InterfaceVersionBinding> {
    swallowtail_runtime::parse_semantic_version_binding(
        &InterfaceVersionAxis::new(CLAUDE_AGENT_SDK_NATIVE_AXIS)
            .expect("static SDK sidecar axis is valid"),
        value,
    )
}

/// Parses one exact Node runtime semantic-version binding.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn claude_agent_sdk_node_binding(value: &str) -> Option<InterfaceVersionBinding> {
    swallowtail_runtime::parse_semantic_version_binding(
        &InterfaceVersionAxis::new(CLAUDE_AGENT_SDK_NODE_AXIS)
            .expect("static SDK sidecar axis is valid"),
        value,
    )
}

/// Binds the exact opaque sidecar wire identity.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn claude_agent_sdk_wire_binding(value: &str) -> Option<InterfaceVersionBinding> {
    if value != CLAUDE_AGENT_SDK_WIRE {
        return None;
    }
    Some(InterfaceVersionBinding::new(
        InterfaceVersionAxis::new(CLAUDE_AGENT_SDK_WIRE_AXIS)
            .expect("static SDK sidecar axis is valid"),
        InterfaceVersion::new(CLAUDE_AGENT_SDK_WIRE).ok()?,
    ))
}

/// Binds the exact opaque sidecar source tag.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn claude_agent_sdk_sidecar_binding(value: &str) -> Option<InterfaceVersionBinding> {
    if value != CLAUDE_AGENT_SDK_SIDECAR_SOURCE_TAG {
        return None;
    }
    Some(InterfaceVersionBinding::new(
        InterfaceVersionAxis::new(CLAUDE_AGENT_SDK_SIDECAR_AXIS)
            .expect("static SDK sidecar axis is valid"),
        InterfaceVersion::new(CLAUDE_AGENT_SDK_SIDECAR_SOURCE_TAG).ok()?,
    ))
}

/// Returns the qualified-only maintained SDK wrapper package segment. The
/// unpublished interior points are explicit claim exclusions, so they assess
/// incompatible even though the segment spans them arithmetically.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn claude_agent_sdk_package_claim() -> InterfaceCompatibilityClaim {
    window_claim(
        "claude-agent.sdk.package-window-1",
        InterfaceVersionAxis::new(CLAUDE_AGENT_SDK_PACKAGE_AXIS)
            .expect("static SDK sidecar axis is valid"),
        InterfaceVersion::new(CLAUDE_AGENT_SDK_BASELINE_VERSION)
            .expect("static SDK baseline is valid"),
        InterfaceVersion::new(CLAUDE_AGENT_SDK_VERSION)
            .expect("static SDK sidecar version is valid"),
        InterfaceVersion::new("0.3.318").expect("static v1 ceiling is valid"),
        InterfaceVersion::new("0.3.319").expect("static v2 baseline is valid"),
        SDK_PACKAGE_UNPUBLISHED_GAPS
            .iter()
            .map(|gap| sdk_gap_version(gap).expect("static SDK gap is valid")),
    )
}

/// Returns the qualified-only maintained native binary segment. The
/// unpublished interior points are explicit claim exclusions, so they assess
/// incompatible even though the segment spans them arithmetically.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn claude_agent_sdk_native_claim() -> InterfaceCompatibilityClaim {
    window_claim(
        "claude-agent.sdk.native-window-1",
        InterfaceVersionAxis::new(CLAUDE_AGENT_SDK_NATIVE_AXIS)
            .expect("static SDK sidecar axis is valid"),
        InterfaceVersion::new(CLAUDE_AGENT_SDK_NATIVE_BASELINE_VERSION)
            .expect("static SDK baseline is valid"),
        InterfaceVersion::new(CLAUDE_AGENT_SDK_NATIVE_VERSION)
            .expect("static SDK sidecar version is valid"),
        InterfaceVersion::new("2.1.318").expect("static v1 ceiling is valid"),
        InterfaceVersion::new("2.1.319").expect("static v2 baseline is valid"),
        SDK_NATIVE_UNPUBLISHED_GAPS
            .iter()
            .map(|gap| sdk_gap_version(gap).expect("static SDK gap is valid")),
    )
}

/// Returns the qualified-only Node runtime claim through current Node 22.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn claude_agent_sdk_node_claim() -> InterfaceCompatibilityClaim {
    InterfaceCompatibilityClaim::new(
        InterfaceCompatibilityClaimId::new("claude-agent.sdk.node-window-1")
            .expect("static SDK sidecar claim id is valid"),
        InterfaceVersionAxis::new(CLAUDE_AGENT_SDK_NODE_AXIS)
            .expect("static SDK sidecar axis is valid"),
        InterfaceVersionScheme::Semantic,
        InterfaceNewerVersionPosture::QualifiedOnly,
        [swallowtail_core::InterfaceVersionSegment::new(
            InterfaceVersion::new(CLAUDE_AGENT_SDK_NODE_BASELINE)
                .expect("static SDK baseline version is valid"),
            InterfaceVersion::new(CLAUDE_AGENT_SDK_NODE_RUNTIME)
                .expect("static SDK sidecar version is valid"),
            InterfaceBehaviorRevision::new(CLAUDE_AGENT_SDK_BEHAVIOR)
                .expect("static SDK sidecar behavior revision is valid"),
            InterfaceSupportStatus::Maintained,
        )],
        [],
    )
    .expect("static SDK sidecar compatibility claim is valid")
}

/// Returns the qualified-only one-point sidecar wire claim.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn claude_agent_sdk_wire_claim() -> InterfaceCompatibilityClaim {
    claim(
        "claude-agent.sdk.wire-v1",
        InterfaceVersionAxis::new(CLAUDE_AGENT_SDK_WIRE_AXIS)
            .expect("static SDK sidecar axis is valid"),
        InterfaceVersionScheme::Opaque,
        InterfaceVersion::new(CLAUDE_AGENT_SDK_WIRE).expect("static SDK sidecar version is valid"),
    )
}

// Independent identity for the opt-in sidecar extension. The base wire and
// source-tag axis still describe the restricted path.
const INCREMENTAL_TEXT_AXIS: &str = "claude-agent.sdk.sidecar-extension";
pub(crate) const INCREMENTAL_TEXT_V1: &str = "claude-agent.sdk.incremental-text-v1";
const TRUSTED_PROJECT_AXIS: &str = "claude-agent.sdk.trusted-project-extension";
pub(crate) const TRUSTED_PROJECT_V1: &str = "claude-agent.sdk.trusted-project-v1";

pub(crate) fn incremental_text_pair(sdk: &str, native: &str) -> bool {
    sdk == "0.3.337" && native == "2.1.337"
}

pub(crate) fn trusted_project_pair(sdk: &str, native: &str) -> bool {
    sdk == "0.3.337" && native == "2.1.337"
}

#[expect(clippy::expect_used, reason = "static extension identity")]
pub(crate) fn incremental_text_binding() -> InterfaceVersionBinding {
    InterfaceVersionBinding::new(
        InterfaceVersionAxis::new(INCREMENTAL_TEXT_AXIS).expect("static extension axis"),
        InterfaceVersion::new(INCREMENTAL_TEXT_V1).expect("static extension version"),
    )
}

#[expect(clippy::expect_used, reason = "static extension identity")]
pub(crate) fn incremental_text_claim() -> InterfaceCompatibilityClaim {
    let binding = incremental_text_binding();
    claim(
        "claude-agent.sdk.sidecar-extension-v1",
        binding.axis().clone(),
        InterfaceVersionScheme::Opaque,
        InterfaceVersion::new(INCREMENTAL_TEXT_V1).expect("static extension version"),
    )
}

#[expect(clippy::expect_used, reason = "static extension identity")]
pub(crate) fn trusted_project_binding() -> InterfaceVersionBinding {
    InterfaceVersionBinding::new(
        InterfaceVersionAxis::new(TRUSTED_PROJECT_AXIS).expect("static extension axis"),
        InterfaceVersion::new(TRUSTED_PROJECT_V1).expect("static extension version"),
    )
}

#[expect(clippy::expect_used, reason = "static extension identity")]
pub(crate) fn trusted_project_claim() -> InterfaceCompatibilityClaim {
    let binding = trusted_project_binding();
    claim(
        "claude-agent.sdk.trusted-project-v1",
        binding.axis().clone(),
        InterfaceVersionScheme::Opaque,
        InterfaceVersion::new(TRUSTED_PROJECT_V1).expect("static extension version"),
    )
}

/// Returns the qualified-only one-point sidecar source-tag claim.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn claude_agent_sdk_sidecar_claim() -> InterfaceCompatibilityClaim {
    claim(
        "claude-agent.sdk.sidecar-v1",
        InterfaceVersionAxis::new(CLAUDE_AGENT_SDK_SIDECAR_AXIS)
            .expect("static SDK sidecar axis is valid"),
        InterfaceVersionScheme::Opaque,
        InterfaceVersion::new(CLAUDE_AGENT_SDK_SIDECAR_SOURCE_TAG)
            .expect("static SDK sidecar version is valid"),
    )
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
pub(crate) fn validate_claude_agent_sdk_plan_versions(
    plan: &PreflightPlan,
    incremental_text: bool,
    trusted_project: bool,
) -> Result<(), RuntimeFailure> {
    for claim in [
        claude_agent_sdk_package_claim(),
        claude_agent_sdk_native_claim(),
        claude_agent_sdk_node_claim(),
        claude_agent_sdk_wire_claim(),
        claude_agent_sdk_sidecar_claim(),
    ] {
        validate_axis(plan, &claim)?;
    }
    let package = plan
        .interface_versions()
        .find(|binding| binding.axis().as_str() == CLAUDE_AGENT_SDK_PACKAGE_AXIS)
        .expect("validated package axis is present");
    let native = plan
        .interface_versions()
        .find(|binding| binding.axis().as_str() == CLAUDE_AGENT_SDK_NATIVE_AXIS)
        .expect("validated native axis is present");
    if !package_native_pair_matches(package.version().as_str(), native.version().as_str()) {
        return Err(failure(
            "swallowtail.claude-agent.sdk.version_incompatible",
            "Claude Agent SDK wrapper and embedded native versions must be a qualified manifest pair",
        ));
    }
    let extension = plan
        .interface_versions()
        .find(|binding| binding.axis().as_str() == INCREMENTAL_TEXT_AXIS);
    let matches = match (incremental_text, extension) {
        (false, None) => true,
        (true, Some(binding)) => {
            binding == &incremental_text_binding()
                && incremental_text_pair(package.version().as_str(), native.version().as_str())
        }
        _ => false,
    };
    if !matches {
        return Err(failure(
            "swallowtail.claude-agent.sdk.version_incompatible",
            "Claude Agent SDK incremental text requires the bound sidecar extension and exact package/native pair",
        ));
    }
    let trusted_extension = plan
        .interface_versions()
        .find(|binding| binding.axis().as_str() == TRUSTED_PROJECT_AXIS);
    let trusted_matches = match (trusted_project, trusted_extension) {
        (false, None) => true,
        (true, Some(binding)) => {
            binding == &trusted_project_binding()
                && trusted_project_pair(package.version().as_str(), native.version().as_str())
        }
        _ => false,
    };
    if !trusted_matches {
        return Err(failure(
            "swallowtail.claude-agent.sdk.version_incompatible",
            "Claude Agent SDK trusted-project selection requires the bound sidecar extension and exact package/native pair",
        ));
    }
    Ok(())
}

fn package_native_pair_matches(package: &str, native: &str) -> bool {
    package.strip_prefix("0.3.").is_some_and(|package_patch| {
        native
            .strip_prefix("2.1.")
            .is_some_and(|native_patch| native_patch == package_patch)
    })
}

pub(crate) fn preparation_pair_is_qualified(pair: ClaudeAgentSdkPackageNativePair) -> bool {
    if !ClaudeAgentSdkPackageNativePair::maintained().contains(&pair) {
        return false;
    }
    let Some(package) = InterfaceVersion::new(pair.package_version()).ok() else {
        return false;
    };
    let Some(native) = InterfaceVersion::new(pair.native_version()).ok() else {
        return false;
    };
    claude_agent_sdk_package_claim()
        .assess(&package)
        .is_permitted()
        && claude_agent_sdk_native_claim()
            .assess(&native)
            .is_permitted()
        && package_native_pair_matches(pair.package_version(), pair.native_version())
}

fn validate_axis(
    plan: &PreflightPlan,
    claim: &InterfaceCompatibilityClaim,
) -> Result<(), RuntimeFailure> {
    let mut bindings = plan
        .interface_versions()
        .filter(|binding| binding.axis() == claim.axis());
    let binding = bindings.next().ok_or_else(|| {
        failure(
            "swallowtail.claude-agent.sdk.version_missing",
            "Claude Agent SDK sidecar plan is missing an exact bound interface version",
        )
    })?;
    if bindings.next().is_some() {
        return Err(failure(
            "swallowtail.claude-agent.sdk.version_ambiguous",
            "Claude Agent SDK sidecar plan contains more than one version on one axis",
        ));
    }
    let assessment = claim.assess(binding.version());
    if assessment != plan.assess_interface_version(binding)
        || !assessment.is_permitted()
        || assessment.behavior_revision().is_none_or(|revision| {
            ![
                CLAUDE_AGENT_SDK_BEHAVIOR,
                super::CLAUDE_AGENT_SDK_MANAGED_DENIAL_BEHAVIOR,
            ]
            .contains(&revision.as_str())
        })
    {
        return Err(failure(
            "swallowtail.claude-agent.sdk.version_incompatible",
            "Claude Agent SDK sidecar bound version is incompatible with this driver",
        ));
    }
    Ok(())
}

fn claim(
    id: &str,
    axis: InterfaceVersionAxis,
    scheme: InterfaceVersionScheme,
    version: InterfaceVersion,
) -> InterfaceCompatibilityClaim {
    window_claim_versions(id, axis, scheme, version.clone(), version)
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn window_claim(
    id: &str,
    axis: InterfaceVersionAxis,
    baseline: InterfaceVersion,
    current: InterfaceVersion,
    v1_ceiling: InterfaceVersion,
    v2_baseline: InterfaceVersion,
    exclusions: impl IntoIterator<Item = InterfaceVersion>,
) -> InterfaceCompatibilityClaim {
    InterfaceCompatibilityClaim::new(
        InterfaceCompatibilityClaimId::new(id).expect("static SDK claim id is valid"),
        axis,
        InterfaceVersionScheme::Semantic,
        InterfaceNewerVersionPosture::QualifiedOnly,
        [
            swallowtail_core::InterfaceVersionSegment::new(
                baseline,
                v1_ceiling,
                InterfaceBehaviorRevision::new(CLAUDE_AGENT_SDK_BEHAVIOR)
                    .expect("static v1 revision"),
                InterfaceSupportStatus::Maintained,
            ),
            swallowtail_core::InterfaceVersionSegment::new(
                v2_baseline,
                current,
                InterfaceBehaviorRevision::new(super::CLAUDE_AGENT_SDK_MANAGED_DENIAL_BEHAVIOR)
                    .expect("static v2 revision"),
                InterfaceSupportStatus::Maintained,
            ),
        ],
        exclusions,
    )
    .expect("static coupled SDK claim is valid")
}

fn window_claim_versions(
    id: &str,
    axis: InterfaceVersionAxis,
    scheme: InterfaceVersionScheme,
    baseline: InterfaceVersion,
    current: InterfaceVersion,
) -> InterfaceCompatibilityClaim {
    window_claim_versions_with_exclusions(id, axis, scheme, baseline, current, [])
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn window_claim_versions_with_exclusions(
    id: &str,
    axis: InterfaceVersionAxis,
    scheme: InterfaceVersionScheme,
    baseline: InterfaceVersion,
    current: InterfaceVersion,
    exclusions: impl IntoIterator<Item = InterfaceVersion>,
) -> InterfaceCompatibilityClaim {
    InterfaceCompatibilityClaim::new(
        InterfaceCompatibilityClaimId::new(id).expect("static SDK sidecar claim id is valid"),
        axis,
        scheme,
        InterfaceNewerVersionPosture::QualifiedOnly,
        [swallowtail_core::InterfaceVersionSegment::new(
            baseline,
            current,
            InterfaceBehaviorRevision::new(CLAUDE_AGENT_SDK_BEHAVIOR)
                .expect("static SDK sidecar behavior revision is valid"),
            InterfaceSupportStatus::Maintained,
        )],
        exclusions,
    )
    .expect("static SDK sidecar compatibility claim is valid")
}

#[cfg(test)]
mod selection_tests;
