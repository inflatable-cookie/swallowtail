//! Pi SDK sidecar asset and private wire identity.
//!
//! The `pi.sdk-sidecar` route runs Pi's official TypeScript SDK inside a
//! host-owned Node sidecar. This module keeps the sidecar source asset, the
//! exact SDK package and Node runtime points, and the private wire identity
//! separate from one another and from the RPC route.

mod activity;
mod addable;
mod asset;
mod catalogue;
mod connection;
mod driver;
mod failure;
mod prepared;
/// Bounded public decoder for qualified sidecar wire record shapes.
pub mod protocol;
mod reasoning;
mod replay;
mod selection;
mod turn;
pub(crate) mod wire;

pub use addable::{
    PI_SDK_SIDECAR_ADDABLE_ROUTE_ID, PI_SDK_SIDECAR_CREDENTIAL_FIELD_ID,
    PI_SDK_SIDECAR_ENVIRONMENT_FIELD_ID, PI_SDK_SIDECAR_LAUNCH_RECIPE_FIELD_ID,
    pi_sdk_sidecar_addable_route_descriptor,
};
pub use asset::{
    PI_SDK_SIDECAR_ENTRY_FILE, PI_SDK_SIDECAR_SOURCE, PI_SDK_SIDECAR_SOURCE_TAG,
    PI_SDK_SIDECAR_V2_ENTRY_FILE, PI_SDK_SIDECAR_V2_SOURCE, PI_SDK_SIDECAR_V2_SOURCE_TAG,
};
pub use driver::{
    PiSdkSidecarDriver, pi_sdk_sidecar_descriptor, pi_sdk_sidecar_descriptor_for_wire,
};
pub use prepared::{
    PiSdkSidecarPreparedSession, PiSdkSidecarSessionPreparation, prepare_pi_sdk_sidecar_session,
};
pub use selection::{
    PI_SDK_SIDECAR_NODE_AXIS, PI_SDK_SIDECAR_PACKAGE_AXIS, PI_SDK_SIDECAR_SIDECAR_AXIS,
    PI_SDK_SIDECAR_WIRE_AXIS, PiSdkSidecarWire, pi_sdk_sidecar_node_binding,
    pi_sdk_sidecar_node_claim, pi_sdk_sidecar_package_binding, pi_sdk_sidecar_package_claim,
    pi_sdk_sidecar_sidecar_binding, pi_sdk_sidecar_sidecar_claim, pi_sdk_sidecar_wire_binding,
    pi_sdk_sidecar_wire_claim,
};

/// Private strict LF-JSON wire between the driver and the sidecar.
pub const PI_SDK_SIDECAR_WIRE: &str = "swallowtail-pi-sdk-jsonl-v1";
/// Frozen sidecar construction and projection behavior revision.
pub const PI_SDK_SIDECAR_BEHAVIOR: &str = "pi.sdk-sidecar-v1";
/// Private strict LF-JSON wire selected for the v2 sidecar asset.
pub const PI_SDK_SIDECAR_V2_WIRE: &str = "swallowtail-pi-sdk-jsonl-v2";
/// Frozen v2 sidecar framing and prompt behavior revision.
pub const PI_SDK_SIDECAR_V2_BEHAVIOR: &str = "pi.sdk-sidecar-v2";
const PI_SDK_SIDECAR_V2_SDK_VERSION: &str = "1.1.0";
/// Exact upstream SDK package the sidecar loads.
pub const PI_SDK_SIDECAR_SDK_PACKAGE: &str = "@earendil-works/pi-coding-agent";
/// Exact current default SDK package version.
pub const PI_SDK_SIDECAR_SDK_VERSION: &str = "1.1.0";
/// Highest qualified Node runtime version satisfying the upstream `>=22.19.0`
/// requirement. The maintained segment also retains `22.23.2`.
pub const PI_SDK_SIDECAR_NODE_RUNTIME: &str = "22.23.3";
