retained_execution_classifications = {
    (
        "provider_managed_recovery",
        "cursor-agent.catalogue + cursor-agent.acp + cursor-agent.headless",
    ): "upstream_unsupported",
    ("retained_background_execution", "alibaba.conversations"): "upstream_unsupported",
    ("stream_reattachment", "alibaba.conversations"): "operation_shape_not_applicable",
    ("provider_managed_recovery", "alibaba.conversations"): "upstream_unsupported",
    (
        "retained_background_execution",
        "claude-agent.sdk",
    ): "operation_shape_not_applicable",
    ("stream_reattachment", "claude-agent.sdk"): "operation_shape_not_applicable",
    ("provider_managed_recovery", "claude-agent.sdk"): "selected_surface_absence",
    (
        "retained_background_execution",
        "claude-agent.acp",
    ): "operation_shape_not_applicable",
    ("stream_reattachment", "claude-agent.acp"): "operation_shape_not_applicable",
    ("provider_managed_recovery", "claude-agent.acp"): "upstream_unsupported",
    (
        "retained_background_execution",
        "claude-code.headless; claude-code.response-only",
    ): "operation_shape_not_applicable",
    (
        "stream_reattachment",
        "claude-code.headless; claude-code.response-only",
    ): "operation_shape_not_applicable",
    (
        "provider_managed_recovery",
        "claude-code.headless; claude-code.response-only",
    ): "upstream_unsupported",
    ("retained_background_execution", "pi.rpc"): "operation_shape_not_applicable",
    ("stream_reattachment", "pi.rpc"): "operation_shape_not_applicable",
    ("provider_managed_recovery", "pi.rpc"): "upstream_unsupported",
    (
        "retained_background_execution",
        "pi.sdk-sidecar",
    ): "operation_shape_not_applicable",
    ("stream_reattachment", "pi.sdk-sidecar"): "operation_shape_not_applicable",
    ("provider_managed_recovery", "pi.sdk-sidecar"): "upstream_unsupported",
    (
        "retained_background_execution",
        "gemini-cli.acp + gemini-cli.headless",
    ): "operation_shape_not_applicable",
    (
        "stream_reattachment",
        "gemini-cli.acp + gemini-cli.headless",
    ): "operation_shape_not_applicable",
    (
        "provider_managed_recovery",
        "gemini-cli.acp + gemini-cli.headless",
    ): "upstream_unsupported",
    ("retained_background_execution", "gemini.live"): "operation_shape_not_applicable",
    ("stream_reattachment", "gemini.live"): "upstream_unsupported",
    ("provider_managed_recovery", "gemini.live"): "upstream_unsupported",
    (
        "retained_background_execution",
        "llama-cpp.attached",
    ): "operation_shape_not_applicable",
    ("stream_reattachment", "llama-cpp.attached"): "operation_shape_not_applicable",
    (
        "provider_managed_recovery",
        "llama-cpp.attached",
    ): "operation_shape_not_applicable",
    (
        "retained_background_execution",
        "kimi-code.acp + kimi-code.headless",
    ): "operation_shape_not_applicable",
    (
        "stream_reattachment",
        "kimi-code.acp + kimi-code.headless",
    ): "operation_shape_not_applicable",
    (
        "provider_managed_recovery",
        "kimi-code.acp + kimi-code.headless",
    ): "shared_contract_and_corpus_required",
    (
        "retained_background_execution",
        "kimi-code.local-server",
    ): "operation_shape_not_applicable",
    (
        "stream_reattachment",
        "kimi-code.local-server",
    ): "shared_contract_and_corpus_required",
    (
        "provider_managed_recovery",
        "kimi-code.local-server",
    ): "shared_contract_and_corpus_required",
    ("retained_background_execution", "kimi-platform.chat"): "upstream_unsupported",
    ("stream_reattachment", "kimi-platform.chat"): "operation_shape_not_applicable",
    ("provider_managed_recovery", "kimi-platform.chat"): "upstream_unsupported",
    (
        "retained_background_execution",
        "ollama.attached",
    ): "operation_shape_not_applicable",
    ("stream_reattachment", "ollama.attached"): "operation_shape_not_applicable",
    ("provider_managed_recovery", "ollama.attached"): "operation_shape_not_applicable",
    (
        "retained_background_execution",
        "codex.app-server; codex.exec",
    ): "operation_shape_not_applicable",
    (
        "stream_reattachment",
        "codex.app-server; codex.exec",
    ): "operation_shape_not_applicable",
    (
        "provider_managed_recovery",
        "codex.app-server; codex.exec",
    ): "upstream_unsupported",
    (
        "retained_background_execution",
        "opencode.http",
    ): "operation_shape_not_applicable",
    ("stream_reattachment", "opencode.http"): "upstream_unsupported",
    ("provider_managed_recovery", "opencode.http"): "upstream_unsupported",
    (
        "retained_background_execution",
        "grok-build.catalogue + grok-build.acp",
    ): "operation_shape_not_applicable",
    (
        "stream_reattachment",
        "grok-build.catalogue + grok-build.acp",
    ): "operation_shape_not_applicable",
    (
        "provider_managed_recovery",
        "grok-build.catalogue + grok-build.acp",
    ): "upstream_unsupported",
    ("retained_background_execution", "cline.acp"): "operation_shape_not_applicable",
    ("stream_reattachment", "cline.acp"): "operation_shape_not_applicable",
    ("provider_managed_recovery", "cline.acp"): "upstream_unsupported",
    (
        "retained_background_execution",
        "cline.headless",
    ): "operation_shape_not_applicable",
    ("stream_reattachment", "cline.headless"): "operation_shape_not_applicable",
    ("provider_managed_recovery", "cline.headless"): "selected_surface_absence",
    (
        "retained_background_execution",
        "copilot-cli.acp",
    ): "operation_shape_not_applicable",
    ("retained_background_execution", "opencode.acp"): "operation_shape_not_applicable",
    ("stream_reattachment", "copilot-cli.acp"): "operation_shape_not_applicable",
    ("stream_reattachment", "opencode.acp"): "operation_shape_not_applicable",
    ("provider_managed_recovery", "copilot-cli.acp"): "upstream_unsupported",
    ("provider_managed_recovery", "opencode.acp"): "upstream_unsupported",
    ("retained_background_execution", "goose.acp"): "operation_shape_not_applicable",
    ("retained_background_execution", "kiro.acp"): "operation_shape_not_applicable",
    (
        "retained_background_execution",
        "deepagents.acp",
    ): "operation_shape_not_applicable",
    ("stream_reattachment", "goose.acp"): "operation_shape_not_applicable",
    ("stream_reattachment", "kiro.acp"): "operation_shape_not_applicable",
    ("stream_reattachment", "deepagents.acp"): "operation_shape_not_applicable",
    ("provider_managed_recovery", "goose.acp"): "upstream_unsupported",
    ("provider_managed_recovery", "kiro.acp"): "upstream_unsupported",
    ("provider_managed_recovery", "deepagents.acp"): "upstream_unsupported",
}

working_resource_write_classifications = {
    ("bounded_workspace_text_write", "cline.acp"): "selected_surface_absence",
    ("bounded_workspace_text_write", "cline.headless"): "selected_surface_absence",
    ("bounded_workspace_text_write", "copilot-cli.acp"): "selected_surface_absence",
    ("bounded_workspace_text_write", "opencode.acp"): "selected_surface_absence",
    ("bounded_workspace_text_write", "goose.acp"): "selected_surface_absence",
    ("bounded_workspace_text_write", "kiro.acp"): "selected_surface_absence",
    ("bounded_workspace_text_write", "deepagents.acp"): "selected_surface_absence",
    ("working_resource", "alibaba.conversations"): "operation_shape_not_applicable",
    (
        "bounded_workspace_text_write",
        "alibaba.conversations",
    ): "operation_shape_not_applicable",
    ("bounded_workspace_text_write", "claude-agent.sdk"): "selected_surface_absence",
    ("bounded_workspace_text_write", "claude-agent.acp"): "upstream_unsupported",
    (
        "bounded_workspace_text_write",
        "claude-code.headless; claude-code.response-only",
    ): "upstream_unsupported",
    ("bounded_workspace_text_write", "pi.rpc"): "upstream_unsupported",
    ("bounded_workspace_text_write", "pi.sdk-sidecar"): "upstream_unsupported",
    (
        "bounded_workspace_text_write",
        "gemini-cli.acp + gemini-cli.headless",
    ): "contract_or_corpus_required",
    ("working_resource", "gemini.live"): "operation_shape_not_applicable",
    ("bounded_workspace_text_write", "gemini.live"): "operation_shape_not_applicable",
    ("working_resource", "llama-cpp.attached"): "operation_shape_not_applicable",
    (
        "bounded_workspace_text_write",
        "llama-cpp.attached",
    ): "operation_shape_not_applicable",
    ("bounded_workspace_text_write", "kimi-code.local-server"): "upstream_unsupported",
    ("working_resource", "kimi-platform.chat"): "operation_shape_not_applicable",
    (
        "bounded_workspace_text_write",
        "kimi-platform.chat",
    ): "operation_shape_not_applicable",
    ("working_resource", "ollama.attached"): "operation_shape_not_applicable",
    (
        "bounded_workspace_text_write",
        "ollama.attached",
    ): "operation_shape_not_applicable",
    ("bounded_workspace_text_write", "opencode.http"): "upstream_unsupported",
    (
        "bounded_workspace_text_write",
        "grok-build.catalogue + grok-build.acp",
    ): "upstream_unsupported",
}

owned_runtime_not_applicable = {
    "cline.acp",
    "cline.headless",
    "copilot-cli.acp",
    "opencode.acp",
    "goose.acp",
    "kiro.acp",
    "deepagents.acp",
    "cursor-agent.catalogue + cursor-agent.acp + cursor-agent.headless",
    "alibaba.conversations",
    "claude-agent.acp",
    "claude-code.headless; claude-code.response-only",
    "pi.rpc",
    "pi.sdk-sidecar",
    "gemini-cli.acp + gemini-cli.headless",
    "gemini.live",
    "grok-build.catalogue + grok-build.acp",
    "llama-cpp.attached",
    "kimi-code.acp + kimi-code.headless",
    "kimi-platform.chat",
    "ollama.attached",
    "codex.app-server; codex.exec",
    "opencode.http",
}
rollover_not_applicable = {
    "cline.acp",
    "cline.headless",
    "copilot-cli.acp",
    "opencode.acp",
    "goose.acp",
    "kiro.acp",
    "deepagents.acp",
    "cursor-agent.catalogue + cursor-agent.acp + cursor-agent.headless",
    "alibaba.conversations",
    "claude-agent.acp",
    "claude-code.headless; claude-code.response-only",
    "pi.rpc",
    "pi.sdk-sidecar",
    "gemini-cli.acp + gemini-cli.headless",
    "grok-build.catalogue + grok-build.acp",
    "llama-cpp.attached",
    "kimi-code.acp + kimi-code.headless",
    "kimi-code.local-server",
    "kimi-platform.chat",
    "ollama.attached",
    "codex.app-server; codex.exec",
    "opencode.http",
}
runtime_rollover_classifications = {
    **{
        ("owned_runtime_lifecycle", route): "operation_shape_not_applicable"
        for route in owned_runtime_not_applicable
    },
    **{
        ("planned_connection_rollover", route): "operation_shape_not_applicable"
        for route in rollover_not_applicable
    },
}

residual_interface_not_runtime_ordered = {
    ("unverified_newer_allowed", route)
    for route in {
        "alibaba.conversations",
        "gemini.live",
        "kimi-platform.chat",
    }
}
residual_exact_release_only = {
    ("unverified_newer_allowed", "cline.headless"),
    ("unverified_newer_allowed", "copilot-cli.acp"),
    ("unverified_newer_allowed", "kiro.acp"),
    ("unverified_newer_allowed", "deepagents.acp"),
    ("unverified_newer_allowed", "pi.sdk-sidecar"),
    ("unverified_newer_allowed", "claude-agent.sdk"),
}
residual_contract_or_corpus = {
    ("interactive_session", "claude-code.headless; claude-code.response-only"),
    ("unverified_newer_allowed", "llama-cpp.attached"),
    ("interactive_session", "llama-cpp.attached"),
    ("unverified_newer_allowed", "llama-cpp.owned"),
    ("interactive_session", "kimi-platform.chat"),
    ("interactive_session", "ollama.attached"),
}
residual_operation_not_applicable = {
    ("interactive_session", route)
    for route in {
        "gemini.live",
    }
} | {
    ("realtime_media_session", route)
    for route in {
        "claude-agent.acp",
        "claude-code.headless; claude-code.response-only",
        "pi.rpc",
        "pi.sdk-sidecar",
        "gemini-cli.acp + gemini-cli.headless",
        "llama-cpp.attached",
        "kimi-code.acp + kimi-code.headless",
        "kimi-code.local-server",
        "kimi-platform.chat",
        "ollama.attached",
        "codex.app-server; codex.exec",
        "opencode.http",
        "grok-build.catalogue + grok-build.acp",
        "cline.acp",
        "copilot-cli.acp",
        "opencode.acp",
        "goose.acp",
        "kiro.acp",
        "deepagents.acp",
        "cline.headless",
    }
}
residual_separate_route = {
    ("realtime_media_session", "alibaba.conversations"),
}
residual_no_provider_billing = {
    ("billed_cost_evidence", route)
    for route in {
        "claude-agent.sdk",
        "claude-code.headless; claude-code.response-only",
        "llama-cpp.attached",
        "kimi-code.acp + kimi-code.headless",
        "kimi-code.local-server",
        "ollama.attached",
        "cline.acp",
        "cline.headless",
        "copilot-cli.acp",
        "opencode.acp",
        "goose.acp",
        "kiro.acp",
        "deepagents.acp",
    }
}
residual_selected_surface_absence = {
    ("billed_cost_evidence", route)
    for route in {
        "alibaba.conversations",
        "gemini-cli.acp + gemini-cli.headless",
        "gemini.live",
        "kimi-platform.chat",
        "codex.app-server; codex.exec",
        "cursor-agent.catalogue + cursor-agent.acp + cursor-agent.headless",
        "pi.sdk-sidecar",
    }
} | {
    ("interactive_session", "cline.headless"),
}
residual_non_authoritative_cost = {
    ("billed_cost_evidence", route)
    for route in {
        "claude-agent.acp",
        "pi.rpc",
        "opencode.http",
        "grok-build.catalogue + grok-build.acp",
    }
}
residual_feature_classifications = {
    **{
        cell: "interface_axis_not_runtime_ordered"
        for cell in residual_interface_not_runtime_ordered
    },
    **{cell: "exact_release_only" for cell in residual_exact_release_only},
    **{cell: "contract_or_corpus_required" for cell in residual_contract_or_corpus},
    **{
        cell: "operation_shape_not_applicable"
        for cell in residual_operation_not_applicable
    },
    **{
        cell: "separate_route_and_contract_required" for cell in residual_separate_route
    },
    **{cell: "no_provider_billing_boundary" for cell in residual_no_provider_billing},
    **{cell: "selected_surface_absence" for cell in residual_selected_surface_absence},
    **{
        cell: "non_authoritative_cost_evidence"
        for cell in residual_non_authoritative_cost
    },
}
