use swallowtail_core::ExtensionNamespace;

pub(crate) fn permission_namespace() -> ExtensionNamespace {
    ExtensionNamespace::new("opencode/permission").expect("static permission namespace")
}

pub(crate) fn question_namespace() -> ExtensionNamespace {
    ExtensionNamespace::new("opencode/question").expect("static question namespace")
}
