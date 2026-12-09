use swallowtail_core::ExtensionNamespace;

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub(crate) fn permission_namespace() -> ExtensionNamespace {
    ExtensionNamespace::new("opencode/permission").expect("static permission namespace")
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub(crate) fn question_namespace() -> ExtensionNamespace {
    ExtensionNamespace::new("opencode/question").expect("static question namespace")
}
