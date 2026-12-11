from provider_route_matrix.feature_schema import (
    feature_columns,
    validate_feature_values,
)

expected_no_counts = Counter(
    {
        "unverified_newer_allowed": 8,
        "structured_run": 13,
        "interactive_session": 1,
        "streaming_events": 1,
        "cancellation_or_interruption": 1,
        "usage_evidence": 10,
        "billed_cost_evidence": 7,
        "output_token_limit": 14,
        "reasoning_selection": 13,
        "structured_output": 14,
        "attachments": 12,
        "consumer_tool_exchange": 14,
        "permission_exchange": 12,
        "question_exchange": 12,
        "load_session": 11,
        "resume_session": 12,
        "provider_session_catalogue": 2,
        "provider_session_import": 2,
        "working_resource": 1,
        "bounded_workspace_text_write": 13,
        "external_search": 14,
        "stream_reattachment": 1,
        "provider_managed_recovery": 13,
        "provider_session_archive": 11,
        "provider_session_restore": 11,
        "provider_session_delete": 10,
        "native_session_close": 13,
        "owned_remote_resource_cleanup": 9,
    }
)
actual_no_counts = Counter()
no_cells = []
matrix_columns = list(rows[0])
feature_inventory = feature_columns(matrix_columns)
try:
    validate_feature_values(rows, feature_inventory)
except ValueError as error:
    raise SystemExit(str(error)) from error

audited_columns = matrix_columns[
    matrix_columns.index("unverified_newer_allowed") : matrix_columns.index(
        "owned_runtime_lifecycle"
    )
    + 1
]
for row in rows:
    for feature in audited_columns:
        if row[feature] == "No":
            actual_no_counts[feature] += 1
            no_cells.append((row["provider"], row["solution"], feature))
if actual_no_counts != expected_no_counts:
    raise SystemExit(
        f"provider solution No inventory changed: {dict(actual_no_counts)}"
    )
if len(no_cells) != 255 or len(no_cells) != len(set(no_cells)):
    raise SystemExit("provider solution No inventory must contain 255 unique cells")
