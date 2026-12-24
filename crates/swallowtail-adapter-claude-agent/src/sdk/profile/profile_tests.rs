use super::{ClaudeAgentSdkPermissionMode, ClaudeAgentSdkSessionProfile, ClaudeAgentSdkTool};
use swallowtail_core::ResourceAccess;

fn names(profile: &ClaudeAgentSdkSessionProfile) -> Vec<&'static str> {
    profile.tools().map(ClaudeAgentSdkTool::as_str).collect()
}

#[test]
fn the_default_profile_is_the_unchanged_read_only_set() {
    let profile = ClaudeAgentSdkSessionProfile::default();
    assert_eq!(profile, ClaudeAgentSdkSessionProfile::read_only());
    assert_eq!(names(&profile), ["Read", "Glob", "Grep"]);
    assert_eq!(
        profile.permission_mode(),
        ClaudeAgentSdkPermissionMode::Default
    );
    assert!(!profile.admits_writes());
    assert_eq!(profile.resource_access(), ResourceAccess::Read);
}

#[test]
fn a_write_tool_requires_a_read_write_lease() {
    let profile = ClaudeAgentSdkSessionProfile::read_write(ClaudeAgentSdkPermissionMode::Default);
    assert_eq!(
        names(&profile),
        ["Read", "Glob", "Grep", "Edit", "Write", "MultiEdit"]
    );
    assert!(profile.admits_writes());
    assert_eq!(profile.resource_access(), ResourceAccess::ReadWrite);
    let single = ClaudeAgentSdkSessionProfile::new(
        [ClaudeAgentSdkTool::Read, ClaudeAgentSdkTool::Edit],
        ClaudeAgentSdkPermissionMode::Default,
    )
    .expect("an explicit read plus edit set is admissible");
    assert_eq!(single.resource_access(), ResourceAccess::ReadWrite);
}

#[test]
fn an_auto_approving_permission_mode_cannot_be_constructed() {
    for rejected in ["bypassPermissions", "auto", "dontAsk"] {
        let failure = ClaudeAgentSdkPermissionMode::parse(rejected)
            .expect_err("an auto-approving mode is rejected");
        assert_eq!(
            failure.diagnostic().safe().code(),
            "swallowtail.claude-agent.sdk.profile.permission_mode_rejected"
        );
    }
    let unknown =
        ClaudeAgentSdkPermissionMode::parse("plan-mode").expect_err("an unknown mode is rejected");
    assert_eq!(
        unknown.diagnostic().safe().code(),
        "swallowtail.claude-agent.sdk.profile.permission_mode_unknown"
    );
}

#[test]
fn an_unknown_or_repeated_tool_name_is_rejected_while_parsing() {
    let unknown = ClaudeAgentSdkSessionProfile::from_names(["Read", "BashOutput"], "default")
        .expect_err("BashOutput is outside the admitted set");
    assert_eq!(
        unknown.diagnostic().safe().code(),
        "swallowtail.claude-agent.sdk.profile.tool_unknown"
    );
    let repeated = ClaudeAgentSdkSessionProfile::from_names(["Read", "Read"], "default")
        .expect_err("a repeated tool is rejected");
    assert_eq!(
        repeated.diagnostic().safe().code(),
        "swallowtail.claude-agent.sdk.profile.tool_repeated"
    );
    let empty = ClaudeAgentSdkSessionProfile::from_names([], "default")
        .expect_err("an empty set is rejected");
    assert_eq!(
        empty.diagnostic().safe().code(),
        "swallowtail.claude-agent.sdk.profile.tool_set_empty"
    );
}

#[test]
fn explicit_bash_requires_a_read_write_lease() {
    let profile = ClaudeAgentSdkSessionProfile::new(
        [ClaudeAgentSdkTool::Bash],
        ClaudeAgentSdkPermissionMode::Default,
    )
    .expect("Bash is an admitted explicit tool");

    assert_eq!(names(&profile), ["Bash"]);
    assert!(profile.admits_writes());
    assert_eq!(profile.resource_access(), ResourceAccess::ReadWrite);
    assert!(ClaudeAgentSdkTool::Bash.mutates_working_resource());
}

#[test]
fn a_registered_only_profile_carries_explicit_access_without_native_tools() {
    for access in [ResourceAccess::Read, ResourceAccess::ReadWrite] {
        let profile = ClaudeAgentSdkSessionProfile::registered_only(
            access,
            ClaudeAgentSdkPermissionMode::Default,
        );
        assert!(profile.is_registered_only());
        assert!(!profile.admits_any_native_tool());
        assert!(!profile.admits_writes());
        assert_eq!(profile.resource_access(), access);
        assert_eq!(names(&profile), [] as [&str; 0]);
        for tool in [
            ClaudeAgentSdkTool::Read,
            ClaudeAgentSdkTool::Glob,
            ClaudeAgentSdkTool::Grep,
            ClaudeAgentSdkTool::Edit,
            ClaudeAgentSdkTool::Write,
            ClaudeAgentSdkTool::MultiEdit,
            ClaudeAgentSdkTool::Bash,
        ] {
            assert!(!profile.admits(tool));
        }
    }
}

#[test]
fn empty_native_admission_without_the_registered_only_binding_still_fails() {
    let empty = ClaudeAgentSdkSessionProfile::new([], ClaudeAgentSdkPermissionMode::Default)
        .expect_err("an empty native set is still rejected");
    assert_eq!(
        empty.diagnostic().safe().code(),
        "swallowtail.claude-agent.sdk.profile.tool_set_empty"
    );
    let unbound = crate::sdk::profile::registered_only_shape_error(
        &ClaudeAgentSdkSessionProfile::registered_only(
            ResourceAccess::ReadWrite,
            ClaudeAgentSdkPermissionMode::Default,
        ),
        false,
        false,
    )
    .expect("registered-only without a selection is unbound");
    assert_eq!(
        unbound.0,
        "swallowtail.claude-agent.sdk.profile.registered_only_unbound"
    );
    let mixed = crate::sdk::profile::registered_only_shape_error(
        &ClaudeAgentSdkSessionProfile::registered_only(
            ResourceAccess::Read,
            ClaudeAgentSdkPermissionMode::Default,
        ),
        true,
        true,
    )
    .expect("consumer MCP cannot share registered-only");
    assert_eq!(
        mixed.0,
        "swallowtail.claude-agent.sdk.profile.registered_only_mcp_conflict"
    );
    let mut trusted_registered = ClaudeAgentSdkSessionProfile::registered_only(
        ResourceAccess::Read,
        ClaudeAgentSdkPermissionMode::Default,
    );
    trusted_registered.trusted_project = true;
    let conflict =
        crate::sdk::profile::registered_only_shape_error(&trusted_registered, true, false)
            .expect("trusted project cannot share registered-only");
    assert_eq!(
        conflict.0,
        "swallowtail.claude-agent.sdk.profile.registered_only_trusted_project_conflict"
    );
}

#[test]
fn names_round_trip_through_the_admitted_vocabulary() {
    let profile =
        ClaudeAgentSdkSessionProfile::from_names(["Write", "Read", "MultiEdit"], "acceptEdits")
            .expect("an explicit write set is admissible");
    // Canonical order, not the caller's order: the sidecar echo is exact.
    assert_eq!(names(&profile), ["Read", "Write", "MultiEdit"]);
    assert!(profile.permission_mode().skips_edit_admission());
    assert!(profile.admits(ClaudeAgentSdkTool::Write));
    assert!(!profile.admits(ClaudeAgentSdkTool::Glob));
    assert!(ClaudeAgentSdkTool::Write.mutates_working_resource());
    assert!(!ClaudeAgentSdkTool::Read.mutates_working_resource());
}
