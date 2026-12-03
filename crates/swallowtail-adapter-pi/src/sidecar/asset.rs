//! Source-tagged Node sidecar asset owned by this adapter crate.
//!
//! The consuming application provisions the entry point through a
//! host-approved launch recipe. Swallowtail ships the source but never
//! installs, discovers, repairs, or mutates the application's Node runtime or
//! SDK dependency state.

/// Sidecar entry point file name used by the application launch recipe.
pub const PI_SDK_SIDECAR_ENTRY_FILE: &str = "pi-sdk-sidecar.mjs";

/// Complete sidecar source packaged with this adapter crate.
pub const PI_SDK_SIDECAR_SOURCE: &str = include_str!("../../sidecar/pi-sdk-sidecar.mjs");

/// Source tag identifying the released v1 sidecar bytes.
pub const PI_SDK_SIDECAR_SOURCE_TAG: &str = "swallowtail-pi-sdk-sidecar@0.7.1";

/// Sidecar entry point for an explicitly selected v2 wire.
pub const PI_SDK_SIDECAR_V2_ENTRY_FILE: &str = "pi-sdk-sidecar-v2.mjs";

/// Complete v2 sidecar source packaged with this adapter crate.
pub const PI_SDK_SIDECAR_V2_SOURCE: &str = include_str!("../../sidecar/pi-sdk-sidecar-v2.mjs");

/// Source tag identifying the shipped v2 sidecar bytes.
pub const PI_SDK_SIDECAR_V2_SOURCE_TAG: &str = "swallowtail-pi-sdk-sidecar-v2@0.7.1";

pub(super) const PI_SDK_SIDECAR_V2_SHA256: &str =
    "8e28d565cb9dd4d9972f9f501b4e68350bf5c3d07b0c5c03dd19dac65ac1dfdf";
