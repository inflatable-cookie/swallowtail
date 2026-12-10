no_classification_overrides = {
    **{(feature, "opencode.http"): "recovery_admission_pending" for feature in ["streaming_events", "usage_evidence", "cancellation_or_interruption"]},
    (
        "usage_evidence",
        "kimi-code.acp",
    ): "upstream_unsupported",
    ("usage_evidence", "grok-build.acp"): "contract_or_corpus_required",
    ("usage_evidence", "cline.acp"): "selected_surface_absence",
    ("usage_evidence", "copilot-cli.acp"): "selected_surface_absence",
    ("usage_evidence", "opencode.acp"): "selected_surface_absence",
    ("usage_evidence", "goose.acp"): "selected_surface_absence",
    ("usage_evidence", "kiro.acp"): "selected_surface_absence",
    ("usage_evidence", "deepagents.acp"): "selected_surface_absence",
    ("usage_evidence", "claude-agent.acp"): "selected_surface_absence",
    ("usage_evidence", "oh-my-pi.acp"): "selected_surface_absence",
    ("structured_run", "cline.acp"): "selected_surface_absence",
    ("structured_run", "copilot-cli.acp"): "selected_surface_absence",
    ("structured_run", "opencode.acp"): "selected_surface_absence",
    ("structured_run", "opencode.http"): "upstream_unsupported",
    ("structured_run", "goose.acp"): "selected_surface_absence",
    ("structured_run", "kiro.acp"): "selected_surface_absence",
    ("structured_run", "deepagents.acp"): "selected_surface_absence",
    ("structured_run", "claude-agent.acp"): "selected_surface_absence",
    ("structured_run", "oh-my-pi.acp"): "selected_surface_absence",
    ("structured_run", "claude-agent.sdk"): "selected_surface_absence",
    ("usage_evidence", "claude-agent.sdk"): "selected_surface_absence",
    ("provider_session_catalogue", "claude-agent.sdk"): "selected_surface_absence",
    ("provider_session_import", "claude-agent.sdk"): "selected_surface_absence",
    ("structured_run", "pi.sdk-sidecar"): "selected_surface_absence",
    ("provider_session_catalogue", "pi.sdk-sidecar"): "selected_surface_absence",
    ("provider_session_import", "pi.sdk-sidecar"): "selected_surface_absence",
}
generation_control_classifications = {
    ("reasoning_selection", "openai-compatible.chat"): "selected_surface_absence",
    ("structured_output", "openai-compatible.chat"): "selected_surface_absence",
    ("output_token_limit", "cline.acp"): "selected_surface_absence",
    ("reasoning_selection", "cline.acp"): "selected_surface_absence",
    ("structured_output", "cline.acp"): "selected_surface_absence",
    ("output_token_limit", "copilot-cli.acp"): "selected_surface_absence",
    ("output_token_limit", "opencode.acp"): "selected_surface_absence",
    ("reasoning_selection", "copilot-cli.acp"): "selected_surface_absence",
    ("reasoning_selection", "opencode.acp"): "selected_surface_absence",
    ("structured_output", "copilot-cli.acp"): "selected_surface_absence",
    ("structured_output", "opencode.acp"): "selected_surface_absence",
    ("output_token_limit", "goose.acp"): "selected_surface_absence",
    ("output_token_limit", "kiro.acp"): "selected_surface_absence",
    ("output_token_limit", "deepagents.acp"): "selected_surface_absence",
    ("reasoning_selection", "goose.acp"): "selected_surface_absence",
    ("reasoning_selection", "kiro.acp"): "selected_surface_absence",
    ("reasoning_selection", "deepagents.acp"): "selected_surface_absence",
    ("structured_output", "goose.acp"): "selected_surface_absence",
    ("structured_output", "kiro.acp"): "selected_surface_absence",
    ("structured_output", "deepagents.acp"): "selected_surface_absence",
    ("output_token_limit", "cursor-agent.acp"): "upstream_unsupported",
    ("reasoning_selection", "cursor-agent.acp"): "selected_surface_absence",
    ("structured_output", "cursor-agent.acp"): "upstream_unsupported",
    ("output_token_limit", "claude-agent.sdk"): "selected_surface_absence",
    ("reasoning_selection", "claude-agent.sdk"): "selected_surface_absence",
    ("structured_output", "claude-agent.sdk"): "selected_surface_absence",
    ("output_token_limit", "claude-agent.acp"): "selected_surface_absence",
    ("reasoning_selection", "claude-agent.acp"): "selected_surface_absence",
    ("structured_output", "claude-agent.acp"): "selected_surface_absence",
    ("output_token_limit", "oh-my-pi.acp"): "selected_surface_absence",
    ("reasoning_selection", "oh-my-pi.acp"): "selected_surface_absence",
    ("structured_output", "oh-my-pi.acp"): "selected_surface_absence",
    ("output_token_limit", "pi.sdk-sidecar"): "upstream_unsupported",
    ("structured_output", "pi.sdk-sidecar"): "upstream_unsupported",
    ("output_token_limit", "gemini-cli.acp"): "contract_or_corpus_required",
    ("reasoning_selection", "gemini-cli.acp"): "contract_or_corpus_required",
    ("structured_output", "gemini-cli.acp"): "upstream_unsupported",
    ("output_token_limit", "kimi-code.acp"): "upstream_unsupported",
    ("reasoning_selection", "kimi-code.acp"): "selected_surface_absence",
    ("structured_output", "kimi-code.acp"): "upstream_unsupported",
    ("output_token_limit", "codex.app-server; codex.exec"): "upstream_unsupported",
    ("output_token_limit", "opencode.http"): "upstream_unsupported",
    ("reasoning_selection", "opencode.http"): "selected_surface_absence",
    ("structured_output", "opencode.http"): "upstream_unsupported",
    ("output_token_limit", "grok-build.acp"): "upstream_unsupported",
    ("reasoning_selection", "grok-build.acp"): "contract_or_corpus_required",
    ("structured_output", "grok-build.acp"): "upstream_unsupported",
}

input_callback_classifications = {
    **{(feature, "opencode.http"): "recovery_admission_pending" for feature in ["attachments", "permission_exchange", "question_exchange"]},
    ("attachments", "openai-compatible.chat"): "selected_surface_absence",
    ("consumer_tool_exchange", "openai-compatible.chat"): "selected_surface_absence",
    ("external_search", "openai-compatible.chat"): "selected_surface_absence",
    ("attachments", "claude-agent.sdk"): "selected_surface_absence",
    ("consumer_tool_exchange", "claude-agent.sdk"): "selected_surface_absence",
    ("question_exchange", "claude-agent.sdk"): "selected_surface_absence",
    ("external_search", "claude-agent.sdk"): "selected_surface_absence",
    ("attachments", "cline.acp"): "selected_surface_absence",
    ("consumer_tool_exchange", "cline.acp"): "selected_surface_absence",
    ("permission_exchange", "cline.acp"): "selected_surface_absence",
    ("question_exchange", "cline.acp"): "selected_surface_absence",
    ("external_search", "cline.acp"): "selected_surface_absence",
    ("attachments", "copilot-cli.acp"): "selected_surface_absence",
    ("attachments", "opencode.acp"): "selected_surface_absence",
    ("consumer_tool_exchange", "copilot-cli.acp"): "selected_surface_absence",
    ("consumer_tool_exchange", "opencode.acp"): "selected_surface_absence",
    ("permission_exchange", "copilot-cli.acp"): "selected_surface_absence",
    ("permission_exchange", "opencode.acp"): "selected_surface_absence",
    ("question_exchange", "copilot-cli.acp"): "selected_surface_absence",
    ("question_exchange", "opencode.acp"): "selected_surface_absence",
    ("external_search", "copilot-cli.acp"): "selected_surface_absence",
    ("external_search", "opencode.acp"): "selected_surface_absence",
    ("attachments", "goose.acp"): "selected_surface_absence",
    ("attachments", "kiro.acp"): "selected_surface_absence",
    ("attachments", "deepagents.acp"): "selected_surface_absence",
    ("consumer_tool_exchange", "goose.acp"): "selected_surface_absence",
    ("consumer_tool_exchange", "kiro.acp"): "selected_surface_absence",
    ("consumer_tool_exchange", "deepagents.acp"): "selected_surface_absence",
    ("permission_exchange", "goose.acp"): "selected_surface_absence",
    ("permission_exchange", "kiro.acp"): "selected_surface_absence",
    ("permission_exchange", "deepagents.acp"): "selected_surface_absence",
    ("question_exchange", "goose.acp"): "selected_surface_absence",
    ("question_exchange", "kiro.acp"): "selected_surface_absence",
    ("question_exchange", "deepagents.acp"): "selected_surface_absence",
    ("external_search", "goose.acp"): "selected_surface_absence",
    ("external_search", "kiro.acp"): "selected_surface_absence",
    ("external_search", "deepagents.acp"): "selected_surface_absence",
    ("attachments", "cursor-agent.acp"): "contract_or_corpus_required",
    ("consumer_tool_exchange", "cursor-agent.acp"): "upstream_unsupported",
    ("permission_exchange", "cursor-agent.acp"): "contract_or_corpus_required",
    ("external_search", "cursor-agent.acp"): "contract_or_corpus_required",
    ("question_exchange", "cursor-agent.acp"): "contract_or_corpus_required",
    ("attachments", "claude-agent.acp"): "selected_surface_absence",
    ("consumer_tool_exchange", "claude-agent.acp"): "selected_surface_absence",
    ("permission_exchange", "claude-agent.acp"): "selected_surface_absence",
    ("question_exchange", "claude-agent.acp"): "selected_surface_absence",
    ("external_search", "claude-agent.acp"): "selected_surface_absence",
    ("attachments", "oh-my-pi.acp"): "selected_surface_absence",
    ("consumer_tool_exchange", "oh-my-pi.acp"): "selected_surface_absence",
    ("permission_exchange", "oh-my-pi.acp"): "selected_surface_absence",
    ("question_exchange", "oh-my-pi.acp"): "selected_surface_absence",
    ("external_search", "oh-my-pi.acp"): "selected_surface_absence",
    ("consumer_tool_exchange", "pi.sdk-sidecar"): "upstream_unsupported",
    ("permission_exchange", "pi.sdk-sidecar"): "operation_shape_not_applicable",
    ("question_exchange", "pi.sdk-sidecar"): "selected_surface_absence",
    ("external_search", "pi.sdk-sidecar"): "upstream_unsupported",
    ("attachments", "gemini-cli.acp"): "composite_partial_only",
    ("consumer_tool_exchange", "gemini-cli.acp"): "composite_partial_only",
    ("permission_exchange", "gemini-cli.acp"): "contract_or_corpus_required",
    ("external_search", "gemini-cli.acp"): "contract_or_corpus_required",
    ("attachments", "kimi-code.acp"): "composite_partial_only",
    ("consumer_tool_exchange", "kimi-code.acp"): "composite_partial_only",
    ("permission_exchange", "kimi-code.acp"): "composite_partial_only",
    ("external_search", "kimi-code.acp"): "contract_or_corpus_required",
    ("permission_exchange", "codex.app-server; codex.exec"): "contract_or_corpus_required",
    ("consumer_tool_exchange", "opencode.http"): "contract_or_corpus_required",
    ("external_search", "opencode.http"): "contract_or_corpus_required",
    ("attachments", "grok-build.acp"): "contract_or_corpus_required",
    ("consumer_tool_exchange", "grok-build.acp"): "selected_surface_absence",
    ("permission_exchange", "grok-build.acp"): "upstream_unsupported",
    ("external_search", "grok-build.acp"): "contract_or_corpus_required",
    ("question_exchange", "gemini-cli.acp"): "contract_or_corpus_required",
    ("question_exchange", "kimi-code.acp"): "composite_partial_only",
    ("question_exchange", "grok-build.acp"): "upstream_unsupported",
}

session_continuity_classifications = {
    ("resume_session", "opencode.http"): "contract_or_corpus_required",
    ("load_session", "claude-agent.sdk"): "selected_surface_absence",
    ("resume_session", "claude-agent.sdk"): "selected_surface_absence",
    ("load_session", "cline.acp"): "contract_or_corpus_required",
    ("resume_session", "cline.acp"): "contract_or_corpus_required",
    ("native_session_close", "cline.acp"): "upstream_unsupported",
    ("load_session", "copilot-cli.acp"): "contract_or_corpus_required",
    ("load_session", "opencode.acp"): "contract_or_corpus_required",
    ("resume_session", "copilot-cli.acp"): "contract_or_corpus_required",
    ("resume_session", "opencode.acp"): "contract_or_corpus_required",
    ("native_session_close", "copilot-cli.acp"): "upstream_unsupported",
    ("native_session_close", "opencode.acp"): "upstream_unsupported",
    ("load_session", "goose.acp"): "contract_or_corpus_required",
    ("load_session", "kiro.acp"): "contract_or_corpus_required",
    ("load_session", "deepagents.acp"): "contract_or_corpus_required",
    ("resume_session", "goose.acp"): "contract_or_corpus_required",
    ("resume_session", "kiro.acp"): "contract_or_corpus_required",
    ("resume_session", "deepagents.acp"): "contract_or_corpus_required",
    ("native_session_close", "goose.acp"): "upstream_unsupported",
    ("native_session_close", "kiro.acp"): "upstream_unsupported",
    ("native_session_close", "deepagents.acp"): "upstream_unsupported",
    ("load_session", "cursor-agent.acp"): "contract_or_corpus_required",
    ("resume_session", "cursor-agent.acp"): "contract_or_corpus_required",
    ("native_session_close", "cursor-agent.acp"): "upstream_unsupported",
    ("load_session", "claude-agent.acp"): "contract_or_corpus_required",
    ("resume_session", "claude-agent.acp"): "contract_or_corpus_required",
    ("native_session_close", "claude-agent.acp"): "upstream_unsupported",
    ("load_session", "oh-my-pi.acp"): "contract_or_corpus_required",
    ("resume_session", "oh-my-pi.acp"): "contract_or_corpus_required",
    ("native_session_close", "oh-my-pi.acp"): "upstream_unsupported",
    ("native_session_close", "pi.sdk-sidecar"): "selected_surface_absence",
    ("load_session", "gemini-cli.acp"): "upstream_ordering_blocked",
    ("resume_session", "gemini-cli.acp"): "upstream_unsupported",
    ("native_session_close", "gemini-cli.acp"): "upstream_unsupported",
    ("load_session", "kimi-code.acp"): "selected_surface_absence",
    ("resume_session", "kimi-code.acp"): "selected_surface_absence",
    ("native_session_close", "kimi-code.acp"): "upstream_unsupported",
    ("native_session_close", "codex.app-server; codex.exec"): "upstream_unsupported",
    ("native_session_close", "opencode.http"): "upstream_unsupported",
    ("load_session", "grok-build.acp"): "contract_or_corpus_required",
    ("resume_session", "grok-build.acp"): "contract_or_corpus_required",
    ("native_session_close", "grok-build.acp"): "upstream_unsupported",
}
provider_retention_not_applicable = {
    "openai-compatible.chat",
    "pi.sdk-sidecar",
    "claude-agent.sdk",
}
owned_cleanup_not_applicable = provider_retention_not_applicable | {
    "codex.app-server; codex.exec",
    "cursor-agent.acp",
}
provider_retention_classifications = {}
for feature in ["provider_session_archive", "provider_session_restore"]:
    for route in provider_retention_not_applicable:
        provider_retention_classifications[(feature, route)] = (
            "operation_shape_not_applicable"
        )
    for route in [
        "claude-agent.acp",
        "oh-my-pi.acp",
        "gemini-cli.acp",
        "grok-build.acp",
        "cline.acp",
        "copilot-cli.acp",
        "opencode.acp",
        "goose.acp",
        "kiro.acp",
        "deepagents.acp",
        "kimi-code.acp",
        "opencode.http",
        "cursor-agent.acp",
    ]:
        provider_retention_classifications[(feature, route)] = "upstream_unsupported"
for route in provider_retention_not_applicable:
    provider_retention_classifications[("provider_session_delete", route)] = (
        "operation_shape_not_applicable"
    )
for route in [
    "grok-build.acp",
    "cline.acp",
    "copilot-cli.acp",
    "opencode.acp",
    "oh-my-pi.acp",
    "claude-agent.acp",
    "goose.acp",
    "kiro.acp",
    "deepagents.acp",
    "kimi-code.acp",
    "cursor-agent.acp",
]:
    provider_retention_classifications[("provider_session_delete", route)] = (
        "upstream_unsupported"
    )
provider_retention_classifications[
    ("provider_session_delete", "gemini-cli.acp")
] = "selected_surface_absence"
for route in owned_cleanup_not_applicable:
    provider_retention_classifications[("owned_remote_resource_cleanup", route)] = (
        "operation_shape_not_applicable"
    )
for route in [
    "grok-build.acp",
    "cline.acp",
    "copilot-cli.acp",
    "opencode.acp",
    "oh-my-pi.acp",
    "claude-agent.acp",
    "goose.acp",
    "kiro.acp",
    "deepagents.acp",
    "kimi-code.acp",
]:
    provider_retention_classifications[("owned_remote_resource_cleanup", route)] = (
        "upstream_unsupported"
    )
provider_retention_classifications[
    ("owned_remote_resource_cleanup", "gemini-cli.acp")
] = "selected_surface_absence"
provider_retention_classifications[
    ("owned_remote_resource_cleanup", "claude-agent.acp")
] = "upstream_unsupported"
provider_retention_classifications[
    ("owned_remote_resource_cleanup", "oh-my-pi.acp")
] = "upstream_unsupported"
provider_retention_classifications[
    ("owned_remote_resource_cleanup", "opencode.http")
] = "operation_shape_not_applicable"
