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

/// Source tag identifying the shipped v1 sidecar bytes.
pub const PI_SDK_SIDECAR_SOURCE_TAG: &str =
    concat!("swallowtail-pi-sdk-sidecar@", env!("CARGO_PKG_VERSION"));

/// Sidecar entry point for an explicitly selected v2 wire.
pub const PI_SDK_SIDECAR_V2_ENTRY_FILE: &str = "pi-sdk-sidecar-v2.mjs";

/// Complete v2 sidecar source packaged with this adapter crate.
pub const PI_SDK_SIDECAR_V2_SOURCE: &str = include_str!("../../sidecar/pi-sdk-sidecar-v2.mjs");

/// Source tag identifying the shipped v2 sidecar bytes.
pub const PI_SDK_SIDECAR_V2_SOURCE_TAG: &str =
    concat!("swallowtail-pi-sdk-sidecar-v2@", env!("CARGO_PKG_VERSION"));

// The qualified v2 bytes report this immutable bootstrap identity. The
// selectable asset tag above identifies the Rust crate that ships those bytes.
pub(super) const PI_SDK_SIDECAR_V2_WIRE_SOURCE: &str = "swallowtail-pi-sdk-sidecar-v2@0.8.0";
pub(super) const PI_SDK_SIDECAR_V2_SHA256: &str =
    "00be5da24711eb0fe37cd7e4861d6ca29928d7b59126a52ef6fec4a0cc5e4dbd";
